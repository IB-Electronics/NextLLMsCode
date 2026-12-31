use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    env,
    fs,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

pub const MAX_FILE_BYTES: u64 = 1_000_000;
pub const MAX_AGENT_FILES: usize = 120;
pub const MAX_AGENT_PATH_CHARS: usize = 8_000;
pub const MAX_SOURCE_CHARS: usize = 24_000;
pub const MAX_PATCH_BYTES: usize = 2_000_000;
pub const MAX_COMMAND_OUTPUT: usize = 12_000;
const MAX_CHANGE_HISTORY: usize = 100;
const MAX_GIT_STATUS_BYTES: usize = 1_000_000;
const MAX_GIT_STATUS_ENTRIES: usize = 500;

#[derive(Serialize,Deserialize)]
pub struct GitStatusEntry {
    pub path: String,
    pub status: String,
}

#[derive(Serialize)]
pub struct GitStatusResult {
    pub entries: Vec<GitStatusEntry>,
    pub truncated: bool,
}

#[derive(Serialize)]
pub struct GitFileDiff {
    pub before: String,
    pub after: String,
}

#[derive(Serialize)]
pub struct ProjectSearchMatch {
    pub path: String,
    pub line: usize,
    pub preview: String,
    pub sha256: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextReplacement {
    pub path: String,
    pub expected_sha256: String,
    pub find: String,
    pub replace: String,
}

#[derive(Serialize)]
pub struct ReplacementResult {
    pub change: FileChangeResult,
    pub replacements: usize,
}

#[derive(Serialize)]
pub struct ReplacementBatch {
    pub results: Vec<ReplacementResult>,
    pub error: Option<String>,
}

#[derive(Serialize)]
pub struct AgentFileRead {
    pub path: String,
    pub content: String,
    pub sha256: String,
    pub truncated: bool,
}

#[derive(Serialize)]
pub struct EditorFile {
    pub path: String,
    pub content: String,
    pub sha256: String,
}

#[derive(Serialize)]
pub struct FileChangeResult {
    pub id: String,
    pub path: String,
    pub before: String,
    pub after: String,
    pub sha256: String,
    pub created: bool,
}

#[derive(Serialize)]
pub struct AgentCommandResult {
    pub action_id: String,
    pub program: String,
    pub args: Vec<String>,
    pub code: Option<i32>,
    pub signal: Option<i32>,
    pub output: String,
    pub truncated: bool,
    pub timed_out: bool,
    pub cancelled: bool,
    pub duration_ms: u64,
}

struct AppliedChange {
    id: String,
    root: PathBuf,
    path: PathBuf,
    relative: String,
    before: String,
    after_hash: String,
    created: bool,
}

#[derive(Default)]
pub struct ChangeHistory(Mutex<VecDeque<AppliedChange>>);

#[derive(Default, Clone)]
pub struct RunningCommand {
    child: Arc<Mutex<Option<std::process::Child>>>,
    cancelled: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    action_id: Arc<Mutex<Option<String>>>,
}

pub fn allowed_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let stem = lower.split('.').next().unwrap_or("");
    !name.is_empty()
        && name.chars().count() <= 255
        && !name.ends_with(['.', ' '])
        && !name.contains(['\\', ':', '/', '\0'])
        && !name.chars().any(char::is_control)
        && !["con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9"].contains(&stem)
        && !lower.starts_with(".env")
        && !lower.ends_with(".env")
        && !lower.starts_with("id_rsa")
        && !lower.starts_with("id_ed25519")
        && !lower.starts_with("id_ecdsa")
        && !lower.starts_with("id_dsa")
        && ![
            ".git", ".ssh", ".aws", ".kube", ".azure", ".config", ".vscode",
            ".npmrc", ".pypirc", ".netrc", ".git-credentials", ".docker", ".gnupg",
            ".password-store", ".pgpass", ".my.cnf", "secretsmanager", "node_modules", "target",
        ]
        .contains(&lower.as_str())
        && ![
            ".pem", ".key", ".p12", ".pfx", ".kdbx", ".sqlite", ".sqlite3", ".db",
            ".jks", ".keystore", ".ppk", ".tfstate", ".tfstate.backup",
        ]
        .iter()
        .any(|suffix| lower.ends_with(suffix))
        && !lower.split(|c: char| !c.is_ascii_alphanumeric()).any(|part| {
            matches!(part, "credential" | "credentials" | "secret" | "secrets" | "password" | "passwords")
                || part.starts_with("secret")
        })
        && !lower.contains("private-key")
        && !lower.contains("private_key")
        && !lower.contains("prod-db")
}

pub fn safe_workspace_path(value: &str) -> bool {
    if value.is_empty()
        || value.chars().count() > 240
        || value.starts_with('/')
        || value.contains(['\\', ':', '\0'])
        || value.chars().any(char::is_control)
    {
        return false;
    }
    let segments: Vec<_> = value.split('/').collect();
    segments.len() <= 16
        && segments.iter().all(|segment| {
            !segment.is_empty()
                && *segment != "."
                && *segment != ".."
                && allowed_name(segment)
        })
}

pub fn workspace_path<'a>(roots: &'a [PathBuf], path: &'a str) -> Result<(&'a Path, &'a str), String> {
    if roots.is_empty() {
        return Err("Kein Projekt geöffnet".into());
    }
    if roots.len() == 1 {
        return Ok((&roots[0], path));
    }
    let (head, relative) = path.split_once('/').unwrap_or((path, ""));
    let index = head
        .strip_prefix('@')
        .and_then(|value| value.parse::<usize>().ok())
        .ok_or("Ungültiger Projektpfad")?;
    let root = roots.get(index).ok_or("Quellordner nicht gefunden")?;
    Ok((root, relative))
}

pub fn resolve(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let root = fs::canonicalize(root).map_err(|_| "Projektordner ist nicht verfügbar")?;
    if relative.is_empty() {
        return Ok(root);
    }
    if !safe_workspace_path(relative) {
        return Err("Projektpfad ist nicht freigegeben".into());
    }
    let mut result = root.clone();
    for component in Path::new(relative).components() {
        let Component::Normal(name) = component else {
            return Err("Ungültiger Projektpfad".into());
        };
        let name = name.to_str().ok_or("Ungültiger Dateiname")?;
        if !allowed_name(name) {
            return Err("Projektpfad ist nicht freigegeben".into());
        }
        result.push(name);
        let metadata = fs::symlink_metadata(&result).map_err(|_| "Datei nicht verfügbar")?;
        if metadata.file_type().is_symlink() {
            return Err("Verknüpfungen werden nicht unterstützt".into());
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if metadata.file_attributes() & 0x400 != 0 {
                return Err("Verknüpfungen werden nicht unterstützt".into());
            }
        }
    }
    let canonical = fs::canonicalize(&result).map_err(|_| "Datei nicht verfügbar")?;
    let relative = canonical.strip_prefix(&root).map_err(|_| "Pfad liegt außerhalb des Projekts")?;
    if relative.components().any(|component| component.as_os_str().to_str().is_none_or(|name| !allowed_name(name))) {
        return Err("Projektpfad ist nicht freigegeben".into());
    }
    Ok(canonical)
}

fn resolved_workspace_path(roots: &[PathBuf], path: &str) -> Result<(PathBuf, PathBuf, String), String> {
    if !safe_workspace_path(path) {
        return Err("Projektpfad ist nicht freigegeben".into());
    }
    let (root, relative) = workspace_path(roots, path)?;
    if relative.is_empty() {
        return Err("Ein Dateipfad ist erforderlich".into());
    }
    if !safe_workspace_path(relative) {
        return Err("Projektpfad ist nicht freigegeben".into());
    }
    let root = fs::canonicalize(root).map_err(|_| "Projektordner ist nicht verfügbar")?;
    let target = resolve(&root, relative)?;
    Ok((root, target, relative.to_owned()))
}

pub fn list_files(roots: &[PathBuf]) -> Result<Vec<String>, String> {
    if roots.is_empty() {
        return Err("Kein Projekt geöffnet".into());
    }
    let mut files = Vec::new();
    let mut path_chars = 0usize;
    for (index, root) in roots.iter().enumerate() {
        let canonical = fs::canonicalize(root).map_err(|_| "Quellordner ist nicht verfügbar")?;
        if !canonical.is_dir() {
            return Err("Quellordner ist nicht verfügbar".into());
        }
        let prefix = if roots.len() > 1 { format!("@{index}/") } else { String::new() };
        collect_files(&canonical, &canonical, &prefix, 0, &mut files, &mut path_chars)?;
        if files.len() >= MAX_AGENT_FILES || path_chars >= MAX_AGENT_PATH_CHARS {
            break;
        }
    }
    files.sort_by(|a, b| a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase()));
    Ok(files)
}

pub fn search_files(roots: &[PathBuf], query: &str) -> Result<Vec<ProjectSearchMatch>, String> {
    let query = query.trim();
    if query.chars().count() < 2 || query.chars().count() > 200 {
        return Err("Gib mindestens zwei und höchstens 200 Suchzeichen ein".into());
    }
    let needle = query.to_lowercase();
    let mut matches = Vec::new();
    for path in list_files(roots)? {
        if path.to_lowercase().contains(&needle) {
            matches.push(ProjectSearchMatch { path: path.clone(), line: 0, preview: "Dateiname".into(), sha256: String::new() });
            if matches.len() >= 300 { return Ok(matches); }
        }
        let Ok(file) = read_editor_file(roots, &path) else { continue; };
        let hash = file.sha256;
        for (index, line) in file.content.lines().enumerate() {
            if line.to_lowercase().contains(&needle) {
                let preview = line.trim().chars().take(240).collect::<String>();
                matches.push(ProjectSearchMatch { path: path.clone(), line: index + 1, preview, sha256: hash.clone() });
                if matches.len() >= 300 { return Ok(matches); }
            }
        }
    }
    Ok(matches)
}

