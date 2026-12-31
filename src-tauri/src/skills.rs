use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::Mutex,
};


type Result<T> = std::result::Result<T, &'static str>;
const MAX_FILE: u64 = 2 * 1024 * 1024;
const MAX_TOTAL: usize = 8 * 1024 * 1024;
const MAX_MANIFEST: usize = 64 * 1024;

#[derive(Deserialize, Clone, Debug, Default)]
struct Manifest {
    name: String,
    description: String,
    #[serde(rename = "user-invocable")]
    user_invocable: Option<bool>,
    #[serde(default, alias = "logoUrl", alias = "logo-url")]
    logourl: Option<String>,
    #[serde(default)]
    author: Option<String>,
    #[serde(default, alias = "authorLink", alias = "author-link")]
    authorlink: Option<String>,
    #[serde(default, alias = "authorEmail", alias = "author-email")]
    authoremail: Option<String>,
    #[serde(default)]
    version: Option<String>,
    #[serde(default, alias = "versionUpdateUrl", alias = "version-update-url")]
    versionupdateurl: Option<String>,
    #[serde(default, alias = "versionFetchUrl", alias = "version-fetch-url")]
    versionfetchurl: Option<String>,
}

fn clean_opt_text(value: &mut Option<String>, max_len: usize) -> Result<()> {
    if let Some(raw) = value.take() {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            if trimmed.chars().count() > max_len || trimmed.chars().any(char::is_control) {
                return Err("manifest");
            }
            *value = Some(trimmed.to_owned());
        }
    }
    Ok(())
}

fn allowed_skill_url(raw: &str, allow_local_http: bool) -> bool {
    let Ok(parsed) = url::Url::parse(raw) else {
        return false;
    };
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return false;
    }
    if parsed.scheme() == "https" {
        return true;
    }
    if allow_local_http && parsed.scheme() == "http" {
        return match parsed.host() {
            Some(url::Host::Domain("localhost")) => true,
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            _ => false,
        };
    }
    false
}

fn clean_opt_url(value: &mut Option<String>, allow_local_http: bool) -> Result<()> {
    clean_opt_text(value, 512)?;
    if let Some(u) = value.as_deref() {
        if !allowed_skill_url(u, allow_local_http) {
            return Err("manifest");
        }
    }
    Ok(())
}

fn manifest_json(manifest: &Manifest) -> Value {
    json!({
        "name": manifest.name,
        "description": manifest.description,
        "logoUrl": manifest.logourl,
        "author": manifest.author,
        "authorLink": manifest.authorlink,
        "authorEmail": manifest.authoremail,
        "version": manifest.version,
        "versionUpdateUrl": manifest.versionupdateurl,
        "versionFetchUrl": manifest.versionfetchurl,
    })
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
    let mut manifest: Manifest = serde_yaml_ng::from_str(meta).map_err(|_| "manifest")?;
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
    clean_opt_text(&mut manifest.author, 120)?;
    clean_opt_text(&mut manifest.authoremail, 160)?;
    clean_opt_text(&mut manifest.version, 64)?;
    clean_opt_url(&mut manifest.authorlink, false)?;
    clean_opt_url(&mut manifest.logourl, true)?;
    clean_opt_url(&mut manifest.versionfetchurl, true)?;
    clean_opt_url(&mut manifest.versionupdateurl, true)?;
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

fn library(app: &crate::host::AppHandle) -> Result<PathBuf> {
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

pub fn manage(app: &crate::host::AppHandle, op: &str, id: &str) -> Result<Value> {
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
        let mut result = manifest_json(&candidate.manifest);
        result["count"] = json!(candidate.files.len());
        result["id"] = json!(candidate.token);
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
            let mut item = manifest_json(&manifest);
            item["id"] = json!(name);
            item["enabled"] = json!(!dir.join(".disabled").exists());
            item["userInvocable"] = json!(true);
            skills.push(item);
        }
    }
    skills.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Ok(json!({"skills":skills}))
}

