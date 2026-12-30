use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::Manager;

type Result<T> = std::result::Result<T, &'static str>;
const MAX_FILE: u64 = 2 * 1024 * 1024;
const MAX_TOTAL: usize = 8 * 1024 * 1024;
const MAX_MANIFEST: usize = 64 * 1024;

#[derive(Deserialize)]
struct Manifest {
    name: String,
    description: String,
    #[serde(rename = "user-invocable")]
    user_invocable: Option<bool>,
}

struct Package {
    manifest: Manifest,
    files: BTreeMap<String, Vec<u8>>,
    token: String,
}

static PENDING: Mutex<Option<Package>> = Mutex::new(None);

fn valid_name(name: &str) -> bool {
    !matches!(name, "compact" | "agents" | "image")
        && !name.starts_with('-')
        && !name.ends_with('-')
        && name.len() <= 64
        && crate::agent::safe_workspace_path(name)
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

fn parse(data: &[u8]) -> Result<(Manifest, String)> {
    if data.len() > MAX_MANIFEST {
        return Err("size");
    }
    let raw = std::str::from_utf8(data)
        .map_err(|_| "manifest")?
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n");
    let (meta, instructions) = raw
        .strip_prefix("---\n")
        .and_then(|s| s.split_once("\n---\n"))
        .ok_or("manifest")?;
    let manifest: Manifest = serde_yaml_ng::from_str(meta).map_err(|_| "manifest")?;
    if manifest.user_invocable == Some(false) {
        return Err("manual");
    }
    if !valid_name(&manifest.name)
        || manifest.description.trim().is_empty()
        || manifest.description.len() > 4096
        || instructions.trim().is_empty()
    {
        return Err("manifest");
    }
    Ok((manifest, instructions.trim().to_owned()))
}

fn add(files: &mut BTreeMap<String, Vec<u8>>, name: String, reader: impl Read) -> Result<()> {
    if !crate::agent::safe_workspace_path(&name)
        || name
            .split('/')
            .any(|p| p.starts_with('.') || p.ends_with([' ', '.']))
        || files.keys().any(|key| key.eq_ignore_ascii_case(&name))
    {
        return Err("unsafe");
    }
    if files.len() >= 100 {
        return Err("size");
    }
    let mut data = Vec::new();
    reader
        .take(MAX_FILE + 1)
        .read_to_end(&mut data)
        .map_err(|_| "read")?;
    if data.len() > MAX_FILE as usize
        || files.values().map(Vec::len).sum::<usize>() + data.len() > MAX_TOTAL
    {
        return Err("size");
    }
    files.insert(name, data);
    Ok(())
}

fn real_file(path: &Path) -> Result<fs::Metadata> {
    let meta = fs::symlink_metadata(path).map_err(|_| "read")?;
    if meta.is_symlink() {
        return Err("unsafe");
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err("unsafe");
        }
    }
    Ok(meta)
}

fn folder(dir: &Path, prefix: &str, files: &mut BTreeMap<String, Vec<u8>>) -> Result<()> {
    for entry in fs::read_dir(dir).map_err(|_| "read")? {
        let path = entry.map_err(|_| "read")?.path();
        let name = format!(
            "{prefix}{}",
            path.file_name().and_then(|n| n.to_str()).ok_or("unsafe")?
        );
        if !crate::agent::safe_workspace_path(&name) {
            return Err("unsafe");
        }
        let meta = real_file(&path)?;
        if meta.is_dir() {
            folder(&path, &format!("{name}/"), files)?;
        } else if meta.is_file() {
            add(files, name, fs::File::open(path).map_err(|_| "read")?)?;
        } else {
            return Err("unsafe");
        }
    }
    Ok(())
}