pub fn search_agent_files(roots: &[PathBuf], query: &str, scope: Option<&str>) -> Result<Vec<ProjectSearchMatch>, String> {
    let needle = query.trim().to_lowercase();
    if !(2..=120).contains(&needle.chars().count()) || needle.chars().any(char::is_control) {
        return Err("Ungültiger Suchbegriff".into());
    }
    let paths = match scope {
        Some(path) => vec![path.to_owned()],
        None => list_files(roots)?,
    };
    let mut hits = Vec::new();
    for path in paths {
        let file = match read_editor_file(roots, &path) {
            Ok(file) => file,
            Err(error) if scope.is_some() => return Err(error),
            Err(_) => continue,
        };
        for (index, line) in file.content.lines().enumerate() {
            let lower = line.to_lowercase();
            if let Some(at) = lower.find(&needle) {
                let skip = lower[..at].chars().count().saturating_sub(20);
                hits.push(ProjectSearchMatch {
                    path: path.clone(), line: index + 1, sha256: String::new(),
                    preview: line.chars().skip(skip).take(160).collect(),
                });
                if hits.len() == 8 { return Ok(hits); }
            }
        }
    }
    Ok(hits)
}

pub fn replace_text_in_files(
    roots: &[PathBuf],
    history: &ChangeHistory,
    requests: Vec<TextReplacement>,
) -> Result<ReplacementBatch, String> {
    if requests.is_empty() || requests.len() > 100 {
        return Err("Wähle zwischen einer und 100 Dateien aus".into());
    }
    let mut prepared = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for request in requests {
        if request.find.is_empty() || request.find.len() > 2_000 || request.replace.len() > 2_000
            || request.find.contains('\0') || request.replace.contains('\0')
            || request.expected_sha256.len() != 64 || !request.expected_sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
        { return Err("Ersetzungsanfrage ist ungültig".into()); }
        let (root, target, relative) = resolved_workspace_path(roots, &request.path)?;
        #[cfg(windows)]
        let target_identity = normalized_path(&target);
        #[cfg(not(windows))]
        let target_identity = target.to_string_lossy().into_owned();
        if !seen.insert(target_identity) { return Err("Eine Datei wurde mehrfach ausgewählt".into()); }
        let metadata = fs::metadata(&target).map_err(|_| "Datei nicht verfügbar")?;
        if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES || metadata.permissions().readonly() {
            return Err("Datei kann nicht sicher geändert werden".into());
        }
        let bytes = read_limited_file(&target).map_err(|_| "Datei konnte nicht gelesen werden")?;
        if bytes.contains(&0) { return Err("Binärdateien können nicht durchsucht oder geändert werden".into()); }
        let before = String::from_utf8(bytes.clone()).map_err(|_| "Datei ist kein UTF-8-Text")?;
        if sha256(&bytes) != request.expected_sha256.to_ascii_lowercase() {
            return Err(format!("{} wurde seit der Vorschau geändert. Suche erneut.", request.path));
        }
        let count = before.matches(&request.find).count();
        if count == 0 { continue; }
        let after = before.replace(&request.find, &request.replace);
        if after.len() > MAX_FILE_BYTES as usize { return Err("Ersetzte Datei überschreitet die Größenbegrenzung".into()); }
        prepared.push((request.path, root, target, relative, before, after, count, metadata.permissions(), request.expected_sha256));
    }
    if prepared.is_empty() { return Ok(ReplacementBatch { results: Vec::new(), error: None }); }
    // Recheck every selected version before the first write so stale previews never cause partial updates.
    for (label, _, target, _, _, _, _, _, expected) in &prepared {
        let bytes = read_limited_file(target).map_err(|_| format!("{label} ist nicht mehr verfügbar"))?;
        if !sha256(&bytes).eq_ignore_ascii_case(expected) { return Err(format!("{label} wurde seit der Vorschau geändert. Nichts wurde geschrieben.")); }
    }
    let mut results = Vec::new();
    for (path, root, target, relative, before, after, count, permissions, expected) in prepared {
        let write_result = (|| -> Result<(), String> {
            let current = read_limited_file(&target).map_err(|_| format!("{path} konnte nicht gelesen werden"))?;
            if !sha256(&current).eq_ignore_ascii_case(&expected) {
                return Err(format!("{path} wurde während des Ersetzens verändert."));
            }
            write_atomic(&target, after.as_bytes(), Some(permissions))
        })();
        if let Err(error) = write_result {
            return Ok(ReplacementBatch { results, error: Some(error) });
        }
        let next_hash = sha256(after.as_bytes());
        let change = FileChangeResult { id: random_id(), path: path.clone(), before: before.clone(), after: after.clone(), sha256: next_hash.clone(), created: false };
        store_change(history, AppliedChange { id: change.id.clone(), root, path: target, relative, before, after_hash: next_hash, created: false })?;
        results.push(ReplacementResult { change, replacements: count });
    }
    Ok(ReplacementBatch { results, error: None })
}

pub fn git_status(roots: &[PathBuf]) -> Result<GitStatusResult, String> {
    if roots.is_empty() {
        return Err("Kein Projekt geöffnet".into());
    }
    let started = Instant::now();
    let mut result = GitStatusResult { entries: Vec::new(), truncated: false };
    for (index, root) in roots.iter().enumerate() {
        let root = fs::canonicalize(root).map_err(|_| "Projektordner ist nicht verfügbar")?;
        if !root.is_dir() {
            return Err("Projektordner ist nicht verfügbar".into());
        }
        let remaining = Duration::from_secs(8).saturating_sub(started.elapsed());
        if remaining.is_zero() {
            return Err("Git-Status dauerte zu lange und wurde beendet".into());
        }
        let bytes = run_git_command(&root, &["status", "--porcelain=v1", "-z", "--untracked-files=normal", "--no-renames"], remaining, MAX_GIT_STATUS_BYTES, "Git-Status")?;
        let prefix = (roots.len() > 1).then_some(index);
        for record in bytes.split(|byte| *byte == 0).filter(|record| !record.is_empty()) {
            if record.len() < 4 || record[2] != b' ' {
                return Err("Git-Status konnte nicht gelesen werden".into());
            }
            let relative = std::str::from_utf8(&record[3..])
                .map_err(|_| "Git-Status enthält einen ungültigen Dateinamen")?;
            if !safe_workspace_path(relative) {
                continue;
            }
            let path = prefix.map_or_else(|| relative.to_owned(), |root_index| format!("@{root_index}/{relative}"));
            result.entries.push(GitStatusEntry {
                path,
                status: String::from_utf8_lossy(&record[..2]).into_owned(),
            });
            if result.entries.len() >= MAX_GIT_STATUS_ENTRIES {
                result.truncated = true;
                return Ok(result);
            }
        }
    }
    Ok(result)
}

pub fn git_file_diff(roots: &[PathBuf], path: &str) -> Result<GitFileDiff, String> {
    if !safe_workspace_path(path) { return Err("Projektpfad ist nicht freigegeben".into()); }
    let (root, relative) = workspace_path(roots, path)?;
    if relative.is_empty() || !safe_workspace_path(relative) { return Err("Projektpfad ist nicht freigegeben".into()); }
    let root = fs::canonicalize(root).map_err(|_| "Projektordner ist nicht verfügbar")?;
    let (parent, name) = relative.rsplit_once('/').unwrap_or(("", relative));
    let parent = resolve(&root, parent)?;
    let target = parent.join(name);
    if let Ok(metadata) = fs::symlink_metadata(&target) {
        if metadata.file_type().is_symlink() { return Err("Verknüpfungen werden nicht unterstützt".into()); }
        let canonical = fs::canonicalize(&target).map_err(|_| "Datei ist nicht verfügbar")?;
        if !canonical.starts_with(&root) { return Err("Pfad liegt außerhalb des Projekts".into()); }
    }
    let status = git_status(roots)?;
    let entry = status.entries.iter().find(|entry| entry.path == path).ok_or("Datei hat keine Git-Änderungen")?;
    let before = if entry.status.contains('A') || entry.status == "??" {
        String::new()
    } else {
        let object = format!("HEAD:{relative}");
        let output = run_git_command(&root, &["show", &object], Duration::from_secs(5), MAX_FILE_BYTES as usize, "Git-Diff")?;
        String::from_utf8(output).map_err(|_| "Binärdateien können nicht verglichen werden")?
    };
    let after = match read_limited_file(&target) {
        Ok(bytes) if bytes.len() <= MAX_FILE_BYTES as usize => String::from_utf8(bytes).map_err(|_| "Binärdateien können nicht verglichen werden")?,
        Ok(_) => return Err("Datei überschreitet die Größenbegrenzung".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(_) => return Err("Datei konnte nicht gelesen werden".into()),
    };
    Ok(GitFileDiff { before, after })
}

fn single_git_root(roots: &[PathBuf]) -> Result<PathBuf, String> {
    if roots.len() != 1 { return Err("Git-Aktionen benötigen genau einen Quellordner im Projekt".into()); }
    let root = fs::canonicalize(&roots[0]).map_err(|_| "Projektordner ist nicht verfügbar")?;
    if !root.join(".git").exists() { return Err("Dieser Quellordner ist kein Git-Repository".into()); }
    Ok(root)
}

pub fn git_branches(roots: &[PathBuf]) -> Result<Vec<String>, String> {
    let root = single_git_root(roots)?;
    let output = run_git_command(&root, &["branch", "--format=%(refname:short)"], Duration::from_secs(8), 64_000, "Branch-Liste")?;
    let text = String::from_utf8(output).map_err(|_| "Branch-Liste enthält ungültige Zeichen")?;
    Ok(text.lines().filter(|line| !line.is_empty() && line.len() <= 200 && !line.chars().any(char::is_control)).map(str::to_owned).collect())
}

pub fn git_stage_paths(roots: &[PathBuf], paths: Vec<String>, stage: bool) -> Result<(), String> {
    if paths.is_empty() || paths.len() > 200 { return Err("Wähle zwischen einer und 200 Dateien aus".into()); }
    let mut by_root: Vec<(PathBuf, Vec<String>)> = Vec::new();
    for path in paths {
        if !safe_workspace_path(&path) { return Err("Projektpfad ist nicht freigegeben".into()); }
        let (root, relative) = workspace_path(roots, &path)?;
        if relative.is_empty() || !safe_workspace_path(relative) { return Err("Projektpfad ist nicht freigegeben".into()); }
        let root = fs::canonicalize(root).map_err(|_| "Projektordner ist nicht verfügbar")?;
        if !root.join(".git").exists() { return Err("Dieser Quellordner ist kein Git-Repository".into()); }
        let group = if let Some(group) = by_root.iter_mut().find(|(candidate, _)| *candidate == root) { group } else {
            by_root.push((root, Vec::new())); by_root.last_mut().ok_or("Git-Status nicht verfügbar")?
        };
        group.1.push(relative.to_owned());
    }
    for (root, paths) in by_root {
        let mut args: Vec<&str> = if stage { vec!["add", "--"] } else if run_git_command(&root, &["rev-parse", "--verify", "HEAD"], Duration::from_secs(5), 1024, "Git-Referenz").is_ok() {
            vec!["reset", "-q", "HEAD", "--"]
        } else {
            let status = git_status(std::slice::from_ref(&root))?;
            if paths.iter().any(|path| !status.entries.iter().any(|entry| entry.path == *path && entry.status.starts_with('A'))) {
                return Err("Vor dem ersten Commit können nur neu hinzugefügte Dateien unstaged werden".into());
            }
            vec!["rm", "--cached", "-q", "--"]
        };
        args.extend(paths.iter().map(String::as_str));
        run_git_command(&root, &args, Duration::from_secs(15), 16_000, if stage { "Dateien stagen" } else { "Dateien unstagen" })?;
    }
    Ok(())
}

pub fn git_create_branch(roots: &[PathBuf], name: &str) -> Result<(), String> {
    validate_branch_name(name)?;
    let root = single_git_root(roots)?;
    run_git_command(&root, &["switch", "-c", name], Duration::from_secs(12), 16_000, "Branch erstellen")?;
    Ok(())
}

pub fn git_switch_branch(roots: &[PathBuf], name: &str) -> Result<(), String> {
    validate_branch_name(name)?;
    let root = single_git_root(roots)?;
    run_git_command(&root, &["switch", "--", name], Duration::from_secs(12), 16_000, "Branch wechseln")?;
    Ok(())
}

fn validate_branch_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > 160 || name.starts_with('-') || name.starts_with('/') || name.ends_with('/')
        || name.contains("..") || name.contains("@{") || name.chars().any(|character| character.is_control() || character.is_whitespace() || "~^:?*[\\".contains(character))
    { return Err("Branch-Name ist ungültig".into()); }
    Ok(())
}