pub fn apply(app: &crate::host::AppHandle, display: &str, content: &mut String) -> Result<()> {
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

pub fn resolve_args(app: &crate::host::AppHandle, mut args: Vec<String>) -> Result<Vec<String>> {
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

fn parse_version_nums(s: &str) -> Vec<u64> {
    let trimmed = s.trim().trim_start_matches(['v', 'V']);
    trimmed
        .split('.')
        .map(|part| {
            let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
            digits.parse::<u64>().unwrap_or(0)
        })
        .collect()
}

pub(crate) fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let va = parse_version_nums(a);
    let vb = parse_version_nums(b);
    let max_len = va.len().max(vb.len());
    for i in 0..max_len {
        let ca = va.get(i).copied().unwrap_or(0);
        let cb = vb.get(i).copied().unwrap_or(0);
        match ca.cmp(&cb) {
            std::cmp::Ordering::Equal => continue,
            other => return other,
        }
    }
    std::cmp::Ordering::Equal
}

fn extract_remote_version(bytes: &[u8]) -> Option<(String, Option<String>, Option<String>)> {
    // 1. JSON payload: {"version": "1.2.0", "updateUrl": "...", "notes": "..."}
    if let Ok(val) = serde_json::from_slice::<Value>(bytes) {
        let version = val["version"]
            .as_str()
            .or_else(|| val["latestVersion"].as_str())
            .or_else(|| val["latest_version"].as_str())
            .or_else(|| val["tag_name"].as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 64 && !s.chars().any(char::is_control))?;
        let update_url = val["updateUrl"]
            .as_str()
            .or_else(|| val["versionUpdateUrl"].as_str())
            .or_else(|| val["downloadUrl"].as_str())
            .map(str::trim)
            .filter(|s| allowed_skill_url(s, true))
            .map(str::to_owned);
        let notes = val["notes"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 500)
            .map(str::to_owned);
        return Some((version.to_owned(), update_url, notes));
    }
    // 2. Raw SKILL.md frontmatter
    if let Ok((manifest, _)) = parse(bytes) {
        if let Some(version) = manifest.version {
            return Some((version, manifest.versionupdateurl, None));
        }
    }
    // 3. Plain single-line version text (e.g. "1.2.0" or "v1.2.0")
    let text = std::str::from_utf8(bytes).ok()?.trim();
    let first = text.lines().next()?.trim();
    if !first.is_empty()
        && first.len() <= 32
        && first
            .trim_start_matches(['v', 'V'])
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.')
        && first.chars().any(|c| c.is_ascii_digit())
    {
        return Some((first.to_owned(), None, None));
    }
    None
}

async fn download_bounded(url: &str, timeout_secs: u64, max_bytes: usize) -> std::result::Result<Vec<u8>, String> {
    use futures_util::StreamExt;
    if !allowed_skill_url(url, true) {
        return Err("Ungültige Skill-URL.".into());
    }
    let parsed = url::Url::parse(url).map_err(|_| "Ungültige Skill-URL.".to_string())?;
    let mut builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::limited(3))
        .connect_timeout(std::time::Duration::from_secs(6))
        .timeout(std::time::Duration::from_secs(timeout_secs));
    if parsed.scheme() == "http" {
        builder = builder.no_proxy();
    }
    let client = builder.build().map_err(|_| "Netzwerkfehler.".to_string())?;
    let resp = client
        .get(parsed)
        .send()
        .await
        .map_err(|_| "Skill-Server nicht erreichbar.".to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    let mut out = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| "Download unterbrochen.".to_string())?;
        if out.len() + chunk.len() > max_bytes {
            return Err("Datei zu groß.".into());
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

pub async fn fetch_logo(url: String) -> std::result::Result<Vec<u8>, String> {
    download_bounded(&url, 8, 512 * 1024).await
}

pub async fn check_updates(app: crate::host::AppHandle) -> std::result::Result<Value, String> {
    let root = library(&app).map_err(String::from)?;
    let mut targets: Vec<(String, String, String, Option<String>)> = Vec::new();
    for entry in fs::read_dir(&root).map_err(|_| "read")?.flatten() {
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
            if let Some(fetch_url) = manifest.versionfetchurl {
                targets.push((
                    name.to_owned(),
                    manifest.version.unwrap_or_else(|| "0.0.0".into()),
                    fetch_url,
                    manifest.versionupdateurl,
                ));
            }
        }
    }
    let mut results = serde_json::Map::new();
    for (name, current, fetch_url, fallback_update_url) in targets {
        if let Ok(bytes) = download_bounded(&fetch_url, 10, MAX_MANIFEST).await {
            if let Some((latest, remote_update_url, notes)) = extract_remote_version(&bytes) {
                let available =
                    compare_versions(&latest, &current) == std::cmp::Ordering::Greater;
                results.insert(
                    name,
                    json!({
                        "available": available,
                        "current": current,
                        "latest": latest,
                        "updateUrl": remote_update_url.or(fallback_update_url),
                        "notes": notes,
                    }),
                );
            }
        }
    }
    Ok(Value::Object(results))
}

fn replace_skill_dir(root: &Path, name: &str, candidate: Package) -> Result<()> {
    if candidate.manifest.name != name {
        return Err("manifest");
    }
    let dest = root.join(name);
    let was_disabled = dest.join(".disabled").exists();
    let staging = tempfile::tempdir_in(root).map_err(|_| "write")?;
    for (rel, data) in candidate.files {
        let target = staging.path().join(rel);
        fs::create_dir_all(target.parent().ok_or("unsafe")?).map_err(|_| "write")?;
        fs::write(target, data).map_err(|_| "write")?;
    }
    if was_disabled {
        let _ = fs::write(staging.path().join(".disabled"), []);
    }
    let backup = root.join(format!(".{name}.backup-{}", crate::auth::random_token()));
    if dest.exists() {
        fs::rename(&dest, &backup).map_err(|_| "write")?;
    }
    let staging_path = staging.keep();
    if let Err(_) = fs::rename(&staging_path, &dest) {
        let _ = fs::remove_dir_all(&staging_path);
        if backup.exists() {
            let _ = fs::rename(&backup, &dest);
        }
        return Err("write");
    }
    if backup.exists() {
        let _ = fs::remove_dir_all(&backup);
    }
    Ok(())
}

pub async fn update_skill(
    app: crate::host::AppHandle,
    name: String,
) -> std::result::Result<Value, String> {
    if !valid_name(&name) {
        return Err("unsafe".into());
    }
    let root = library(&app).map_err(String::from)?;
    let (manifest, _) = read_skill(&root.join(&name)).map_err(String::from)?;
    let update_url = manifest
        .versionupdateurl
        .ok_or_else(|| "Keine Update-URL hinterlegt.".to_string())?;
    let bytes = download_bounded(&update_url, 30, MAX_TOTAL).await?;
    let candidate = if bytes.starts_with(b"PK\x03\x04") {
        let mut temp = tempfile::NamedTempFile::new().map_err(|_| "write".to_string())?;
        std::io::Write::write_all(&mut temp, &bytes).map_err(|_| "write".to_string())?;
        package(temp.path()).map_err(String::from)?
    } else {
        let (new_manifest, _) = parse(&bytes).map_err(String::from)?;
        let mut files = BTreeMap::new();
        files.insert("SKILL.md".into(), bytes);
        Package {
            manifest: new_manifest,
            files,
            token: crate::auth::random_token(),
        }
    };
    replace_skill_dir(&root, &name, candidate).map_err(String::from)?;
    manage(&app, "list", "").map_err(String::from)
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

    #[test]
    fn parses_extended_frontmatter_metadata_and_validates_urls() {
        let raw = b"---\nname: meta-skill\ndescription: Demo\nlogourl: https://nextllms.de/logo.png\nauthor: Ali\nauthorlink: https://nextllms.de\nauthoremail: ali@nextllms.de\nversion: 1.2.3\nversionfetchurl: https://nextllms.de/skill/version.json\nversionupdateurl: https://nextllms.de/skill/latest.zip\n---\nInstructions";
        let (m, body) = parse(raw).unwrap();
        assert_eq!(m.name, "meta-skill");
        assert_eq!(m.logourl.as_deref(), Some("https://nextllms.de/logo.png"));
        assert_eq!(m.author.as_deref(), Some("Ali"));
        assert_eq!(m.authorlink.as_deref(), Some("https://nextllms.de"));
        assert_eq!(m.authoremail.as_deref(), Some("ali@nextllms.de"));
        assert_eq!(m.version.as_deref(), Some("1.2.3"));
        assert_eq!(m.versionfetchurl.as_deref(), Some("https://nextllms.de/skill/version.json"));
        assert_eq!(m.versionupdateurl.as_deref(), Some("https://nextllms.de/skill/latest.zip"));
        assert_eq!(body, "Instructions");

        let bad_link = b"---\nname: bad\ndescription: x\nauthorlink: http://example.com\n---\nHi";
        assert_eq!(parse(bad_link).err(), Some("manifest"));
    }

    #[test]
    fn compare_versions_handles_semver_and_v_prefix() {
        assert_eq!(compare_versions("v1.2.0", "1.1.9"), std::cmp::Ordering::Greater);
        assert_eq!(compare_versions("1.2", "1.2.0"), std::cmp::Ordering::Equal);
        assert_eq!(compare_versions("0.9.5", "1.0.0"), std::cmp::Ordering::Less);
    }

    #[test]
    fn extract_remote_version_supports_json_plain_and_skill_md() {
        let j = br#"{"version":"2.0.1","updateUrl":"https://nextllms.de/s.zip","notes":"Fix"}"#;
        assert_eq!(
            extract_remote_version(j),
            Some(("2.0.1".into(), Some("https://nextllms.de/s.zip".into()), Some("Fix".into())))
        );
        let p = b"v1.5.0\n";
        assert_eq!(extract_remote_version(p), Some(("v1.5.0".into(), None, None)));
        let md = b"---\nname: s\ndescription: d\nversion: 3.1.0\n---\nHi";
        assert_eq!(extract_remote_version(md), Some(("3.1.0".into(), None, None)));
    }

    #[test]
    fn replace_skill_dir_preserves_disabled_state() {
        let root = tempfile::tempdir().unwrap();
        let old_dir = root.path().join("demo");
        fs::create_dir_all(&old_dir).unwrap();
        fs::write(old_dir.join("SKILL.md"), "---\nname: demo\ndescription: old\nversion: 1.0.0\n---\nOld").unwrap();
        fs::write(old_dir.join(".disabled"), []).unwrap();

        let mut files = BTreeMap::new();
        files.insert("SKILL.md".into(), b"---\nname: demo\ndescription: new\nversion: 2.0.0\n---\nNew".to_vec());
        let candidate = Package {
            manifest: Manifest { name: "demo".into(), description: "new".into(), version: Some("2.0.0".into()), ..Default::default() },
            files,
            token: "t".into(),
        };
        replace_skill_dir(root.path(), "demo", candidate).unwrap();
        assert!(old_dir.join(".disabled").exists());
        assert_eq!(read_skill(&old_dir).unwrap().0.version.as_deref(), Some("2.0.0"));
    }
}
