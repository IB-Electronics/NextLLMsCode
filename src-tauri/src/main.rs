#![cfg_attr(
    not(any(debug_assertions, feature = "ui-check")),
    windows_subsystem = "windows"
)]

mod agent;
mod attachments;
mod auth;
mod chat_storage;
mod gateway;
mod local_chats;
mod skills;
mod subagents;
mod updater;

use crate::host::State;
use agent::{
    allowed_name, resolve, workspace_path, AgentCommandResult, AgentFileRead, ChangeHistory,
    EditorFile, FileChangeResult, GitFileDiff, GitStatusResult, ProjectSearchMatch, RunningCommand,
    TextReplacement,
};
use attachments::{AttachmentInfo, Attachments};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
};

#[derive(Default)]
struct AccountAccess {
    code: AtomicBool,
    local_gateway: AtomicBool,
    transition: tokio::sync::Mutex<()>,
}

const MAX_FILE_SIZE: u64 = 1_000_000;
const MAX_ENTRIES: usize = 500;

#[derive(Default)]
struct Workspace(Mutex<Vec<PathBuf>>);

#[derive(Default)]
struct ActiveProject(Mutex<Option<String>>);

#[derive(Default)]
struct PendingWorkspace(Mutex<Vec<PathBuf>>);

#[derive(Default)]
struct ProjectRegistry(Mutex<Vec<StoredProject>>);

#[derive(Default)]
struct QuickInputStatus(Mutex<bool>);

struct QuickInputShortcut(Mutex<String>);
impl Default for QuickInputShortcut {
    fn default() -> Self {
        Self(Mutex::new("Ctrl+Alt+Space".to_string()))
    }
}

#[derive(Default)]
struct KeepAwakeState(Mutex<bool>);

#[derive(Default)]
struct CloseToTrayState(Mutex<bool>);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StorageInfo {
    data_dir: String,
    temp_files: usize,
    temp_bytes: u64,
    projects_count: usize,
}

#[derive(Clone, Serialize, Deserialize)]
struct StoredProject {
    id: String,
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    root: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    roots: Vec<PathBuf>,
}

#[derive(Serialize)]
struct PendingFolder {
    id: usize,
    name: String,
    path: String,
}

#[derive(Serialize)]
struct Project {
    name: String,
    id: String,
}

#[derive(Serialize)]
struct Entry {
    name: String,
    path: String,
    directory: bool,
}

fn require_code_access(access: &AccountAccess) -> Result<(), String> {
    if access.code.load(Ordering::Acquire) {
        Ok(())
    } else {
        Err("Code ist in Premium und Pro enthalten.".into())
    }
}

fn active_roots(
    workspace: &State<'_, Workspace>,
    active: &State<'_, ActiveProject>,
    project_id: &str,
) -> Result<Vec<PathBuf>, String> {
    let current = active
        .0
        .lock()
        .map_err(|_| "Projektstatus nicht verfügbar")?;
    if current.as_deref() != Some(project_id) {
        return Err("Das aktive Projekt hat sich geändert".into());
    }
    let guard = workspace
        .0
        .lock()
        .map_err(|_| "Projektstatus nicht verfügbar")?;
    if guard.is_empty() {
        return Err("Kein Projekt geöffnet".into());
    }
    Ok(guard.clone())
}

fn choose_project_folder(
    pending: State<'_, PendingWorkspace>,
) -> Result<Option<PendingFolder>, String> {
    let Some(selected) = rfd::FileDialog::new().pick_folder() else {
        return Ok(None);
    };
    let root =
        fs::canonicalize(selected).map_err(|_| "Projektordner konnte nicht geöffnet werden")?;
    let name = root
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Projekt")
        .to_owned();
    let mut folders = pending
        .0
        .lock()
        .map_err(|_| "Projektstatus nicht verfügbar")?;
    if folders.contains(&root) {
        return Err("Dieser Ordner wurde bereits hinzugefügt".into());
    }
    if folders.len() >= 32 {
        return Err("Maximal 32 Quellordner pro Projekt".into());
    }
    let id = folders.len();
    let path = root.to_string_lossy().into_owned();
    folders.push(root);
    Ok(Some(PendingFolder { name, id, path }))
}

fn clear_project_folders(pending: State<'_, PendingWorkspace>) -> Result<(), String> {
    pending
        .0
        .lock()
        .map_err(|_| "Projektstatus nicht verfügbar")?
        .clear();
    Ok(())
}

fn remove_project_folder(pending: State<'_, PendingWorkspace>, id: usize) -> Result<(), String> {
    let mut folders = pending
        .0
        .lock()
        .map_err(|_| "Projektstatus nicht verfügbar")?;
    if id >= folders.len() {
        return Err("Ordner nicht gefunden".into());
    }
    folders.remove(id);
    Ok(())
}

fn project_file(app: &crate::host::AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|_| "Projektverzeichnis nicht verfügbar")?;
    fs::create_dir_all(&dir).map_err(|_| "Projektverzeichnis nicht verfügbar")?;
    Ok(dir.join("projects.json"))
}

fn load_projects(app: &crate::host::AppHandle) -> Vec<StoredProject> {
    let Ok(path) = project_file(app) else {
        return Vec::new();
    };
    let Ok(content) = fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str(&content).unwrap_or_default()
}

fn save_projects(app: &crate::host::AppHandle, projects: &[StoredProject]) -> Result<(), String> {
    use std::io::Write;
    let path = project_file(app)?;
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().ok_or("Projektverzeichnis nicht verfügbar")?)
            .map_err(|_| "Projekt konnte nicht gespeichert werden")?;
    serde_json::to_writer(&mut file, projects)
        .map_err(|_| "Projekt konnte nicht gespeichert werden")?;
    file.flush()
        .and_then(|_| file.as_file().sync_all())
        .map_err(|_| "Projekt konnte nicht gespeichert werden")?;
    file.persist(path)
        .map_err(|_| "Projekt konnte nicht gespeichert werden")?;
    Ok(())
}