pub fn git_commit_staged(roots: &[PathBuf], message: &str) -> Result<String, String> {
    if message.trim().is_empty() || message.chars().count() > 500 || message.chars().any(char::is_control) {
        return Err("Commit-Nachricht ist ungültig".into());
    }
    let root = single_git_root(roots)?;
    let staged = run_git_command(&root, &["diff", "--cached", "--name-only", "-z"], Duration::from_secs(8), 64_000, "Gestagte Änderungen")?;
    if staged.is_empty() { return Err("Es gibt keine gestagten Änderungen für einen Commit".into()); }
    let output = run_git_command(&root, &["commit", "-m", message.trim()], Duration::from_secs(20), 32_000, "Commit")?;
    String::from_utf8(output).map_err(|_| "Git-Commit-Ausgabe enthält ungültige Zeichen".into())
}

fn run_git_command(root: &Path, args: &[&str], timeout: Duration, max_output: usize, label: &str) -> Result<Vec<u8>, String> {
    let executable = resolve_executable("git", root)?;
    let mut command = Command::new(&executable);
    command
        .current_dir(executable.parent().ok_or("Git-Installationsordner fehlt")?)
        .arg("-C")
        .arg(root)
        .args(["-c", "core.fsmonitor=false", "-c", "core.untrackedCache=false", "--no-pager"])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env_clear();
    for key in [
        "PATH", "Path", "PATHEXT", "SystemRoot", "WINDIR", "COMSPEC", "TEMP", "TMP",
        "USERPROFILE", "HOME", "HOMEDRIVE", "HOMEPATH", "APPDATA", "LOCALAPPDATA",
        "PROGRAMDATA", "CARGO_HOME", "RUSTUP_HOME",
    ] {
        if let Some(value) = env::var_os(key) { command.env(key, value); }
    }
    let null_config = if cfg!(windows) { "NUL" } else { "/dev/null" };
    command.env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", null_config)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_PAGER", "cat");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child = command.spawn().map_err(|_| "Git konnte nicht gestartet werden. Prüfe, ob Git installiert ist.")?;
    let stdout = child.stdout.take().ok_or("Git-Ausgabe konnte nicht gelesen werden")?;
    let stderr = child.stderr.take().ok_or("Git-Ausgabe konnte nicht gelesen werden")?;
    let stdout_bytes = Arc::new(Mutex::new((Vec::new(), false)));
    let stdout_result = Arc::clone(&stdout_bytes);
    let stdout_reader = thread::spawn(move || collect_bounded_bytes(stdout, stdout_result, max_output));
    let stderr_result = Arc::new(Mutex::new((Vec::new(), false)));
    let stderr_capture = Arc::clone(&stderr_result);
    let stderr_reader = thread::spawn(move || collect_bounded_bytes(stderr, stderr_capture, 8_192));
    let started = Instant::now();
    let mut timed_out = false;
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|_| "Git-Status konnte nicht gelesen werden")? {
            break status;
        }
        if started.elapsed() >= timeout {
            timed_out = true;
            terminate_process_tree(child.id());
            let _ = child.kill();
            break child.wait().map_err(|_| "Git konnte nicht beendet werden")?;
        }
        thread::sleep(Duration::from_millis(25));
    };
    let _ = stdout_reader.join();
    let _ = stderr_reader.join();
    if timed_out {
        return Err(format!("{label} dauerte zu lange und wurde beendet"));
    }
    let (stdout, overflow) = stdout_bytes.lock().map_err(|_| "Git-Ausgabe konnte nicht gelesen werden")?.clone();
    if overflow {
        return Err(format!("{label} überschreitet die Ausgabegrenze"));
    }
    if !status.success() {
        return Err(format!("{label} ist nicht verfügbar. Prüfe, ob der Quellordner ein Git-Repository ist."));
    }
    Ok(stdout)
}

fn collect_bounded_bytes<R: Read>(mut reader: R, output: Arc<Mutex<(Vec<u8>, bool)>>, limit: usize) {
    let mut buffer = [0u8; 8192];
    loop {
        let count = match reader.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(count) => count,
        };
        if let Ok(mut output) = output.lock() {
            let remaining = limit.saturating_sub(output.0.len());
            output.0.extend_from_slice(&buffer[..count.min(remaining)]);
            output.1 |= count > remaining;
        }
    }
}

fn collect_files(
    root: &Path,
    directory: &Path,
    prefix: &str,
    depth: usize,
    output: &mut Vec<String>,
    path_chars: &mut usize,
) -> Result<(), String> {
    if depth > 16 || output.len() >= MAX_AGENT_FILES || *path_chars >= MAX_AGENT_PATH_CHARS {
        return Ok(());
    }
    let mut entries = fs::read_dir(directory)
        .map_err(|_| "Projektordner konnte nicht gelesen werden")?
        .filter_map(Result::ok)
        .collect::<Vec<_>>();
    entries.sort_by_key(|entry| entry.file_name().to_string_lossy().to_ascii_lowercase());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !allowed_name(&name) {
            continue;
        }
        let metadata = match fs::symlink_metadata(entry.path()) {
            Ok(metadata) if !metadata.file_type().is_symlink() => metadata,
            _ => continue,
        };
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if metadata.file_attributes() & 0x400 != 0 {
                continue;
            }
        }
        let path = entry.path();
        if metadata.is_dir() {
            collect_files(root, &path, prefix, depth + 1, output, path_chars)?;
        } else if metadata.is_file() && metadata.len() <= MAX_FILE_BYTES {
            let relative = path
                .strip_prefix(root)
                .map_err(|_| "Datei liegt außerhalb des Projekts")?
                .to_string_lossy()
                .replace('\\', "/");
            let relative = format!("{prefix}{relative}");
            if !safe_workspace_path(&relative) {
                continue;
            }
            if *path_chars + relative.chars().count() + 1 > MAX_AGENT_PATH_CHARS {
                return Ok(());
            }
            *path_chars += relative.chars().count() + 1;
            output.push(relative);
            if output.len() >= MAX_AGENT_FILES {
                return Ok(());
            }
        }
    }
    Ok(())
}

fn read_limited_file(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "Datei ist zu groß"));
    }
    Ok(bytes)
}

pub fn read_file(roots: &[PathBuf], path: &str) -> Result<AgentFileRead, String> {
    let (_root, target, _relative) = resolved_workspace_path(roots, path)?;
    let metadata = fs::metadata(&target).map_err(|_| "Datei nicht verfügbar")?;
    if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES {
        return Err("Datei ist zu groß oder kein Textdokument".into());
    }
    let bytes = read_limited_file(&target).map_err(|_| "Datei konnte nicht gelesen werden")?;
    if bytes.len() as u64 > MAX_FILE_BYTES || bytes.contains(&0) {
        return Err("Datei ist zu groß oder kein Textdokument".into());
    }
    let full = String::from_utf8(bytes.clone()).map_err(|_| "Datei ist kein UTF-8-Text")?;
    let end = full
        .char_indices()
        .nth(MAX_SOURCE_CHARS)
        .map(|(index, _)| index)
        .unwrap_or(full.len());
    Ok(AgentFileRead {
        path: path.to_owned(),
        content: full[..end].to_owned(),
        sha256: sha256(&bytes),
        truncated: end < full.len(),
    })
}