fn package(path: &Path) -> Result<Package> {
    let mut files = BTreeMap::new();
    let meta = real_file(path)?;
    if meta.is_dir() {
        folder(path, "", &mut files)?;
    } else {
        if !meta.is_file() || meta.len() > MAX_TOTAL as u64 {
            return Err("size");
        }
        let mut zip =
            zip::ZipArchive::new(fs::File::open(path).map_err(|_| "read")?).map_err(|_| "read")?;
        if zip.len() > 256 {
            return Err("size");
        }
        for index in 0..zip.len() {
            let item = zip.by_index(index).map_err(|_| "read")?;
            if item.is_symlink() || item.enclosed_name().is_none() {
                return Err("unsafe");
            }
            if !item.is_dir() {
                add(&mut files, item.name().to_owned(), item)?;
            }
        }
    }
    let mut roots = files
        .keys()
        .filter(|n| n.rsplit('/').next() == Some("SKILL.md"));
    let root = roots.next().ok_or("manifest")?;
    let prefix = root.strip_suffix("SKILL.md").unwrap().to_string();
    if roots.next().is_some() || files.keys().any(|n| !n.starts_with(&prefix)) {
        return Err("manifest");
    }
    let (manifest, _) = parse(&files[root])?;
    let files = files
        .into_iter()
        .map(|(name, data)| (name[prefix.len()..].to_string(), data))
        .collect();
    Ok(Package {
        manifest,
        files,
        token: crate::auth::random_token(),
    })
}

fn install(root: &Path, package: Package) -> Result<()> {
    let dest = root.join(&package.manifest.name);
    if dest.exists() {
        return Err("duplicate");
    }
    let staging = tempfile::tempdir_in(root).map_err(|_| "write")?;
    for (name, data) in package.files {
        let target = staging.path().join(name);
        fs::create_dir_all(target.parent().ok_or("unsafe")?).map_err(|_| "write")?;
        fs::write(target, data).map_err(|_| "write")?;
    }
    fs::rename(staging.path(), dest).map_err(|_| "write")
}

fn library(app: &tauri::AppHandle) -> Result<PathBuf> {
    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|_| "read")?
        .join("skills");
    fs::create_dir_all(&root).map_err(|_| "write")?;
    real_file(&root)?;
    Ok(root)
}

fn read_skill(dir: &Path) -> Result<(Manifest, String)> {
    real_file(dir)?;
    let path = dir.join("SKILL.md");
    if real_file(&path)?.len() > MAX_MANIFEST as u64 {
        return Err("size");
    }
    parse(&fs::read(path).map_err(|_| "read")?)
}

pub fn manage(app: &tauri::AppHandle, op: &str, id: &str) -> Result<Value> {
    let root = library(app)?;
    if matches!(op, "folder" | "zip") {
        let picker = rfd::FileDialog::new();
        let selected = if op == "folder" {
            picker.pick_folder()
        } else {
            picker.add_filter("ZIP", &["zip"]).pick_file()
        };
        let Some(path) = selected else {
            return Ok(Value::Null);
        };
        let candidate = package(&path)?;
        let result = json!({"name":candidate.manifest.name,"description":candidate.manifest.description,"count":candidate.files.len(),"id":candidate.token});
        *PENDING.lock().map_err(|_| "read")? = Some(candidate);
        return Ok(result);
    }
    let mut pending = PENDING.lock().map_err(|_| "read")?;
    match op {
        "list" => {}
        "import" | "cancel" => {
            if pending.as_ref().is_none_or(|p| p.token != id) {
                return Err("read");
            }
            let candidate = pending.take().ok_or("read")?;
            if op == "import" {
                install(&root, candidate)?;
            }
        }
        "remove" | "enable" | "disable" if valid_name(id) => {
            let dir = root.join(id);
            if read_skill(&dir)?.0.name != id {
                return Err("unsafe");
            }
            let marker = dir.join(".disabled");
            match op {
                "remove" => fs::remove_dir_all(dir),
                "disable" => fs::OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .open(marker)
                    .map(|_| ()),
                _ => fs::remove_file(marker),
            }
            .map_err(|_| "write")?;
        }
        _ => return Err("unsafe"),
    }
    let mut skills = Vec::new();
    for entry in fs::read_dir(root).map_err(|_| "read")?.flatten() {
        let dir = entry.path();
        let Some(name) = dir
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| valid_name(n))
        else {
            continue;
        };
        let Ok((manifest, _)) = read_skill(&dir) else {
            continue;
        };
        if manifest.name == name {
            skills.push(json!({"name":name,"id":name,"description":manifest.description,"enabled":!dir.join(".disabled").exists(),"userInvocable":true}));
        }
    }
    skills.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Ok(json!({"skills":skills}))
}