fn create_project(
    app: crate::host::AppHandle,
    registry: State<'_, ProjectRegistry>,
    workspace: State<'_, Workspace>,
    active: State<'_, ActiveProject>,
    pending: State<'_, PendingWorkspace>,
    name: String,
) -> Result<Project, String> {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use rand::{rngs::OsRng, RngCore};
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 || name.chars().any(char::is_control) {
        return Err("Bitte einen gültigen Projektnamen eingeben".into());
    }
    let mut pending_folders = pending
        .0
        .lock()
        .map_err(|_| "Projektstatus nicht verfügbar")?;
    if pending_folders.is_empty() {
        return Err("Bitte einen Quellordner auswählen".into());
    }
    let roots: Vec<PathBuf> = pending_folders
        .iter()
        .map(|root| {
            fs::canonicalize(root).map_err(|_| "Quellordner ist nicht mehr verfügbar".to_string())
        })
        .collect::<Result<_, _>>()?;
    if roots.iter().any(|root| !root.is_dir()) {
        return Err("Quellordner ist nicht mehr verfügbar".into());
    }
    let mut random = [0u8; 16];
    OsRng.fill_bytes(&mut random);
    let id = URL_SAFE_NO_PAD.encode(random);
    let mut projects = registry
        .0
        .lock()
        .map_err(|_| "Projektliste nicht verfügbar")?;
    let mut updated = projects.clone();
    updated.push(StoredProject {
        id: id.clone(),
        name: name.to_string(),
        root: None,
        roots: roots.clone(),
    });
    save_projects(&app, &updated)?;
    *projects = updated;
    *workspace
        .0
        .lock()
        .map_err(|_| "Projektstatus nicht verfügbar")? = roots;
    *active
        .0
        .lock()
        .map_err(|_| "Projektstatus nicht verfügbar")? = Some(id.clone());
    pending_folders.clear();
    Ok(Project {
        name: name.to_string(),
        id,
    })
}

fn list_projects(registry: State<'_, ProjectRegistry>) -> Result<Vec<Project>, String> {
    Ok(registry
        .0
        .lock()
        .map_err(|_| "Projektliste nicht verfügbar")?
        .iter()
        .map(|p| Project {
            id: p.id.clone(),
            name: p.name.clone(),
        })
        .collect())
}

#[derive(Serialize)]
struct EditProjectPayload {
    id: String,
    name: String,
    folders: Vec<PendingFolder>,
}

fn delete_project(
    app: crate::host::AppHandle,
    registry: State<'_, ProjectRegistry>,
    workspace: State<'_, Workspace>,
    active: State<'_, ActiveProject>,
    id: String,
) -> Result<(), String> {
    let mut projects = registry
        .0
        .lock()
        .map_err(|_| "Projektliste nicht verfügbar")?;
    let before = projects.len();
    let updated: Vec<StoredProject> = projects.iter().filter(|p| p.id != id).cloned().collect();
    if updated.len() == before {
        return Err("Projekt nicht gefunden".into());
    }
    save_projects(&app, &updated)?;
    *projects = updated;
    if let Ok(mut active_guard) = active.0.lock() {
        if active_guard.as_deref() == Some(id.as_str()) {
            *active_guard = None;
            if let Ok(mut ws) = workspace.0.lock() {
                ws.clear();
            }
        }
    }
    Ok(())
}

fn load_project_for_edit(
    registry: State<'_, ProjectRegistry>,
    pending: State<'_, PendingWorkspace>,
    id: String,
) -> Result<EditProjectPayload, String> {
    let projects = registry
        .0
        .lock()
        .map_err(|_| "Projektliste nicht verfügbar")?;
    let project = projects
        .iter()
        .find(|p| p.id == id)
        .ok_or("Projekt nicht gefunden")?;
    let source_roots: Vec<PathBuf> = if project.roots.is_empty() {
        project.root.iter().cloned().collect()
    } else {
        project.roots.clone()
    };
    let mut pending_folders = pending
        .0
        .lock()
        .map_err(|_| "Projektstatus nicht verfügbar")?;
    *pending_folders = source_roots.clone();
    let folders = source_roots
        .iter()
        .enumerate()
        .map(|(index, root)| PendingFolder {
            id: index,
            name: root
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| root.display().to_string()),
            path: root.display().to_string(),
        })
        .collect();
    Ok(EditProjectPayload {
        id: project.id.clone(),
        name: project.name.clone(),
        folders,
    })
}

fn update_project(
    app: crate::host::AppHandle,
    registry: State<'_, ProjectRegistry>,
    workspace: State<'_, Workspace>,
    active: State<'_, ActiveProject>,
    pending: State<'_, PendingWorkspace>,
    id: String,
    name: String,
) -> Result<Project, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 || name.chars().any(char::is_control) {
        return Err("Bitte einen gültigen Projektnamen eingeben".into());
    }
    let mut pending_folders = pending
        .0
        .lock()
        .map_err(|_| "Projektstatus nicht verfügbar")?;
    if pending_folders.is_empty() {
        return Err("Bitte mindestens einen Quellordner auswählen".into());
    }
    let roots: Vec<PathBuf> = pending_folders
        .iter()
        .map(|root| {
            fs::canonicalize(root).map_err(|_| {
                "Mindestens ein ausgewählter Quellordner ist nicht mehr verfügbar".to_string()
            })
        })
        .collect::<Result<_, _>>()?;
    if roots.iter().any(|root| !root.is_dir()) {
        return Err("Mindestens ein ausgewählter Quellordner ist nicht mehr verfügbar".into());
    }
    let mut projects = registry
        .0
        .lock()
        .map_err(|_| "Projektliste nicht verfügbar")?;
    let mut updated = projects.clone();
    let Some(entry) = updated.iter_mut().find(|p| p.id == id) else {
        return Err("Projekt nicht gefunden".into());
    };
    entry.name = name.to_string();
    entry.root = None;
    entry.roots = roots.clone();
    save_projects(&app, &updated)?;
    *projects = updated;
    if let Ok(active_guard) = active.0.lock() {
        if active_guard.as_deref() == Some(id.as_str()) {
            if let Ok(mut ws) = workspace.0.lock() {
                *ws = roots;
            }
        }
    }
    pending_folders.clear();
    Ok(Project {
        id,
        name: name.to_string(),
    })
}

fn select_project(
    registry: State<'_, ProjectRegistry>,
    workspace: State<'_, Workspace>,
    active: State<'_, ActiveProject>,
    id: String,
) -> Result<Project, String> {
    let projects = registry
        .0
        .lock()
        .map_err(|_| "Projektliste nicht verfügbar")?;
    let project = projects
        .iter()
        .find(|p| p.id == id)
        .ok_or("Projekt nicht gefunden")?;
    let source_roots: Vec<&PathBuf> = if project.roots.is_empty() {
        project.root.iter().collect()
    } else {
        project.roots.iter().collect()
    };
    if source_roots.is_empty() {
        return Err("Projekt enthält keinen Quellordner".into());
    }
    let roots: Vec<PathBuf> = source_roots
        .iter()
        .map(|root| {
            fs::canonicalize(root).map_err(|_| "Quellordner ist nicht mehr verfügbar".to_string())
        })
        .collect::<Result<_, _>>()?;
    if roots.iter().any(|root| !root.is_dir()) {
        return Err("Quellordner ist nicht mehr verfügbar".into());
    }
    *workspace
        .0
        .lock()
        .map_err(|_| "Projektstatus nicht verfügbar")? = roots;
    *active
        .0
        .lock()
        .map_err(|_| "Projektstatus nicht verfügbar")? = Some(project.id.clone());
    Ok(Project {
        id: project.id.clone(),
        name: project.name.clone(),
    })
}