pub fn read_editor_file(roots: &[PathBuf], path: &str) -> Result<EditorFile, String> {
    let (_root, target, _relative) = resolved_workspace_path(roots, path)?;
    let metadata = fs::metadata(&target).map_err(|_| "Datei nicht verfügbar")?;
    if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES {
        return Err("Datei ist zu groß oder kein Textdokument".into());
    }
    let bytes = read_limited_file(&target).map_err(|_| "Datei konnte nicht gelesen werden")?;
    if bytes.len() as u64 > MAX_FILE_BYTES || bytes.contains(&0) {
        return Err("Datei ist zu groß oder kein Textdokument".into());
    }
    let content = String::from_utf8(bytes.clone()).map_err(|_| "Datei ist kein UTF-8-Text")?;
    Ok(EditorFile { path: path.to_owned(), content, sha256: sha256(&bytes) })
}

pub fn save_editor_file(roots: &[PathBuf], path: &str, expected_sha256: &str, content: &str) -> Result<String, String> {
    if expected_sha256.len() != 64 || !expected_sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
        || content.as_bytes().len() > MAX_FILE_BYTES as usize || content.contains('\0') {
        return Err("Datei oder Datei-Stand ist ungültig".into());
    }
    let (_root, target, _relative) = resolved_workspace_path(roots, path)?;
    let metadata = fs::metadata(&target).map_err(|_| "Datei nicht verfügbar")?;
    if !metadata.is_file() || metadata.permissions().readonly() {
        return Err("Datei kann nicht sicher gespeichert werden".into());
    }
    let current = read_limited_file(&target).map_err(|_| "Datei konnte nicht gelesen werden")?;
    if sha256(&current) != expected_sha256.to_ascii_lowercase() {
        return Err("Die Datei wurde seit dem Öffnen geändert. Lade sie neu, bevor du speicherst.".into());
    }
    if current.contains(&0) || String::from_utf8(current.clone()).is_err() {
        return Err("Binärdateien oder Dateien mit ungültiger Kodierung können nicht gespeichert werden".into());
    }
    let verified = read_limited_file(&target).map_err(|_| "Datei konnte nicht gelesen werden")?;
    if sha256(&verified) != expected_sha256.to_ascii_lowercase() {
        return Err("Die Datei wurde während des Speicherns verändert. Nichts wurde geschrieben.".into());
    }
    write_atomic(&target, content.as_bytes(), Some(metadata.permissions()))?;
    Ok(sha256(content.as_bytes()))
}

pub fn apply_patch(
    roots: &[PathBuf],
    history: &ChangeHistory,
    path: &str,
    expected_sha256: &str,
    patch: &str,
) -> Result<FileChangeResult, String> {
    update_agent_file(roots, history, path, expected_sha256, |original| apply_unified_patch(path, original, patch))
}

const MAX_AGENT_EXCERPT_BYTES: usize = 128_000;

pub fn agent_excerpt(content: &str, start: usize, end: usize) -> Result<std::ops::Range<usize>, String> {
    if start == 0 && end == 0 {
        return Ok(0..content.len());
    }
    if start == 0 || end == 0 || end < start || end - start >= 600 {
        return Err("Wähle höchstens 600 Zeilen".into());
    }
    let total_lines = content.split_inclusive('\n').count().max(1);
    if start > total_lines {
        return Err("Startzeile liegt außerhalb der Datei".into());
    }
    let clamped_end = end.min(total_lines);
    let mut lines = content.split_inclusive('\n');
    let offset = lines.by_ref().take(start - 1).map(str::len).sum::<usize>();
    let mut length = 0;
    for _ in start..=clamped_end {
        if let Some(line) = lines.next() {
            length += line.len();
        }
    }
    if length > MAX_AGENT_EXCERPT_BYTES { return Err("Ausschnitt größer als 128.000 Bytes. Wähle weniger Zeilen.".into()); }
    Ok(offset..offset + length)
}

pub fn edit_agent_excerpt(
    roots: &[PathBuf], history: &ChangeHistory, path: &str, expected_sha256: &str,
    start: usize, end: usize, find: &str, replacement: &str,
) -> Result<FileChangeResult, String> {
    let find_norm = find.replace("\r\n", "\n");
    let repl_norm = replacement.replace("\r\n", "\n");
    if find_norm.trim().is_empty() || find_norm.len() > MAX_AGENT_EXCERPT_BYTES || repl_norm.len() > MAX_AGENT_EXCERPT_BYTES
        || find_norm == repl_norm || find_norm.contains('\0') || repl_norm.contains('\0') {
        return Err("Ungültige oder unveränderte Textersetzung".into());
    }
    update_agent_file(roots, history, path, expected_sha256, |original| {
        let range = if start == 0 && end == 0 {
            0..original.len()
        } else {
            agent_excerpt(original, start, end)?
        };
        let exact_match = {
            let section = &original[range.clone()];
            let normalized = section.replace("\r\n", "\n");
            if let Some(at) = normalized.find(&find_norm) {
                let next = at + normalized[at..].chars().next().unwrap().len_utf8();
                if normalized[next..].contains(&find_norm) {
                    return Err("Originaltext ist mehrdeutig. Verwende etwas mehr Kontext.".into());
                }
                Some((range.clone(), at, find_norm.len()))
            } else {
                None
            }
        };

        let (changed, final_replacement) = if let Some((search_range, at, normalized_len)) = exact_match {
            let section = &original[search_range.clone()];
            let original_offset = |boundary| {
                let mut index = 0;
                for _ in 0..boundary {
                    if section.as_bytes()[index..].starts_with(b"\r\n") { index += 1; }
                    index += 1;
                }
                search_range.start + index
            };
            let repl = if section.contains("\r\n") { repl_norm.replace('\n', "\r\n") } else { repl_norm.to_owned() };
            (original_offset(at)..original_offset(at + normalized_len), repl)
        } else {
            // Fallback: trailing-whitespace-trimmed unique line-window match
            let find_lines: Vec<&str> = find_norm.lines().map(|l| l.trim_end()).collect();
            if find_lines.is_empty() {
                return Err("Originaltext fehlt in der Datei".into());
            }
            let mut orig_spans: Vec<(usize, usize, &str)> = Vec::new();
            let mut offset = range.start;
            for raw_line in original[range.clone()].split_inclusive('\n') {
                let len = raw_line.len();
                let trimmed = raw_line.trim_end_matches(['\r', '\n']).trim_end();
                orig_spans.push((offset, offset + len, trimmed));
                offset += len;
            }
            if orig_spans.len() < find_lines.len() {
                return Err("Originaltext fehlt in der Datei".into());
            }
            let mut matches: Vec<(usize, usize)> = Vec::new();
            for win_start in 0..=(orig_spans.len() - find_lines.len()) {
                let ok = (0..find_lines.len()).all(|j| orig_spans[win_start + j].2 == find_lines[j]);
                if ok {
                    let byte_start = orig_spans[win_start].0;
                    let last_end = orig_spans[win_start + find_lines.len() - 1].1;
                    let has_nl = original[..last_end].ends_with('\n');
                    let trimmed_end = if !find_norm.ends_with('\n') && has_nl {
                        original[..last_end].trim_end_matches(['\r', '\n']).len()
                    } else {
                        last_end
                    };
                    matches.push((byte_start, trimmed_end));
                }
            }
            if matches.is_empty() {
                return Err("Originaltext fehlt in der Datei".into());
            }
            if matches.len() > 1 {
                return Err("Originaltext ist mehrdeutig. Verwende etwas mehr Kontext.".into());
            }
            let (m_start, m_end) = matches[0];
            let repl = if original.contains("\r\n") { repl_norm.replace('\n', "\r\n") } else { repl_norm.to_owned() };
            (m_start..m_end, repl)
        };

        let mut updated = original.to_owned();
        updated.replace_range(changed, &final_replacement);
        Ok(updated)
    })
}

fn update_agent_file(
    roots: &[PathBuf], history: &ChangeHistory, path: &str, expected_sha256: &str,
    update: impl FnOnce(&str) -> Result<String, String>,
) -> Result<FileChangeResult, String> {
    if expected_sha256.len() != 64 || !expected_sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("Der Datei-Stand ist ungültig. Lies die Datei erneut.".into());
    }
    let (root, target, relative) = resolved_workspace_path(roots, path)?;
    let metadata = fs::metadata(&target).map_err(|_| "Datei nicht verfügbar")?;
    if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES || metadata.permissions().readonly() {
        return Err("Datei kann nicht sicher geändert werden".into());
    }
    let original_bytes = read_limited_file(&target).map_err(|_| "Datei konnte nicht gelesen werden")?;
    let current_hash = sha256(&original_bytes);
    if !current_hash.eq_ignore_ascii_case(expected_sha256) {
        return Err("Die Datei wurde seit dem Lesen geändert. Nichts wurde geschrieben; lies die Datei erneut.".into());
    }
    if original_bytes.contains(&0) {
        return Err("Binärdateien können nicht geändert werden".into());
    }
    let original = String::from_utf8(original_bytes).map_err(|_| "Datei ist kein UTF-8-Text")?;
    let updated = update(&original)?;
    if updated.as_bytes().len() > MAX_FILE_BYTES as usize {
        return Err("Die geänderte Datei überschreitet die Größenbegrenzung".into());
    }
    let current = read_limited_file(&target).map_err(|_| "Datei konnte nicht gelesen werden")?;
    if sha256(&current) != current_hash {
        return Err("Die Datei wurde während der Änderung verändert. Nichts wurde geschrieben; lies sie erneut.".into());
    }
    write_atomic(&target, updated.as_bytes(), Some(metadata.permissions()))?;
    let next_hash = sha256(updated.as_bytes());
    let change = FileChangeResult {
        id: random_id(),
        path: path.to_owned(),
        before: original,
        after: updated.clone(),
        sha256: next_hash.clone(),
        created: false,
    };
    store_change(
        history,
        AppliedChange {
            id: change.id.clone(),
            root,
            path: target,
            relative,
            before: change.before.clone(),
            after_hash: next_hash,
            created: false,
        },
    )?;
    Ok(change)
}