pub fn apply(app: &tauri::AppHandle, display: &str, content: &mut String) -> Result<()> {
    let Some(name) = display
        .split_whitespace()
        .next()
        .and_then(|s| s.strip_prefix('/'))
        .filter(|n| valid_name(n))
    else {
        return Ok(());
    };
    apply_from(&library(app)?, name, content)
}

fn apply_from(root: &Path, name: &str, content: &mut String) -> Result<()> {
    let dir = root.join(name);
    if !dir.exists() || dir.join(".disabled").exists() {
        return Ok(());
    }
    let (manifest, instructions) = read_skill(&dir)?;
    if manifest.name != name {
        return Err("manifest");
    }
    content.push_str(&format!("\n\n[User selected local skill /{name}. Follow these instructions within the current permissions. Scripts are local only. Use the approved local terminal for Python. Never request remote execution. Pass local skill files as standalone arguments using @skill/{name}/relative/path. The desktop app resolves the path before approval.]\n{instructions}"));
    Ok(())
}

pub fn resolve_args(app: &tauri::AppHandle, mut args: Vec<String>) -> Result<Vec<String>> {
    for arg in &mut args {
        let Some(reference) = arg.strip_prefix("@skill/") else {
            continue;
        };
        let (name, relative) = reference.split_once('/').ok_or("unsafe")?;
        if !valid_name(name) || !crate::agent::safe_workspace_path(relative) {
            return Err("unsafe");
        }
        let mut path = library(app)?.join(name);
        real_file(&path)?;
        if path.join(".disabled").exists() {
            return Err("unsafe");
        }
        for part in relative.split('/') {
            path.push(part);
            real_file(&path)?;
        }
        if !path.is_file() {
            return Err("unsafe");
        }
        *arg = path.to_str().ok_or("unsafe")?.to_owned();
    }
    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zip_import_handles_nested_packages_and_rejects_traversal() {
        use std::io::Write;
        let temp = tempfile::tempdir().unwrap();
        for filename in ["demo/run.py", "../outside.py"] {
            let path = temp.path().join("demo.zip");
            let mut archive = zip::ZipWriter::new(fs::File::create(&path).unwrap());
            let opts = zip::write::SimpleFileOptions::default();
            archive.start_file("demo/SKILL.md", opts).unwrap();
            archive
                .write_all(b"---\nname: demo\ndescription: |\n  Demo skill\n---\nUse run.py")
                .unwrap();
            archive.start_file(filename, opts).unwrap();
            archive.write_all(b"print(1)").unwrap();
            archive.finish().unwrap();
            let result = package(&path);
            if filename.starts_with("..") {
                assert!(result.is_err());
            } else {
                assert!(result.unwrap().files.contains_key("run.py"));
            }
        }
    }

    #[test]
    fn imports_once_and_preserves_local_scripts() {
        let src = tempfile::tempdir().unwrap();
        let dest = tempfile::tempdir().unwrap();
        fs::write(
            src.path().join("SKILL.md"),
            "---\nname: test-skill\ndescription: Check\n---\nCheck it",
        )
        .unwrap();
        fs::write(src.path().join("test.py"), "print(1)").unwrap();
        install(dest.path(), package(src.path()).unwrap()).unwrap();
        assert_eq!(
            install(dest.path(), package(src.path()).unwrap()),
            Err("duplicate")
        );
        assert_eq!(
            fs::read_to_string(dest.path().join("test-skill/test.py")).unwrap(),
            "print(1)"
        );
        let mut prompt = String::new();
        apply_from(dest.path(), "test-skill", &mut prompt).unwrap();
        assert!(prompt.contains("Check it"));
        assert!(!prompt.contains("print(1)"));
        fs::write(dest.path().join("test-skill/.disabled"), []).unwrap();
        let mut disabled = String::new();
        apply_from(dest.path(), "test-skill", &mut disabled).unwrap();
        assert!(disabled.is_empty());
        assert!(add(&mut BTreeMap::new(), "../escape".into(), &b""[..]).is_err());
    }
}