fn list_entries(workspace: State<'_, Workspace>, path: String) -> Result<Vec<Entry>, String> {
    let guard = workspace
        .0
        .lock()
        .map_err(|_| "Projektstatus nicht verfügbar")?;
    if guard.is_empty() {
        return Err("Kein Projekt geöffnet".into());
    }
    if guard.len() > 1 && path.is_empty() {
        return Ok(guard
            .iter()
            .enumerate()
            .map(|(index, root)| Entry {
                name: root
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| root.display().to_string()),
                path: format!("@{index}"),
                directory: true,
            })
            .collect());
    }
    let (root, relative_path) = workspace_path(&guard, &path)?;
    let directory = resolve(root, relative_path)?;
    let mut entries = Vec::new();
    for item in fs::read_dir(directory).map_err(|_| "Ordner konnte nicht gelesen werden")? {
        let item = item.map_err(|_| "Ordner konnte nicht gelesen werden")?;
        let name = item.file_name().to_string_lossy().into_owned();
        if !allowed_name(&name) {
            continue;
        }
        let relative = if path.is_empty() {
            name.clone()
        } else {
            format!("{path}/{name}")
        };
        let (_, safe_relative) = workspace_path(&guard, &relative)?;
        let Ok(safe_path) = resolve(root, safe_relative) else {
            continue;
        };
        let Ok(meta) = fs::metadata(safe_path) else {
            continue;
        };
        if !meta.is_file() && !meta.is_dir() {
            continue;
        }
        if entries.len() >= MAX_ENTRIES {
            break;
        }
        entries.push(Entry {
            name,
            path: relative,
            directory: meta.is_dir(),
        });
    }
    entries.sort_by(|a, b| {
        b.directory
            .cmp(&a.directory)
            .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(entries)
}

fn read_project_file(workspace: State<'_, Workspace>, path: String) -> Result<String, String> {
    let guard = workspace
        .0
        .lock()
        .map_err(|_| "Projektstatus nicht verfügbar")?;
    if guard.is_empty() {
        return Err("Kein Projekt geöffnet".into());
    }
    let (root, rel) = workspace_path(&guard, &path)?;
    let full = resolve(root, rel)?;
    let meta = fs::metadata(&full).map_err(|_| "Datei konnte nicht gelesen werden")?;
    if !meta.is_file() || meta.len() > MAX_FILE_SIZE {
        return Err("Datei zu groß oder keine reguläre Datei".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(&full)
        .map_err(|_| "Datei konnte nicht gelesen werden")?
        .take(MAX_FILE_SIZE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Datei konnte nicht gelesen werden")?;
    if bytes.len() as u64 > MAX_FILE_SIZE {
        return Err("Datei ist zu groß".into());
    }
    String::from_utf8(bytes).map_err(|_| "Datei ist kein UTF-8-Text".into())
}

fn read_editor_file(
    workspace: State<'_, Workspace>,
    active: State<'_, ActiveProject>,
    access: State<'_, AccountAccess>,
    project_id: String,
    path: String,
) -> Result<EditorFile, String> {
    require_code_access(&access)?;
    let roots = active_roots(&workspace, &active, &project_id)?;
    agent::read_editor_file(&roots, &path)
}

fn save_editor_file(
    workspace: State<'_, Workspace>,
    active: State<'_, ActiveProject>,
    access: State<'_, AccountAccess>,
    project_id: String,
    path: String,
    expected_sha256: String,
    content: String,
) -> Result<String, String> {
    require_code_access(&access)?;
    let roots = active_roots(&workspace, &active, &project_id)?;
    agent::save_editor_file(&roots, &path, &expected_sha256, &content)
}

fn list_agent_files(
    workspace: State<'_, Workspace>,
    active: State<'_, ActiveProject>,
    access: State<'_, AccountAccess>,
    project_id: String,
) -> Result<Vec<String>, String> {
    require_code_access(&access)?;
    let roots = active_roots(&workspace, &active, &project_id)?;
    agent::list_files(&roots)
}

fn search_project_files(
    workspace: State<'_, Workspace>,
    active: State<'_, ActiveProject>,
    access: State<'_, AccountAccess>,
    project_id: String,
    query: String,
) -> Result<Vec<ProjectSearchMatch>, String> {
    require_code_access(&access)?;
    let roots = active_roots(&workspace, &active, &project_id)?;
    agent::search_files(&roots, &query)
}

fn search_agent_files(
    workspace: State<'_, Workspace>,
    active: State<'_, ActiveProject>,
    access: State<'_, AccountAccess>,
    project_id: String,
    query: String,
    path: Option<String>,
) -> Result<Vec<ProjectSearchMatch>, String> {
    require_code_access(&access)?;
    let roots = active_roots(&workspace, &active, &project_id)?;
    agent::search_agent_files(&roots, &query, path.as_deref())
}

fn replace_project_text(
    workspace: State<'_, Workspace>,
    active: State<'_, ActiveProject>,
    access: State<'_, AccountAccess>,
    history: State<'_, ChangeHistory>,
    project_id: String,
    replacements: Vec<TextReplacement>,
) -> Result<agent::ReplacementBatch, String> {
    require_code_access(&access)?;
    let roots = active_roots(&workspace, &active, &project_id)?;
    agent::replace_text_in_files(&roots, &history, replacements)
}

fn read_agent_file(
    workspace: State<'_, Workspace>,
    active: State<'_, ActiveProject>,
    access: State<'_, AccountAccess>,
    project_id: String,
    path: String,
) -> Result<AgentFileRead, String> {
    require_code_access(&access)?;
    let roots = active_roots(&workspace, &active, &project_id)?;
    agent::read_file(&roots, &path)
}

fn read_agent_excerpt(
    workspace: State<'_, Workspace>,
    active: State<'_, ActiveProject>,
    access: State<'_, AccountAccess>,
    project_id: String,
    path: String,
    start: usize,
    end: usize,
) -> Result<EditorFile, String> {
    require_code_access(&access)?;
    let roots = active_roots(&workspace, &active, &project_id)?;
    let full = agent::read_editor_file(&roots, &path)?;
    let range = agent::agent_excerpt(&full.content, start, end)?;
    Ok(EditorFile {
        path: full.path,
        content: full.content[range].to_string(),
        sha256: full.sha256,
    })
}

#[derive(serde::Serialize)]
struct AgentSearchContext {
    file: EditorFile,
    start: usize,
    end: usize,
}

fn read_agent_search_context(
    workspace: State<'_, Workspace>,
    active: State<'_, ActiveProject>,
    access: State<'_, AccountAccess>,
    project_id: String,
    path: String,
    line: usize,
) -> Result<AgentSearchContext, String> {
    require_code_access(&access)?;
    let roots = active_roots(&workspace, &active, &project_id)?;
    let mut file = agent::read_editor_file(&roots, &path)?;
    let line_count = file.content.lines().count();
    if line == 0 || line > line_count {
        return Err("Suchtreffer liegt außerhalb der Datei".into());
    }
    let start = line.saturating_sub(10).max(1);
    let end = line.saturating_add(12).min(line_count);
    let range = agent::agent_excerpt(&file.content, start, end)?;
    file.content = file.content[range].to_owned();
    Ok(AgentSearchContext { file, start, end })
}

#[allow(clippy::too_many_arguments)]
fn edit_agent_excerpt(
    workspace: State<'_, Workspace>,
    active: State<'_, ActiveProject>,
    access: State<'_, AccountAccess>,
    history: State<'_, ChangeHistory>,
    project_id: String,
    path: String,
    start: usize,
    end: usize,
    find: String,
    replacement: String,
    expected_sha256: String,
) -> Result<FileChangeResult, String> {
    require_code_access(&access)?;
    let roots = active_roots(&workspace, &active, &project_id)?;
    agent::edit_agent_excerpt(
        &roots,
        &history,
        &path,
        &expected_sha256,
        start,
        end,
        &find,
        &replacement,
    )
}

fn create_agent_file(
    workspace: State<'_, Workspace>,
    active: State<'_, ActiveProject>,
    access: State<'_, AccountAccess>,
    history: State<'_, ChangeHistory>,
    project_id: String,
    path: String,
    content: String,
) -> Result<FileChangeResult, String> {
    require_code_access(&access)?;
    let roots = active_roots(&workspace, &active, &project_id)?;
    agent::create_file(&roots, &history, &path, &content)
}

fn undo_agent_change(
    workspace: State<'_, Workspace>,
    active: State<'_, ActiveProject>,
    access: State<'_, AccountAccess>,
    history: State<'_, ChangeHistory>,
    project_id: String,
    id: String,
) -> Result<String, String> {
    require_code_access(&access)?;
    let roots = active_roots(&workspace, &active, &project_id)?;
    agent::undo_change(&roots, &history, &id)
}

async fn run_agent_command(
    app: crate::host::AppHandle,
    workspace: State<'_, Workspace>,
    active: State<'_, ActiveProject>,
    access: State<'_, AccountAccess>,
    running: State<'_, RunningCommand>,
    project_id: String,
    action_id: String,
    program: String,
    args: Vec<String>,
    reason: String,
    approvals: std::sync::mpsc::Sender<ui::Approval>,
) -> Result<AgentCommandResult, String> {
    require_code_access(&access)?;
    let roots = if project_id.trim().is_empty() {
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(std::path::PathBuf::from)
            .ok_or_else(|| "Benutzerordner nicht verfügbar".to_string())?;
        vec![home]
    } else {
        active_roots(&workspace, &active, &project_id)?
    };
    let args = skills::resolve_args(&app, args)?;
    let running = running.clone();
    tokio::task::spawn_blocking(move || {
        agent::run_command(&roots, &running, action_id, program, args, reason, |root, executable, args| {
            let display = |value: &str| value.chars().flat_map(|ch| {
                if ch.is_control() || matches!(ch, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200e}' | '\u{200f}' | '\u{061c}' | '\u{2028}' | '\u{2029}') {
                    ch.escape_unicode().to_string().chars().collect::<Vec<_>>()
                } else {
                    vec![ch]
                }
            }).collect::<String>();
            let executable_path = executable.to_string_lossy();
            let root_path = root.to_string_lossy();
            let (answer,rx)=tokio::sync::oneshot::channel();
            let request=ui::Approval{
                command:true,
                path:display(executable_path.strip_prefix(r"\\?\").unwrap_or(&executable_path)),
                before:display(root_path.strip_prefix(r"\\?\").unwrap_or(&root_path)),
                after:display(&serde_json::to_string(args).map_err(|_|"Ungültige Befehlsargumente")?),
                answer
            };
            approvals.send(request).map_err(|_|"Befehl wurde abgelehnt.")?;
            app.emit("approval",()).map_err(|_|"Befehl wurde abgelehnt.")?;
            if !rx.blocking_recv().unwrap_or(false){return Err("Befehl wurde abgelehnt.".into());}
            require_code_access(&app.state::<AccountAccess>())?;
            if !project_id.trim().is_empty() && active_roots(&app.state::<Workspace>(), &app.state::<ActiveProject>(), &project_id)? != roots {
                return Err("Das Projekt wurde gewechselt.".into());
            }
            Ok(())
        })
    })
        .await
        .map_err(|_| "Befehlsausführung wurde unerwartet abgebrochen".to_string())?
}

fn cancel_agent_command(
    running: State<'_, RunningCommand>,
    action_id: String,
) -> Result<bool, String> {
    agent::cancel_command(&running, &action_id)
}

async fn get_git_status(
    workspace: State<'_, Workspace>,
    active: State<'_, ActiveProject>,
    access: State<'_, AccountAccess>,
    project_id: String,
) -> Result<GitStatusResult, String> {
    require_code_access(&access)?;
    let roots = active_roots(&workspace, &active, &project_id)?;
    tokio::task::spawn_blocking(move || agent::git_status(&roots))
        .await
        .map_err(|_| "Git-Status konnte nicht ermittelt werden".to_string())?
}

fn get_git_file_diff(
    workspace: State<'_, Workspace>,
    active: State<'_, ActiveProject>,
    access: State<'_, AccountAccess>,
    project_id: String,
    path: String,
) -> Result<GitFileDiff, String> {
    require_code_access(&access)?;
    let roots = active_roots(&workspace, &active, &project_id)?;
    agent::git_file_diff(&roots, &path)
}

fn git_branches(
    workspace: State<'_, Workspace>,
    active: State<'_, ActiveProject>,
    access: State<'_, AccountAccess>,
    project_id: String,
) -> Result<Vec<String>, String> {
    require_code_access(&access)?;
    let roots = active_roots(&workspace, &active, &project_id)?;
    agent::git_branches(&roots)
}

fn git_stage_files(
    workspace: State<'_, Workspace>,
    active: State<'_, ActiveProject>,
    access: State<'_, AccountAccess>,
    project_id: String,
    paths: Vec<String>,
    stage: bool,
) -> Result<(), String> {
    require_code_access(&access)?;
    let roots = active_roots(&workspace, &active, &project_id)?;
    agent::git_stage_paths(&roots, paths, stage)
}

fn git_create_branch(
    workspace: State<'_, Workspace>,
    active: State<'_, ActiveProject>,
    access: State<'_, AccountAccess>,
    project_id: String,
    name: String,
) -> Result<(), String> {
    require_code_access(&access)?;
    let roots = active_roots(&workspace, &active, &project_id)?;
    agent::git_create_branch(&roots, &name)
}

fn git_switch_branch(
    workspace: State<'_, Workspace>,
    active: State<'_, ActiveProject>,
    access: State<'_, AccountAccess>,
    project_id: String,
    name: String,
) -> Result<(), String> {
    require_code_access(&access)?;
    let roots = active_roots(&workspace, &active, &project_id)?;
    agent::git_switch_branch(&roots, &name)
}

fn git_commit_staged(
    workspace: State<'_, Workspace>,
    active: State<'_, ActiveProject>,
    access: State<'_, AccountAccess>,
    project_id: String,
    message: String,
) -> Result<String, String> {
    require_code_access(&access)?;
    let roots = active_roots(&workspace, &active, &project_id)?;
    agent::git_commit_staged(&roots, &message)
}

fn stage_pasted_image(
    attachments: State<'_, Attachments>,
    name: String,
    data: String,
) -> Result<AttachmentInfo, String> {
    attachments::stage_image(&attachments, name, data)
}

fn choose_attachments(attachments: State<'_, Attachments>) -> Result<Vec<AttachmentInfo>, String> {
    attachments::choose(&attachments)
}

fn remove_attachment(attachments: State<'_, Attachments>, id: String) -> Result<(), String> {
    attachments::remove(&attachments, &id)
}

fn upload_attachments(
    attachments: State<'_, Attachments>,
    access: State<'_, AccountAccess>,
    chat_id: String,
    ids: Vec<String>,
) -> Result<Vec<String>, String> {
    require_code_access(&access)?;
    let _ = chat_id;
    attachments::gateway_files(&attachments, &ids)?;
    Ok(ids)
}

fn set_chat_owner(app: &crate::host::AppHandle, session: &auth::Session) -> Result<(), String> {
    let owner = if session.code_access && !session.local_gateway {
        Some(
            session
                .user
                .get("id")
                .and_then(serde_json::Value::as_str)
                .ok_or("Konto-ID fehlt")?,
        )
    } else {
        None
    };
    app.state::<local_chats::LocalChats>().set_owner(owner)
}

fn legacy_chat_count(
    app: crate::host::AppHandle,
    access: State<'_, AccountAccess>,
) -> Result<usize, String> {
    require_code_access(&access)?;
    if access.local_gateway.load(Ordering::Acquire) {
        return Ok(0);
    }
    app.state::<local_chats::LocalChats>().legacy_count(&app)
}

async fn import_legacy_chats(
    app: crate::host::AppHandle,
    access: State<'_, AccountAccess>,
) -> Result<serde_json::Value, String> {
    let _guard = access.transition.lock().await;
    require_code_access(&access)?;
    if access.local_gateway.load(Ordering::Acquire) {
        return Err(
            "Alte Konto-Chats können nur in einem NextLLMs-Konto importiert werden.".into(),
        );
    }
    let approved = tokio::task::spawn_blocking(|| {
        rfd::MessageDialog::new()
            .set_title("Alte Chats importieren?")
            .set_description("Alte Chats auf diesem Computer waren keinem Konto zugeordnet und können auch von einem anderen Konto stammen. Importiere sie nur, wenn sie zu deinem aktuell angemeldeten Konto gehören. Die Originale bleiben erhalten.")
            .set_buttons(rfd::MessageButtons::OkCancel)
            .show() == rfd::MessageDialogResult::Ok
    }).await.map_err(|_| "Bestätigung konnte nicht angezeigt werden")?;
    if !approved {
        return Ok(serde_json::json!({"cancelled": true}));
    }
    let (imported, skipped) = tokio::task::spawn_blocking(move || {
        app.state::<local_chats::LocalChats>().import_legacy(&app)
    })
    .await
    .map_err(|_| "Import fehlgeschlagen")??;
    Ok(serde_json::json!({"imported": imported, "skipped": skipped}))
}

fn attach_account_user(session: &mut auth::Session) {
    if session.local_gateway {
        if let Ok(account) = auth::load_session(false) {
            if account.code_access || account.user.is_object() {
                session.account_user = Some(account.user);
            }
        }
    }
}

async fn sign_in(
    app: crate::host::AppHandle,
    access: State<'_, AccountAccess>,
) -> Result<auth::Session, String> {
    let _guard = access.transition.lock().await;
    if access.local_gateway.load(Ordering::Acquire) {
        let account = tokio::task::spawn_blocking(auth::sign_in)
            .await
            .map_err(|_| "Anmeldung fehlgeschlagen".to_string())??;
        let mut session = tokio::task::spawn_blocking(gateway::load_session)
            .await
            .map_err(|_| "Gateway-Sitzung konnte nicht geladen werden".to_string())??
            .ok_or_else(|| "Kein Gateway verbunden".to_string())?;
        session.account_user = Some(account.user);
        return Ok(session);
    }
    let session = tokio::task::spawn_blocking(auth::sign_in)
        .await
        .map_err(|_| "Anmeldung fehlgeschlagen".to_string())??;
    set_chat_owner(&app, &session)?;
    access.code.store(session.code_access, Ordering::Release);
    access.local_gateway.store(false, Ordering::Release);
    Ok(session)
}

async fn load_session(
    app: crate::host::AppHandle,
    access: State<'_, AccountAccess>,
    code: Option<bool>,
) -> Result<auth::Session, String> {
    let _guard = access.transition.lock().await;
    let session = tokio::task::spawn_blocking(move || {
        if let Some(mut session) = gateway::load_session()? {
            attach_account_user(&mut session);
            Ok(session)
        } else {
            auth::load_session(code.unwrap_or(true))
        }
    })
    .await
    .map_err(|_| "Sitzung konnte nicht geladen werden".to_string())??;
    set_chat_owner(&app, &session)?;
    access.code.store(session.code_access, Ordering::Release);
    access
        .local_gateway
        .store(session.local_gateway, Ordering::Release);
    Ok(session)
}

async fn disconnect_local_gateway(
    app: crate::host::AppHandle,
    access: State<'_, AccountAccess>,
) -> Result<Option<auth::Session>, String> {
    let _guard = access.transition.lock().await;
    tokio::task::spawn_blocking(gateway::sign_out)
        .await
        .map_err(|_| "Gateway-Abmeldung fehlgeschlagen".to_owned())??;
    access.local_gateway.store(false, Ordering::Release);
    if let Ok(session) = tokio::task::spawn_blocking(|| auth::load_session(true))
        .await
        .map_err(|_| "Sitzung konnte nicht geladen werden".to_string())?
    {
        set_chat_owner(&app, &session)?;
        access.code.store(session.code_access, Ordering::Release);
        Ok(Some(session))
    } else {
        access.code.store(false, Ordering::Release);
        app.state::<local_chats::LocalChats>().set_owner(None)?;
        Ok(None)
    }
}

async fn sign_out_account(
    app: crate::host::AppHandle,
    access: State<'_, AccountAccess>,
) -> Result<(), String> {
    let _guard = access.transition.lock().await;
    tokio::task::spawn_blocking(auth::sign_out)
        .await
        .map_err(|_| "Abmeldung fehlgeschlagen".to_string())??;
    if !access.local_gateway.load(Ordering::Acquire) {
        app.state::<subagents::SubagentRuns>().stop_all();
        access.code.store(false, Ordering::Release);
        app.state::<local_chats::LocalChats>().set_owner(None)?;
    }
    Ok(())
}

async fn switch_to_account(app: crate::host::AppHandle) -> Result<auth::Session, String> {
    let access = app.state::<AccountAccess>();
    let _guard = access.transition.lock().await;
    let session = tokio::task::spawn_blocking(|| {
        let mut session = match auth::load_session(true) {
            Ok(session) => session,
            Err(error) if error == "Nicht angemeldet" => auth::sign_in()?,
            Err(error) => return Err(error),
        };
        if session.code_access && auth::get_provider_settings()?.provider_preference == "gateway" {
            auth::use_automatic_provider()?;
            session = auth::load_session(true)?;
        }
        gateway::use_account()?;
        Ok::<_, String>(session)
    })
    .await
    .map_err(|_| "Anmeldung fehlgeschlagen")??;
    set_chat_owner(&app, &session)?;
    access.local_gateway.store(false, Ordering::Release);
    access.code.store(session.code_access, Ordering::Release);
    Ok(session)
}

async fn load_quota(verify: Option<bool>) -> Result<serde_json::Value, String> {
    tokio::task::spawn_blocking(move || auth::load_quota(verify.unwrap_or(false)))
        .await
        .map_err(|_| "Kontingent konnte nicht geladen werden".to_string())?
}

async fn connect_local_gateway(
    app: crate::host::AppHandle,
    access: State<'_, AccountAccess>,
    config: auth::GatewayConfig,
    key: String,
) -> Result<auth::Session, String> {
    let _guard = access.transition.lock().await;
    let mut session = gateway::connect(config, key).await?;
    if let Ok(account) = tokio::task::spawn_blocking(|| auth::load_session(false))
        .await
        .map_err(|_| "Sitzung konnte nicht geladen werden".to_string())?
    {
        if account.code_access || account.user.is_object() {
            session.account_user = Some(account.user);
        }
    }
    set_chat_owner(&app, &session)?;
    access.local_gateway.store(true, Ordering::Release);
    access.code.store(true, Ordering::Release);
    Ok(session)
}

async fn sign_out(
    app: crate::host::AppHandle,
    access: State<'_, AccountAccess>,
) -> Result<(), String> {
    app.state::<subagents::SubagentRuns>().stop_all();
    let _guard = access.transition.lock().await;
    access.code.store(false, Ordering::Release);
    app.state::<local_chats::LocalChats>().set_owner(None)?;
    if access.local_gateway.load(Ordering::Acquire) {
        let result = tokio::task::spawn_blocking(gateway::sign_out)
            .await
            .map_err(|_| "Gateway-Abmeldung fehlgeschlagen".to_owned())?;
        if result.is_ok() {
            access.local_gateway.store(false, Ordering::Release);
        }
        return result;
    }
    tokio::task::spawn_blocking(auth::sign_out)
        .await
        .map_err(|_| "Abmeldung fehlgeschlagen".to_string())?
}

async fn get_provider_settings(
    access: State<'_, AccountAccess>,
) -> Result<auth::ProviderSettings, String> {
    require_code_access(&access)?;
    let local = access.local_gateway.load(Ordering::Acquire);
    tokio::task::spawn_blocking(move || {
        if local {
            gateway::settings()
        } else {
            auth::get_provider_settings()
        }
    })
    .await
    .map_err(|_| "Anbietereinstellungen nicht verfügbar".to_string())?
}

async fn save_provider_settings(
    access: State<'_, AccountAccess>,
    config: auth::GatewayConfig,
    provider_preference: String,
) -> Result<auth::ProviderSettings, String> {
    require_code_access(&access)?;
    if access.local_gateway.load(Ordering::Acquire) {
        return Err("Melde dich ab, um einen anderen Gateway zu verbinden.".into());
    }
    tokio::task::spawn_blocking(move || auth::save_provider_settings(config, provider_preference))
        .await
        .map_err(|_| "Anbietereinstellungen konnten nicht gespeichert werden".to_string())?
}

async fn save_provider_key(
    access: State<'_, AccountAccess>,
    key: String,
) -> Result<auth::ProviderSettings, String> {
    require_code_access(&access)?;
    if access.local_gateway.load(Ordering::Acquire) {
        return Err("Melde dich ab, um einen neuen Gateway-Schlüssel zu hinterlegen.".into());
    }
    tokio::task::spawn_blocking(move || auth::save_provider_key(key))
        .await
        .map_err(|_| "Schlüssel konnte nicht gespeichert werden".to_string())?
}

async fn clear_provider_key(
    access: State<'_, AccountAccess>,
) -> Result<auth::ProviderSettings, String> {
    require_code_access(&access)?;
    if access.local_gateway.load(Ordering::Acquire) {
        return Err("Die Abmeldung entfernt den lokalen Gateway-Schlüssel.".into());
    }
    tokio::task::spawn_blocking(auth::clear_provider_key)
        .await
        .map_err(|_| "Schlüssel konnte nicht gelöscht werden".to_string())?
}

async fn manage_skills(
    app: crate::host::AppHandle,
    access: State<'_, AccountAccess>,
    operation: String,
    id: Option<String>,
) -> Result<serde_json::Value, String> {
    require_code_access(&access)?;
    tokio::task::spawn_blocking(move || {
        skills::manage(&app, &operation, id.as_deref().unwrap_or_default()).map_err(String::from)
    })
    .await
    .map_err(|_| "read".to_owned())?
}

async fn check_skill_updates(
    app: crate::host::AppHandle,
    access: State<'_, AccountAccess>,
) -> Result<serde_json::Value, String> {
    require_code_access(&access)?;
    skills::check_updates(app).await
}

async fn update_installed_skill(
    app: crate::host::AppHandle,
    access: State<'_, AccountAccess>,
    name: String,
) -> Result<serde_json::Value, String> {
    require_code_access(&access)?;
    skills::update_skill(app, name).await
}

async fn gateway_usage_stats(
    app: crate::host::AppHandle,
    access: State<'_, AccountAccess>,
) -> Result<serde_json::Value, String> {
    require_code_access(&access)?;
    tokio::task::spawn_blocking(move || app.state::<gateway::Gateway>().usage_stats(&app))
        .await
        .map_err(|_| "Nutzungsdaten nicht verfügbar".to_string())?
}

async fn context_window(
    app: crate::host::AppHandle,
    access: State<'_, AccountAccess>,
    model: String,
    chat_id: Option<String>,
) -> Result<serde_json::Value, String> {
    require_code_access(&access)?;
    let local = access.local_gateway.load(Ordering::Acquire);
    if local {
        let cfg = gateway::configuration().ok();
        let limit = match cfg {
            Some(c) => gateway::context_limit(&c, &model).await,
            None => None,
        };
        let model_for_usage = model.clone();
        let usage = tokio::task::spawn_blocking(move || {
            chat_id
                .as_deref()
                .and_then(|id| app.state::<gateway::Gateway>().last_usage(&app, id, &model_for_usage))
        })
        .await
        .map_err(|_| "Kontextdaten nicht verfügbar".to_string())?;
        return Ok(serde_json::json!({ "model": model, "limit": limit, "lastUsage": usage }));
    }
    tokio::task::spawn_blocking(move || {
        let chats = app.state::<local_chats::LocalChats>();
        let limit = auth::context_window(model.clone(), None)
            .ok()
            .and_then(|data| data["limit"].as_u64())
            .filter(|limit| *limit > 0);
        chats.context_window(&app, &model, chat_id.as_deref(), limit)
    })
    .await
    .map_err(|_| "Kontextdaten nicht verfügbar".to_string())?
}

async fn list_chats(
    app: crate::host::AppHandle,
    access: State<'_, AccountAccess>,
) -> Result<serde_json::Value, String> {
    require_code_access(&access)?;
    let local = access.local_gateway.load(Ordering::Acquire);
    tokio::task::spawn_blocking(move || {
        if local {
            app.state::<gateway::Gateway>().list(&app)
        } else {
            app.state::<local_chats::LocalChats>().list(&app)
        }
    })
    .await
    .map_err(|_| "Chats konnten nicht geladen werden".to_string())?
}

async fn create_chat(
    app: crate::host::AppHandle,
    access: State<'_, AccountAccess>,
) -> Result<serde_json::Value, String> {
    require_code_access(&access)?;
    let local = access.local_gateway.load(Ordering::Acquire);
    tokio::task::spawn_blocking(move || {
        if local {
            app.state::<gateway::Gateway>().create(&app)
        } else {
            app.state::<local_chats::LocalChats>().create(&app)
        }
    })
    .await
    .map_err(|_| "Chat konnte nicht erstellt werden".to_string())?
}

async fn duplicate_chat(
    app: crate::host::AppHandle,
    access: State<'_, AccountAccess>,
    id: String,
) -> Result<serde_json::Value, String> {
    require_code_access(&access)?;
    let local = access.local_gateway.load(Ordering::Acquire);
    tokio::task::spawn_blocking(move || {
        if local {
            app.state::<gateway::Gateway>().duplicate(&app, &id)
        } else {
            app.state::<local_chats::LocalChats>().duplicate(&app, &id)
        }
    })
    .await
    .map_err(|_| "Chat konnte nicht dupliziert werden".to_string())?
}

async fn get_chat(
    app: crate::host::AppHandle,
    access: State<'_, AccountAccess>,
    id: String,
) -> Result<serde_json::Value, String> {
    require_code_access(&access)?;
    let local = access.local_gateway.load(Ordering::Acquire);
    tokio::task::spawn_blocking(move || {
        if local {
            app.state::<gateway::Gateway>().get(&app, &id)
        } else {
            app.state::<local_chats::LocalChats>().get(&app, &id)
        }
    })
    .await
    .map_err(|_| "Chat konnte nicht geladen werden".to_string())?
}

async fn read_chat_workspace_file(
    access: State<'_, AccountAccess>,
    id: String,
    path: String,
) -> Result<serde_json::Value, String> {
    require_code_access(&access)?;
    if access.local_gateway.load(Ordering::Acquire) {
        return Err("Diese Datei ist nur in einem NextLLMs-Konto-Chat verfügbar.".into());
    }
    tokio::task::spawn_blocking(move || auth::read_chat_workspace_file(id, path))
        .await
        .map_err(|_| "Datei konnte nicht geladen werden".to_string())?
}

async fn delete_chat(
    app: crate::host::AppHandle,
    access: State<'_, AccountAccess>,
    id: String,
) -> Result<serde_json::Value, String> {
    require_code_access(&access)?;
    let local = access.local_gateway.load(Ordering::Acquire);
    tokio::task::spawn_blocking(move || {
        if local {
            app.state::<gateway::Gateway>().delete(&app, &id)
        } else {
            app.state::<local_chats::LocalChats>().delete(&app, &id)
        }
    })
    .await
    .map_err(|_| "Chat konnte nicht gelöscht werden".to_string())?
}

#[allow(clippy::too_many_arguments)]
async fn send_message(
    app: crate::host::AppHandle,
    access: State<'_, AccountAccess>,
    id: String,
    stream_id: String,
    content: String,
    display_content: String,
    model: String,
    effort: String,
    attachments: Vec<String>,
    internal_continuation: bool,
    retry_empty: bool,
    edit_message_id: Option<String>,
    provider_preference: String,
    timeout_ms: u64,
    desktop_web_search: bool,
) -> Result<serde_json::Value, String> {
    let _ = (provider_preference, desktop_web_search);
    require_code_access(&access)?;
    let mut content = content;
    if !internal_continuation {
        skills::apply(&app, &display_content, &mut content)?;
    }
    if access.local_gateway.load(Ordering::Acquire) {
        return gateway::send(
            &app,
            &app.state::<gateway::Gateway>(),
            &app.state::<Attachments>(),
            gateway::Turn {
                id,
                stream_id,
                content,
                display: display_content,
                effort,
                model,
                attachments,
                continuation: internal_continuation,
                retry_empty,
                edit_id: edit_message_id,
                timeout_ms,
            },
        )
        .await;
    }
    let selected_files = attachments::model_attachments(&app.state::<Attachments>(), &attachments)?;
    app.state::<local_chats::LocalChats>()
        .send_message(
            app.clone(),
            id,
            stream_id,
            content,
            display_content,
            model,
            effort,
            attachments,
            selected_files,
            internal_continuation,
            retry_empty,
            timeout_ms,
        )
        .await
}

async fn resume_chat_stream(
    app: crate::host::AppHandle,
    access: State<'_, AccountAccess>,
    id: String,
    stream_id: String,
) -> Result<(), String> {
    let _ = (app, access, id, stream_id);
    Err("Stream läuft lokal.".into())
}

async fn stop_chat(
    app: crate::host::AppHandle,
    access: State<'_, AccountAccess>,
    id: String,
) -> Result<serde_json::Value, String> {
    app.state::<subagents::SubagentRuns>().stop(&id);
    require_code_access(&access)?;
    if access.local_gateway.load(Ordering::Acquire) {
        return app.state::<gateway::Gateway>().stop(&id);
    }
    app.state::<local_chats::LocalChats>().stop(&id)
}

async fn answer_generation_interaction(
    access: State<'_, AccountAccess>,
    id: String,
    job_id: String,
    action: String,
    answer: serde_json::Value,
) -> Result<serde_json::Value, String> {
    require_code_access(&access)?;
    if access.local_gateway.load(Ordering::Acquire) {
        return Err("Diese Freigabe gehört zu einem NextLLMs-Konto-Chat.".into());
    }
    tokio::task::spawn_blocking(move || {
        auth::answer_generation_interaction(id, job_id, action, answer)
    })
    .await
    .map_err(|_| "Rückmeldung konnte nicht gesendet werden".to_string())?
}

fn quick_shortcut_path(app: &crate::host::AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|dir| dir.join("quick-input-shortcut.txt"))
        .map_err(|_| "Einstellungsordner ist nicht verfügbar.".into())
}

fn save_quick_shortcut(path: &std::path::Path, value: &str) -> std::io::Result<()> {
    let parent = path.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(value.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

#[test]
fn quick_shortcut_file_preserves_custom_and_disabled_settings() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings").join("quick-input-shortcut.txt");
    save_quick_shortcut(&path, "Ctrl+Shift+Space").unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "Ctrl+Shift+Space");
    save_quick_shortcut(&path, "").unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "");
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn SetThreadExecutionState(es_flags: u32) -> u32;
}

fn get_keep_awake(state: State<'_, KeepAwakeState>) -> Result<bool, String> {
    Ok(*state.0.lock().map_err(|_| "Status nicht verfügbar")?)
}

fn set_keep_awake(enabled: bool, state: State<'_, KeepAwakeState>) -> Result<bool, String> {
    #[cfg(windows)]
    unsafe {
        const ES_CONTINUOUS: u32 = 0x8000_0000;
        const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
        let flags = if enabled {
            ES_CONTINUOUS | ES_SYSTEM_REQUIRED
        } else {
            ES_CONTINUOUS
        };
        SetThreadExecutionState(flags);
    }
    if let Ok(mut s) = state.0.lock() {
        *s = enabled;
    }
    Ok(enabled)
}

fn get_storage_info(
    app: crate::host::AppHandle,
    reg: State<'_, ProjectRegistry>,
    attachments_state: State<'_, Attachments>,
) -> Result<StorageInfo, String> {
    let data_dir = app
        .path()
        .app_local_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir());
    let (temp_files, temp_bytes) = attachments_state.stats()?;
    let projects_count = reg.0.lock().map(|r| r.len()).unwrap_or(0);
    Ok(StorageInfo {
        data_dir: data_dir.display().to_string(),
        temp_files,
        temp_bytes,
        projects_count,
    })
}

fn clear_temp_storage(attachments_state: State<'_, Attachments>) -> Result<u64, String> {
    attachments_state.clear_all()
}

fn open_data_folder(app: crate::host::AppHandle) -> Result<(), String> {
    let data_dir = app
        .path()
        .app_local_data_dir()
        .map_err(|_| "Datenordner nicht gefunden".to_string())?;
    let _ = fs::create_dir_all(&data_dir);
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(&data_dir)
            .spawn()
            .map_err(|e| format!("Ordner konnte nicht geöffnet werden: {e}"))?;
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("xdg-open")
            .arg(&data_dir)
            .spawn()
            .map_err(|e| format!("Ordner konnte nicht geöffnet werden: {e}"))?;
    }
    Ok(())
}

fn open_external_url(url: String) -> Result<(), String> {
    let parsed = url::Url::parse(url.trim()).map_err(|_| "Ungültige URL".to_string())?;
    if parsed.scheme() != "https" {
        return Err("Nur HTTPS-Links sind erlaubt.".into());
    }
    webbrowser::open(parsed.as_str()).map_err(|e| format!("Link konnte nicht geöffnet werden: {e}"))
}

fn get_close_to_tray(state: State<'_, CloseToTrayState>) -> bool {
    state.0.lock().map(|g| *g).unwrap_or(false)
}

fn set_close_to_tray(state: State<'_, CloseToTrayState>, enabled: bool) -> Result<bool, String> {
    let mut guard = state.0.lock().map_err(|_| "Tray-Status nicht verfügbar")?;
    *guard = enabled;
    Ok(*guard)
}

fn get_app_platform() -> String {
    let os = match std::env::consts::OS {
        "windows" => "Windows",
        "macos" => "macOS",
        "linux" => "Linux",
        other => other,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "64-Bit / x64",
        "aarch64" => "ARM64",
        "x86" => "32-Bit / x86",
        other => other,
    };
    format!("{os} ({arch})")
}

async fn check_for_updates() -> Result<updater::UpdateInfo, String> {
    updater::check_for_updates(env!("CARGO_PKG_VERSION")).await
}

async fn install_update(
    app: crate::host::AppHandle,
    info: updater::UpdateInfo,
) -> Result<(), String> {
    updater::download_and_install_update(app, info).await
}

async fn download_update(
    app: crate::host::AppHandle,
    info: updater::UpdateInfo,
) -> Result<String, String> {
    updater::download_update_only(app, info).await
}

fn apply_downloaded_update(app: crate::host::AppHandle, new_path: String) -> Result<(), String> {
    updater::apply_downloaded_update(app, new_path)
}

mod host;
mod ui;
fn main() -> eframe::Result {
    ui::run()
}