pub fn create_file(
    roots: &[PathBuf],
    history: &ChangeHistory,
    path: &str,
    content: &str,
) -> Result<FileChangeResult, String> {
    if !safe_workspace_path(path) || content.as_bytes().len() > MAX_FILE_BYTES as usize || content.contains('\0') {
        return Err("Neue Datei oder Inhalt ist ungültig".into());
    }
    let (root, relative) = workspace_path(roots, path)?;
    let root = fs::canonicalize(root).map_err(|_| "Projektordner ist nicht verfügbar")?;
    let (parent_relative, filename) = relative.rsplit_once('/').unwrap_or(("", relative));
    if !allowed_name(filename) {
        return Err("Dateiname ist nicht freigegeben".into());
    }
    let parent = if parent_relative.is_empty() {
        root.clone()
    } else {
        create_safe_directories(&root, parent_relative)?
    };
    let target = parent.join(filename);
    let relative = if roots.len() > 1 { path.to_owned() } else { relative.to_owned() };
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                "Datei existiert bereits. Verwende eine gezielte Bearbeitung."
            } else {
                "Neue Datei konnte nicht angelegt werden"
            }
        })?;
    if file.write_all(content.as_bytes()).and_then(|_| file.sync_all()).is_err() {
        drop(file);
        let _ = fs::remove_file(&target);
        return Err("Neue Datei konnte nicht vollständig gespeichert werden".into());
    }
    let before = String::new();
    let created = true;
    let next_hash = sha256(content.as_bytes());
    let change = FileChangeResult {
        id: random_id(),
        path: path.to_owned(),
        before: before.clone(),
        after: content.to_owned(),
        sha256: next_hash.clone(),
        created,
    };
    store_change(
        history,
        AppliedChange {
            id: change.id.clone(),
            root,
            path: target,
            relative,
            before,
            after_hash: next_hash,
            created,
        },
    )?;
    Ok(change)
}

fn create_safe_directories(root: &Path, relative: &str) -> Result<PathBuf, String> {
    if !safe_workspace_path(relative) {
        return Err("Zielordner ist nicht freigegeben".into());
    }
    let mut current = root.to_path_buf();
    for segment in relative.split('/') {
        current.push(segment);
        match fs::symlink_metadata(&current) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() || !metadata.is_dir() {
                    return Err("Der Zielpfad enthält eine Verknüpfung oder keinen Ordner".into());
                }
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    if metadata.file_attributes() & 0x400 != 0 {
                        return Err("Verknüpfungen werden nicht unterstützt".into());
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&current).map_err(|_| "Zielordner konnte nicht angelegt werden")?;
            }
            Err(_) => return Err("Zielordner konnte nicht geprüft werden".into()),
        }
        let canonical = fs::canonicalize(&current).map_err(|_| "Zielordner konnte nicht geöffnet werden")?;
        if !canonical.starts_with(root) {
            return Err("Zielordner liegt außerhalb des Projekts".into());
        }
        current = canonical;
    }
    Ok(current)
}

pub fn undo_change(roots: &[PathBuf], history: &ChangeHistory, id: &str) -> Result<String, String> {
    if id.is_empty() || id.len() > 80 || !id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-') {
        return Err("Änderung wurde nicht gefunden".into());
    }
    let mut changes = history.0.lock().map_err(|_| "Änderungsverlauf ist nicht verfügbar")?;
    let index = changes.iter().position(|change| change.id == id).ok_or("Änderung wurde nicht gefunden")?;
    let change = changes.get(index).ok_or("Änderung wurde nicht gefunden")?;
    let active_roots = roots.iter().filter_map(|root| fs::canonicalize(root).ok()).collect::<Vec<_>>();
    if !active_roots.iter().any(|root| root == &change.root) {
        return Err("Öffne das Projekt mit dieser Änderung, um sie rückgängig zu machen".into());
    }
    let relative_path = change.path.strip_prefix(&change.root)
        .map_err(|_| "Der Dateipfad ist nicht mehr gültig")?
        .to_str().ok_or("Der Dateipfad ist nicht mehr gültig")?
        .replace('\\', "/");
    let target = resolve(&change.root, &relative_path)?;
    if target != change.path {
        return Err("Der Dateipfad hat sich geändert. Undo wurde abgebrochen.".into());
    }
    let current = read_limited_file(&target).map_err(|_| "Datei ist für Undo nicht verfügbar")?;
    if sha256(&current) != change.after_hash {
        return Err("Die Datei wurde nach der Agentenänderung erneut geändert. Undo wurde abgebrochen.".into());
    }
    if change.created {
        fs::remove_file(&target).map_err(|_| "Neue Datei konnte nicht entfernt werden")?;
    } else {
        let original = change.before.as_bytes();
        let metadata = fs::metadata(&target).map_err(|_| "Datei ist für Undo nicht verfügbar")?;
        write_atomic(&target, original, Some(metadata.permissions()))?;
    }
    let relative = change.relative.clone();
    changes.remove(index);
    Ok(relative)
}

fn store_change(history: &ChangeHistory, change: AppliedChange) -> Result<(), String> {
    let mut changes = history.0.lock().map_err(|_| "Änderungsverlauf ist nicht verfügbar")?;
    changes.push_back(change);
    while changes.len() > MAX_CHANGE_HISTORY {
        changes.pop_front();
    }
    Ok(())
}

fn write_atomic(path: &Path, bytes: &[u8], permissions: Option<fs::Permissions>) -> Result<(), String> {
    let parent = path.parent().ok_or("Zielordner ist nicht verfügbar")?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent).map_err(|_| "Temporäre Datei konnte nicht erstellt werden")?;
    temporary.write_all(bytes).map_err(|_| "Datei konnte nicht geschrieben werden")?;
    temporary.flush().and_then(|_| temporary.as_file().sync_all()).map_err(|_| "Datei konnte nicht vollständig geschrieben werden")?;
    if let Some(permissions) = permissions {
        temporary.as_file().set_permissions(permissions).map_err(|_| "Dateiberechtigungen konnten nicht erhalten werden")?;
    }
    temporary.persist(path).map_err(|_| "Datei konnte nicht atomar ersetzt werden")?;
    Ok(())
}

fn random_id() -> String {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    let mut bytes = [0u8; 18];
    OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

fn sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut value = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut value, "{byte:02x}");
    }
    value
}

fn apply_unified_patch(name: &str, original: &str, patch: &str) -> Result<String, String> {
    if !safe_workspace_path(name) || patch.len() > MAX_PATCH_BYTES {
        return Err("Der Patch ist ungültig oder zu groß".into());
    }
    let eol = if original.contains("\r\n") { "\r\n" } else { "\n" };
    let final_newline = original.ends_with('\n');
    let original_lines = original
        .split_terminator('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line).to_owned())
        .collect::<Vec<_>>();
    let mut lines = patch.replace("\r\n", "\n").split('\n').map(str::to_owned).collect::<Vec<_>>();
    if lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    if lines.len() < 3 || lines[0] != format!("--- a/{name}") || lines[1] != format!("+++ b/{name}") {
        return Err("Der Patch darf ausschließlich die angeforderte Datei ändern".into());
    }
    let mut output = Vec::new();
    let mut source_cursor = 0usize;
    let mut cursor = 2usize;
    let mut hunk_count = 0usize;
    let mut deleted_lines = 0usize;
    while cursor < lines.len() {
        let (old_start, old_count, new_count) = parse_hunk_header(&lines[cursor])
            .ok_or("Der Patch enthält einen ungültigen Hunk-Header")?;
        cursor += 1;
        let mut removed = Vec::new();
        let mut replacement = Vec::new();
        while cursor < lines.len() && !lines[cursor].starts_with("@@") {
            let line = &lines[cursor];
            if line == "\\ No newline at end of file" {
                cursor += 1;
                continue;
            }
            if line.is_empty() {
                return Err("Der Patch enthält eine leere, nicht markierte Diff-Zeile".into());
            }
            let Some(kind) = line.get(..1) else {
                return Err("Der Patch enthält eine nicht unterstützte Diff-Zeile".into());
            };
            let value = &line[1..];
            match kind {
                " " => { removed.push(value.to_owned()); replacement.push(value.to_owned()); }
                "-" => { removed.push(value.to_owned()); deleted_lines += 1; }
                "+" => replacement.push(value.to_owned()),
                _ => return Err("Der Patch enthält eine nicht unterstützte Diff-Zeile".into()),
            }
            cursor += 1;
        }
        let counts_match = removed.len() == old_count && replacement.len() == new_count;
        let exact_position = old_start.filter(|&start| {
            counts_match && start >= source_cursor
                && original_lines.get(start..start.saturating_add(removed.len())) == Some(removed.as_slice())
        });
        let start = exact_position.or_else(|| {
            find_unique_context(&original_lines, &removed).filter(|&start| start >= source_cursor)
        }).ok_or("Der Patch-Kontext fehlt, ist mehrdeutig oder überlappt einen anderen Abschnitt.")?;
        output.extend_from_slice(&original_lines[source_cursor..start]);
        output.extend(replacement);
        source_cursor = start + removed.len();
        hunk_count += 1;
    }
    if hunk_count == 0 {
        return Err("Der Patch enthält keine Änderungen".into());
    }
    if original_lines.len() > 1 && deleted_lines >= original_lines.len() {
        return Err("Der Patch würde die gesamte Datei ersetzen. Ändere nur die benötigten Abschnitte.".into());
    }
    output.extend_from_slice(&original_lines[source_cursor..]);
    let mut updated = output.join(eol);
    if final_newline && !output.is_empty() {
        updated.push_str(eol);
    }
    if updated == original {
        return Err("Der Patch würde den Dateiinhalt nicht ändern.".into());
    }
    Ok(updated)
}

fn parse_hunk_header(line: &str) -> Option<(Option<usize>, usize, usize)> {
    if line.trim() == "@@" {
        return Some((None, 0, 0));
    }
    let contents = line.strip_prefix("@@")?.split_once("@@")?.0.trim();
    let mut values = contents.split_whitespace();
    let old = values.next()?;
    let new = values.next()?;
    let parse_range = |value: &str, prefix: char| -> Option<(usize, usize)> {
        let raw = value.strip_prefix(prefix)?;
        let (start, count) = raw.split_once(',').map_or((raw, None), |(s, c)| (s, Some(c)));
        Some((start.parse().ok()?, count.map_or(Some(1), |value| value.parse().ok())?))
    };
    let (old_start, old_count) = parse_range(old, '-')?;
    let (_, new_count) = parse_range(new, '+')?;
    Some((Some(old_start.saturating_sub(usize::from(old_count > 0))), old_count, new_count))
}

fn find_unique_context(lines: &[String], context: &[String]) -> Option<usize> {
    if context.is_empty() {
        return None;
    }
    let mut matches = lines.windows(context.len()).enumerate()
        .filter(|(_, window)| *window == context);
    let (start, _) = matches.next()?;
    if matches.next().is_some() { return None; }
    Some(start)
}

pub fn run_command(
    roots: &[PathBuf],
    state: &RunningCommand,
    action_id: String,
    program: String,
    args: Vec<String>,
    reason: String,
    approve: impl FnOnce(&Path, &Path, &[String]) -> Result<(), String>,
) -> Result<AgentCommandResult, String> {
    if roots.len() != 1 {
        return Err("Lokale Befehle benötigen genau einen Quellordner im Projekt".into());
    }
    if action_id.is_empty() || action_id.len() > 100 || !action_id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
        || !valid_program(&program)
        || args.len() > 32
        || serde_json::to_string(&args).map_or(true, |s| s.len() > 2400)
        || reason.trim().is_empty()
        || reason.chars().count() > 300
    {
        return Err("Der angeforderte Befehl ist ungültig".into());
    }
    if state.running.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).is_err() {
        return Err("Ein lokaler Befehl läuft bereits".into());
    }
    match state.action_id.lock() {
        Ok(mut current_id) => {
            state.cancelled.store(false, Ordering::Release);
            *current_id = Some(action_id.clone());
        }
        Err(_) => {
            state.running.store(false, Ordering::Release);
            return Err("Befehlsstatus ist nicht verfügbar".into());
        }
    }
    let result = run_command_inner(roots, state, action_id, program, args, approve, Duration::from_secs(180));
    if let Ok(mut current_id) = state.action_id.lock() {
        if let Ok(mut child) = state.child.lock() {
            child.take();
        }
        state.cancelled.store(false, Ordering::Release);
        current_id.take();
        state.running.store(false, Ordering::Release);
    }
    result
}

fn run_command_inner(
    roots: &[PathBuf],
    state: &RunningCommand,
    action_id: String,
    program: String,
    mut args: Vec<String>,
    approve: impl FnOnce(&Path, &Path, &[String]) -> Result<(), String>,
    timeout: Duration,
) -> Result<AgentCommandResult, String> {
    let root = fs::canonicalize(&roots[0]).map_err(|_| "Projektordner ist nicht verfügbar")?;
    let (executable, executed_program) = match resolve_executable(&program, &root) {
        Ok(executable) => (executable, program),
        Err(_) if program.eq_ignore_ascii_case("npm") => {
            let node = resolve_executable("node", &root)?;
            let directory = node.parent().ok_or("Node.js-Installation nicht gefunden")?;
            let cli = fs::canonicalize(directory.join("node_modules/npm/bin/npm-cli.js"))
                .map_err(|_| "npm wurde in der Node.js-Installation nicht gefunden")?;
            if !cli.starts_with(directory) || !cli.is_file() || inside_root(&cli, &root) {
                return Err("Der npm-Startpfad ist nicht freigegeben".into());
            }
            args.insert(0, cli.to_string_lossy().into_owned());
            (node, "node".to_owned())
        }
        Err(error) => return Err(error),
    };
    approve(&root, &executable, &args)?;
    run_command_with_executable(&[root], state, action_id, executed_program, args, timeout, executable)
}

fn run_command_with_executable(
    roots: &[PathBuf],
    state: &RunningCommand,
    action_id: String,
    program: String,
    args: Vec<String>,
    timeout: Duration,
    executable: PathBuf,
) -> Result<AgentCommandResult, String> {
    let root = fs::canonicalize(&roots[0]).map_err(|_| "Projektordner ist nicht verfügbar")?;
    let mut command = Command::new(executable);
    command.args(&args).current_dir(&root).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).env_clear();
    for key in [
        "PATH", "Path", "PATHEXT", "SystemRoot", "WINDIR", "COMSPEC", "TEMP", "TMP",
        "USERPROFILE", "HOME", "HOMEDRIVE", "HOMEPATH", "APPDATA", "LOCALAPPDATA",
        "PROGRAMDATA", "CARGO_HOME", "RUSTUP_HOME",
    ] {
        if let Some(value) = env::var_os(key) {
            command.env(key, value);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    if state.cancelled.load(Ordering::Acquire) {
        return Err("Befehl wurde abgebrochen".into());
    }
    let mut child = command.spawn().map_err(|_| "Der freigegebene Befehl konnte nicht gestartet werden")?;
    let stdout = child.stdout.take().ok_or("Befehlsausgabe konnte nicht gelesen werden")?;
    let stderr = child.stderr.take().ok_or("Befehlsausgabe konnte nicht gelesen werden")?;
    let output = Arc::new(Mutex::new((String::new(), false)));
    let stdout_output = Arc::clone(&output);
    let stdout_reader = thread::spawn(move || collect_output(stdout, "stdout", stdout_output));
    let stderr_output = Arc::clone(&output);
    let stderr_reader = thread::spawn(move || collect_output(stderr, "stderr", stderr_output));
    let process_id = child.id();
    {
        let mut current = state.child.lock().map_err(|_| "Befehlsstatus ist nicht verfügbar")?;
        if current.is_some() {
            let _ = child.kill();
            return Err("Ein lokaler Befehl läuft bereits".into());
        }
        *current = Some(child);
    }
    let started = Instant::now();
    let mut timed_out = false;
    let mut cancelled = false;
    let mut termination_requested = false;
    let status: ExitStatus = loop {
        let status = {
            let mut current = state.child.lock().map_err(|_| "Befehlsstatus ist nicht verfügbar")?;
            current.as_mut().ok_or("Befehl wurde beendet")?.try_wait()
                .map_err(|_| "Befehlsstatus konnte nicht gelesen werden")?
        };
        if let Some(status) = status {
            break status;
        }
        if !termination_requested && (state.cancelled.load(Ordering::Acquire) || started.elapsed() >= timeout) {
            cancelled = state.cancelled.load(Ordering::Acquire);
            timed_out = !cancelled;
            terminate_process_tree(process_id);
            if let Ok(mut current) = state.child.lock() {
                if let Some(child) = current.as_mut() {
                    let _ = child.kill();
                }
            }
            termination_requested = true;
        }
        thread::sleep(Duration::from_millis(50));
    };
    if let Ok(mut current) = state.child.lock() {
        current.take();
    }
    // A child process can inherit output pipes after the original process exits.
    let drain_deadline = Instant::now() + Duration::from_millis(500);
    while (!stdout_reader.is_finished() || !stderr_reader.is_finished()) && Instant::now() < drain_deadline {
        thread::sleep(Duration::from_millis(10));
    }
    let fully_drained = stdout_reader.is_finished() && stderr_reader.is_finished();
    let (output, truncated) = output.lock().map_err(|_| "Befehlsausgabe ist nicht verfügbar")?.clone();
    Ok(AgentCommandResult {
        action_id,
        program,
        args,
        code: status.code(),
        signal: exit_signal(&status),
        output,
        truncated: truncated || !fully_drained,
        timed_out,
        cancelled,
        duration_ms: started.elapsed().as_millis() as u64,
    })
}

fn collect_output<R: Read>(mut reader: R, label: &str, output: Arc<Mutex<(String, bool)>>) {
    let mut buffer = [0u8; 4096];
    loop {
        let count = match reader.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(count) => count,
        };
        let text = String::from_utf8_lossy(&buffer[..count]);
        if let Ok(mut output) = output.lock() {
            let remaining = MAX_COMMAND_OUTPUT.saturating_sub(output.0.chars().count());
            let prefixed = format!("{label}: {text}");
            let mut chars = prefixed.chars();
            output.0.extend(chars.by_ref().take(remaining));
            if chars.next().is_some() {
                output.1 = true;
            }
        }
    }
}

fn valid_program(program: &str) -> bool {
    let lower = program.to_ascii_lowercase();
    matches!(
        lower.strip_suffix(".exe").unwrap_or(&lower),
        "git" | "rg" | "node" | "npm" | "pnpm" | "yarn" | "bun" | "deno"
        | "python" | "python3" | "uv" | "pip" | "pytest" | "cargo" | "rustc"
        | "go" | "dotnet" | "java" | "javac" | "gradle" | "mvn" | "php"
        | "composer" | "ruby" | "bundle" | "cmake" | "ninja" | "make"
        | "tsc" | "vite" | "npx" | "winget"
    )
}

fn inside_root(path: &Path, root: &Path) -> bool {
    let candidate = normalized_path(path);
    let root = normalized_path(root);
    candidate == root || candidate.strip_prefix(&root).is_some_and(|tail| tail.starts_with('\\'))
}

fn resolve_executable(program: &str, root: &Path) -> Result<PathBuf, String> {
    if !valid_program(program) {
        return Err("Dieses Programm ist für lokale Befehle nicht freigegeben".into());
    }
    let lower = program.to_ascii_lowercase();
    let file_name = if lower.ends_with(".exe") { lower } else { format!("{lower}.exe") };

    let path_environment = env::var_os("PATH").unwrap_or_default();
    for directory in env::split_paths(&path_environment) {
        if let Some(executable) = executable_in_directory(&directory, &file_name, root) {
            return Ok(executable);
        }
    }
    Err("Das installierte Programm wurde außerhalb des Projektordners nicht gefunden.".into())
}

fn executable_in_directory(directory: &Path, file_name: &str, root: &Path) -> Option<PathBuf> {
    if !directory.is_absolute() {
        return None;
    }
    #[cfg(windows)]
    if !matches!(
        directory.components().next(),
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_))
    ) {
        return None;
    }
    let directory = fs::canonicalize(directory).ok()?;
    let candidate = directory.join(file_name);
    let resolved = fs::canonicalize(&candidate).ok()?;
    if inside_root(&directory, root) || inside_root(&resolved, root)
        || !fs::metadata(&resolved).ok()?.is_file()
    {
        return None;
    }
    Some(resolved)
}

fn normalized_path(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\").to_lowercase().trim_end_matches('\\').to_owned()
}

pub fn cancel_command(state: &RunningCommand, action_id: &str) -> Result<bool, String> {
    let current_id = state.action_id.lock().map_err(|_| "Befehlsstatus ist nicht verfügbar")?;
    if current_id.as_deref() != Some(action_id) {
        return Ok(false);
    }
    state.cancelled.store(true, Ordering::Release);
    let mut current = state.child.lock().map_err(|_| "Befehlsstatus ist nicht verfügbar")?;
    let Some(child) = current.as_mut() else { return Ok(true); };
    terminate_process_tree(child.id());
    let _ = child.kill();
    Ok(true)
}

fn terminate_process_tree(process_id: u32) {
    #[cfg(windows)]
    {
        let windows = env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
        let taskkill = PathBuf::from(windows).join("System32").join("taskkill.exe");
        if taskkill.is_file() {
            let _ = Command::new(taskkill)
                .args(["/PID", &process_id.to_string(), "/T", "/F"])
                .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
                .env_clear().status();
        }
    }
    #[cfg(not(windows))]
    let _ = process_id;
}

#[cfg(unix)]
fn exit_signal(status: &ExitStatus) -> Option<i32> {
    use std::os::unix::process::ExitStatusExt;
    status.signal()
}
#[cfg(not(unix))]
fn exit_signal(_status: &ExitStatus) -> Option<i32> { None }

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn safe_paths_reject_escape_and_secret_names() {
        assert!(safe_workspace_path("src/main.rs"));
        assert!(safe_workspace_path("@1/src/main.rs"));
        assert!(!safe_workspace_path("../outside"));
        assert!(!safe_workspace_path(".env.production"));
        assert!(!safe_workspace_path("src/id_rsa"));
        assert!(!safe_workspace_path("src\\main.rs"));
        assert!(!safe_workspace_path("CON.txt"));
        for path in [
            "src/my-secrets.yaml", "src/secretstuff.env", "prod-db.txt",
            ".git-credentials", "src/id_rsa_backup", "infra/site.tfstate",
            "config/service.env", ".npmrc", ".netrc",
        ] {
            assert!(!safe_workspace_path(path), "{path}");
        }
        assert!(safe_workspace_path(".gitignore"));
    }

    #[test]
    fn executable_resolution_skips_relative_and_workspace_path_entries() {
        let project = tempfile::tempdir().unwrap();
        let workspace = fs::canonicalize(project.path()).unwrap();
        let directory = workspace.join("tools");
        fs::create_dir(&directory).unwrap();
        fs::write(directory.join("git.exe"), b"fixture").unwrap();
        assert!(executable_in_directory(&directory, "git.exe", &workspace).is_none());
        assert!(executable_in_directory(Path::new("tools"), "git.exe", &workspace).is_none());
        assert!(!valid_program("unexpected-program"));
        assert!(valid_program("Git.EXE"));
    }

    #[test]
    fn shell_scripts_cannot_be_resolved_as_executables() {
        let project = tempfile::tempdir().unwrap();
        for name in ["cmd.bat", "powershell.cmd", "tool.com", "tool.bat"] {
            assert!(resolve_executable(name, project.path()).is_err());
        }
    }

    #[test]
    fn bounded_file_reads_reject_oversized_content() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("large.txt");
        fs::write(&path, vec![b'x'; MAX_FILE_BYTES as usize + 1]).unwrap();
        assert_eq!(read_limited_file(&path).unwrap_err().kind(), std::io::ErrorKind::InvalidData);
        fs::write(&path, "small").unwrap();
        assert_eq!(read_limited_file(&path).unwrap(), b"small");
    }

    #[cfg(windows)]
    #[test]
    fn bulk_replace_rejects_case_aliases_before_writing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Sample.txt");
        fs::write(&path, "original").unwrap();
        let expected = sha256(b"original");
        let requests = ["Sample.txt", "sample.txt"].into_iter().map(|name| TextReplacement {
            path: name.into(),
            expected_sha256: expected.clone(),
            find: "original".into(),
            replace: "updated".into(),
        }).collect();
        assert!(replace_text_in_files(&[dir.path().to_path_buf()], &ChangeHistory::default(), requests).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "original");
    }

    #[test]
    fn scoped_edit_finds_and_changes_only_the_confirmed_excerpt() {
        let dir = tempfile::tempdir().unwrap();
        let roots = [dir.path().to_path_buf()];
        let path = dir.path().join("index.html");
        let before = "/* background: black */\r\nbody {\r\n  background: black;\r\n}\r\n.footer { background: black; }\r\n";
        fs::write(&path, before).unwrap();
        let hits = search_agent_files(&roots, "BACKGROUND", Some("index.html")).unwrap();
        assert_eq!(hits.iter().map(|hit| hit.line).collect::<Vec<_>>(), vec![1, 3, 5]);
        let file = read_editor_file(&roots, "index.html").unwrap();
        assert_eq!(&file.content[agent_excerpt(&file.content, 3, 3).unwrap()], "  background: black;\r\n");
        assert_eq!(&file.content[agent_excerpt(&file.content, 1, 25).unwrap()], before);
        let long_file = "let value = 0;\n".repeat(121);
        assert_eq!(agent_excerpt(&long_file, 1, 120).unwrap().len(), "let value = 0;\n".len() * 120);
        assert!(agent_excerpt(&long_file, 1, 601).is_err());
        assert!(agent_excerpt(&long_file, 0, 1).is_err());
        assert!(agent_excerpt(&long_file, 1, 0).is_err());
        let history = ChangeHistory::default();
        assert!(edit_agent_excerpt(&roots, &history, "index.html", &file.sha256, 1, 1, "  background: black;", "  background: blue;").is_err());
        assert!(edit_agent_excerpt(&roots, &history, "index.html", &file.sha256, 100, 101, "  background: black;", "  background: blue;").is_err());
        assert!(edit_agent_excerpt(&roots, &history, "index.html", &file.sha256, 0, 1, "  background: black;", "  background: blue;").is_err());
        assert!(edit_agent_excerpt(&roots, &history, "index.html", &file.sha256, 3, 5, "background: black;", "background: blue;").is_err());
        let change = edit_agent_excerpt(&roots, &history, "index.html", &file.sha256, 2, 4, "background: black;", "background: blue;").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), before.replace("  background: black;", "  background: blue;"));
        assert!(edit_agent_excerpt(&roots, &history, "index.html", &file.sha256, 2, 4, "background: black;", "background: red;").is_err());
        undo_change(&roots, &history, &change.id).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
    }

    #[test]
    fn patch_requires_exact_file_header_and_matching_context() {
        let original = "const value = 1;\nconsole.log(value);\n";
        let patch = "--- a/src/app.js\n+++ b/src/app.js\n@@ -1,2 +1,2 @@\n const value = 1;\n-console.log(value);\n+console.log(value + 1);";
        assert_eq!(apply_unified_patch("src/app.js", original, patch).unwrap(), "const value = 1;\nconsole.log(value + 1);\n");
        assert!(apply_unified_patch("src/other.js", original, patch).is_err());
        assert!(apply_unified_patch("src/app.js", original.replace("value", "other" ).as_str(), patch).is_err());
    }

    #[test]
    fn patch_repairs_wrong_counts_and_offset_only_for_unique_exact_context() {
        let patch = "--- a/file.txt\n+++ b/file.txt\n@@ -9,3 +9,4 @@\n-old\n+new";
        assert_eq!(apply_unified_patch("file.txt", "first\nold\nlast\n", patch).unwrap(), "first\nnew\nlast\n");
        assert!(apply_unified_patch("file.txt", "old\nold\nlast\n", patch).is_err());
        assert!(apply_unified_patch("file.txt", "first\nchanged\nlast\n", patch).is_err());
    }

    #[test]
    fn insertion_patch_preserves_file_line_endings() {
        let original = "first\r\nlast\r\n";
        let patch = "--- a/file.txt\n+++ b/file.txt\n@@ -2,0 +3,1 @@\n+new";
        assert_eq!(apply_unified_patch("file.txt", original, patch).unwrap(), "first\r\nlast\r\nnew\r\n");
    }

    #[test]
    fn patch_rejects_replacing_every_line_of_a_multiline_file() {
        let patch = "--- a/file.txt\n+++ b/file.txt\n@@ -1,2 +1,2 @@\n-first\n-second\n+new\n+content";
        assert!(apply_unified_patch("file.txt", "first\nsecond\n", patch).is_err());
    }

    #[test]
    fn patch_rejects_stale_hash_and_never_replaces_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("existing.txt");
        fs::write(&target, "old\n").unwrap();
        let history = ChangeHistory::default();
        let patch = "--- a/existing.txt\n+++ b/existing.txt\n@@ -1 +1 @@\n-old\n+new";
        assert!(apply_patch(&[dir.path().to_path_buf()], &history, "existing.txt", &sha256(b"stale"), patch).is_err());
        assert_eq!(fs::read_to_string(target).unwrap(), "old\n");
    }

    #[test]
    fn create_file_does_not_replace_and_undo_removes_only_its_own_content() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let history = ChangeHistory::default();
        let change = create_file(&[root.clone()], &history, "src/new.txt", "created").unwrap();
        assert_eq!(fs::read_to_string(root.join("src/new.txt")).unwrap(), "created");
        assert!(create_file(&[root.clone()], &history, "src/new.txt", "replacement").is_err());
        fs::write(root.join("src/new.txt"), "edited later").unwrap();
        assert!(undo_change(&[root.clone()], &history, &change.id).is_err());
        assert_eq!(fs::read_to_string(root.join("src/new.txt")).unwrap(), "edited later");
    }

    #[test]
    fn successful_undo_restores_existing_content() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        fs::write(root.join("file.txt"), "before\n").unwrap();
        let history = ChangeHistory::default();
        let change = apply_patch(
            &[root.clone()],
            &history,
            "file.txt",
            &sha256(b"before\n"),
            "--- a/file.txt\n+++ b/file.txt\n@@ -1 +1 @@\n-before\n+after",
        ).unwrap();
        assert_eq!(undo_change(&[root.clone()], &history, &change.id).unwrap(), "file.txt");
        assert_eq!(fs::read_to_string(root.join("file.txt")).unwrap(), "before\n");
    }

    #[test]
    fn undo_works_with_multiple_project_roots() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let roots = [first.path().to_path_buf(), second.path().to_path_buf()];
        let history = ChangeHistory::default();
        let change = create_file(&roots, &history, "@1/new.txt", "created").unwrap();
        undo_change(&roots, &history, &change.id).unwrap();
        assert!(!second.path().join("new.txt").exists());
    }

    #[test]
    fn malformed_empty_diff_line_is_rejected_without_panicking() {
        let patch = "--- a/file.txt\n+++ b/file.txt\n@@ -1 +1 @@\n-old\n\n+new";
        assert!(apply_unified_patch("file.txt", "old\n", patch).is_err());
    }

    #[test]
    fn command_policy_rejects_shells_and_control_characters() {
        assert!(!valid_program("cmd"));
        assert!(!valid_program("powershell.exe"));
        assert!(!valid_program("git && whoami"));
        assert!(valid_program("git"));
        assert!(!safe_workspace_path("secrets.json"));
        assert!(!safe_workspace_path("src/.env.local"));
    }

    #[test]
    fn command_output_is_bounded_and_reports_truncation() {
        let output = Arc::new(Mutex::new((String::new(), false)));
        collect_output(
            std::io::Cursor::new(vec![b'x'; MAX_COMMAND_OUTPUT * 2]),
            "stdout",
            Arc::clone(&output),
        );
        let result = output.lock().unwrap();
        assert_eq!(result.0.chars().count(), MAX_COMMAND_OUTPUT);
        assert!(result.1);
        assert!(result.0.starts_with("stdout: "));
    }

    #[test]
    fn git_status_reads_changes_and_filters_sensitive_paths() {
        let root = tempfile::tempdir().unwrap();
        let executable = match resolve_executable("git", root.path()) {
            Ok(path) => path,
            Err(_) => { eprintln!("Skipping Git-status test: git.exe is unavailable"); return; }
        };
        let run = |args: &[&str]| {
            Command::new(&executable).arg("-C").arg(root.path()).args(args)
                .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().unwrap()
        };
        assert!(run(&["init", "--quiet"]).success());
        fs::write(root.path().join("tracked.txt"), "before").unwrap();
        assert!(run(&["add", "--", "tracked.txt"]).success());
        fs::write(root.path().join("tracked.txt"), "after").unwrap();
        fs::write(root.path().join("new.txt"), "new").unwrap();
        fs::write(root.path().join(".env.local"), "secret").unwrap();
        let status = git_status(&[root.path().to_path_buf()]).unwrap();
        assert!(status.entries.iter().any(|entry| entry.path == "tracked.txt" && entry.status == "AM"));
        assert!(status.entries.iter().any(|entry| entry.path == "new.txt" && entry.status == "??"));
        assert!(!status.entries.iter().any(|entry| entry.path.contains(".env")));
    }

    #[test]
    fn git_file_diff_handles_modified_added_and_deleted_files() {
        let root = tempfile::tempdir().unwrap();
        let executable = match resolve_executable("git", root.path()) {
            Ok(path) => path,
            Err(_) => { eprintln!("Skipping Git-diff test: git.exe is unavailable"); return; }
        };
        let run = |args: &[&str]| {
            Command::new(&executable).arg("-C").arg(root.path()).args(args)
                .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().unwrap()
        };
        assert!(run(&["init", "--quiet"]).success());
        assert!(run(&["-c", "user.name=Test", "-c", "user.email=test@example.invalid", "config", "commit.gpgsign", "false"]).success());
        fs::write(root.path().join("changed.txt"), "before\n").unwrap();
        fs::write(root.path().join("deleted.txt"), "remove me\n").unwrap();
        assert!(run(&["add", "--", "changed.txt", "deleted.txt"]).success());
        assert!(run(&["-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "--quiet", "-m", "initial"]).success());
        fs::write(root.path().join("changed.txt"), "after\n").unwrap();
        fs::remove_file(root.path().join("deleted.txt")).unwrap();
        fs::write(root.path().join("added.txt"), "new file\n").unwrap();

        let roots = [root.path().to_path_buf()];
        let changed = git_file_diff(&roots, "changed.txt").unwrap();
        assert_eq!(changed.before, "before\n");
        assert_eq!(changed.after, "after\n");
        let added = git_file_diff(&roots, "added.txt").unwrap();
        assert!(added.before.is_empty());
        assert_eq!(added.after, "new file\n");
        let deleted = git_file_diff(&roots, "deleted.txt").unwrap();
        assert_eq!(deleted.before, "remove me\n");
        assert!(deleted.after.is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn cancellation_terminates_the_matching_child_process() {
        let windows = env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
        let sleeper = PathBuf::from(windows).join("System32").join("ping.exe");
        if !sleeper.is_file() {
            eprintln!("Skipping process-cancellation test: ping.exe is unavailable");
            return;
        }
        let child = Command::new(sleeper)
            .args(["-n", "30", "127.0.0.1"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("could not start the test child process");
        let state = RunningCommand::default();
        *state.action_id.lock().unwrap() = Some("cancel-test".into());
        *state.child.lock().unwrap() = Some(child);
        assert!(cancel_command(&state, "cancel-test").unwrap());
        assert!(state.cancelled.load(Ordering::Acquire));
        let mut child = state.child.lock().unwrap().take().unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if child.try_wait().unwrap().is_some() {
                break;
            }
            assert!(Instant::now() < deadline, "cancelled child remained alive");
            thread::sleep(Duration::from_millis(25));
        }
    }

    #[cfg(windows)]
    #[test]
    fn stopped_command_does_not_run_after_approval_is_rejected() {
        let root = tempfile::tempdir().unwrap();
        if resolve_executable("rg", root.path()).is_err() { return; }
        let state = RunningCommand::default();
        let result = run_command(
            &[root.path().to_path_buf()], &state, "denied".into(), "rg".into(),
            vec!["--version".into()], "Version prüfen".into(), |_, _, args| {
                assert_eq!(args, ["--version"]);
                Err("Befehl wurde abgelehnt.".into())
            },
        );
        assert_eq!(result.err().as_deref(), Some("Befehl wurde abgelehnt."));
        assert!(!state.running.load(Ordering::Acquire));
        assert!(state.child.lock().unwrap().is_none());
    }

    #[cfg(windows)]
    #[test]
    fn command_reports_real_rg_output_when_available() {
        let root = tempfile::tempdir().unwrap();
        if resolve_executable("rg", root.path()).is_err() {
            eprintln!("rg ist auf PATH nicht verfügbar");
            return;
        }
        fs::write(root.path().join("index.html"), "<body>\n  <p>Treffer</p>\n</body>\n").unwrap();
        let args = vec!["-n".into(), "Treffer".into(), "index.html".into()];
        let result = run_command(
            &[root.path().to_path_buf()], &RunningCommand::default(), "rg-test".into(),
            "rg".into(), args.clone(), "Lokalen Treffer prüfen".into(),
            |_, _, _| Ok(()),
        ).unwrap();
        assert_eq!(result.args, args);
        assert_eq!(result.code, Some(0));
        assert!(result.output.contains("2:  <p>Treffer</p>"), "{:?}", result.output);
        assert!(!result.truncated);
    }

    #[cfg(windows)]
    #[test]
    fn command_runtime_expires_at_its_timeout() {
        let root = tempfile::tempdir().unwrap();
        let state = RunningCommand::default();
        let result = run_command_with_executable(
            &[root.path().to_path_buf()],
            &state,
            "timeout-test".into(),
            "test-child-fixture".into(),
            vec!["--ignored".into(), "--exact".into(), "agent::tests::timeout_child_process".into(), "--nocapture".into()],
            Duration::from_millis(150),
            env::current_exe().unwrap(),
        ).unwrap();
        assert!(result.timed_out, "Timeout nicht erkannt: code={:?}, output={:?}", result.code, result.output);
        assert!(!result.cancelled);
    }

    #[test]
    #[ignore = "Wird ausschließlich als isolierter Prozess für den Timeout-Test gestartet"]
    fn timeout_child_process() {
        thread::sleep(Duration::from_secs(30));
    }

    #[cfg(windows)]
    #[test]
    fn windows_reparse_point_paths_are_rejected() {
        use std::os::windows::fs::symlink_dir;
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("secret.txt"), "secret").unwrap();
        let link = root.path().join("linked");
        if let Err(error) = symlink_dir(outside.path(), &link) {
            eprintln!("Skipping reparse-point test: Windows denied symlink creation ({error})");
            return;
        }
        assert!(resolve(root.path(), "linked/secret.txt").is_err());
        assert!(!list_files(&[root.path().to_path_buf()]).unwrap().iter().any(|path| path.starts_with("linked/")));
    }

    #[cfg(unix)]
    #[test]
    fn symlink_paths_are_rejected() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("secret.txt"), "secret").unwrap();
        symlink(outside.path(), dir.path().join("linked")).unwrap();
        assert!(resolve(dir.path(), "linked/secret.txt").is_err());
    }
}
