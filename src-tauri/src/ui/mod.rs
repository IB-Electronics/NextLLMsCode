use crate::*;
use eframe::egui::{self, *};
use host::AppHandle;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};
mod conversation;
mod desktop;
mod dialogs;
mod paint;
mod preferences;
pub(crate) mod tools;
pub(crate) use tools::Approval;
#[cfg(feature = "ui-check")]
mod checks;
mod platform;
mod winter;
use paint::*;
use preferences::Preferences;
type ResultData = Result<Value, String>;
fn string(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().into()
}
fn array(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn job<T, F>(app: &AppHandle, kind: &'static str, f: impl FnOnce(AppHandle) -> F + Send + 'static)
where
    T: Serialize + Send + 'static,
    F: std::future::Future<Output = Result<T, String>> + Send + 'static,
{
    let a = app.clone();
    tokio::spawn(async move {
        match f(a.clone()).await {
            Ok(data) => {
                let _ = a.emit(kind, data);
            }
            Err(error) => {
                let _ = a.emit("failure", json!({"kind":kind,"error":error}));
            }
        }
    });
}
#[derive(PartialEq, Clone, Copy, Default)]
enum Dialog {
    #[default]
    None,
    Settings,
    Project,
    Rename,
    Delete,
    Details,
    Skill,
    Approve,
    Artifacts,
    DeleteProject,
    Discard,
    Search,
}
#[derive(Default)]
struct Editor {
    open: bool,
    files: Vec<String>,
    scripts: Vec<String>,
    html: Option<(Id, std::sync::Arc<egui::Galley>)>,
    tabs: Vec<String>,
    actions: bool,
    search: bool,
    tasks: bool,
    output: String,
    task_id: String,
    find: String,
    find_open: bool,
    filter: String,
    file: Option<EditorFile>,
    original: String,
    git: Vec<agent::GitStatusEntry>,
    diff: Option<GitFileDiff>,
    query: String,
    results: Vec<ProjectSearchMatch>,
    branch: String,
    commit: String,
    branches: Vec<String>,
    preview: bool,
}
impl Editor {
    fn dirty(&self) -> bool {
        self.file
            .as_ref()
            .is_some_and(|f| f.content != self.original)
    }
}
struct Desktop {
    app: AppHandle,
    rx: Receiver<host::Event>,
    assets: Assets,
    platform: platform::Platform,
    quit: bool,
    session: Value,
    owner: String,
    prefs: Preferences,
    saved: Preferences,
    save_at: Option<Instant>,
    loading: bool,
    step: usize,
    config: auth::GatewayConfig,
    key: String,
    provider: String,
    discovered: Vec<String>,
    model_input: String,
    gateway_pending: bool,
    skills_filter: String,
    provider_status: String,
    chats: Vec<Value>,
    id: String,
    messages: Vec<Value>,
    stream: String,
    live: String,
    busy: bool,
    focus: bool,
    draft: String,
    goal: bool,
    plan: bool,
    permission: usize,
    model: String,
    effort: String,
    attachments: Vec<Value>,
    project: String,
    projects: Vec<Project>,
    editor: Editor,
    skills: Vec<Value>,
    selection: Value,
    narrow: bool,
    sidebar: bool,
    search: bool,
    filter: String,
    settings_filter: String,
    model_filter: String,
    settings_tab: usize,
    dialog: Dialog,
    field: String,
    editing_project: String,
    error: String,
    notice: String,
    quota: Value,
    quota_due: Instant,
    quota_busy: bool,
    context: Value,
    update: Option<updater::UpdateInfo>,
    download: Option<u64>,
    snow: winter::Winter,
    pending: Option<tools::Approval>,
    cancel: std::sync::Arc<AtomicBool>,
    activity: Vec<Value>,
    undo: Vec<(String, String)>,
    legacy: usize,
    pending_nav: Option<(String, String)>,
    offline: bool,
    #[cfg(all(not(feature = "ui-check"), not(test)))]
    tray_check: u8,
    rendered: Vec<Option<std::sync::Arc<tools::Reply>>>,
    details_copied: Option<(&'static str, Instant)>,
    copied_msg: Option<(usize, Instant)>,
    copied_user: Option<(usize, Instant)>,
    gateway_stats: Value,
    search_index: usize,
    modal_opened: Option<Instant>,
    skill_updates: Value,
    skill_updates_busy: bool,
    skill_updating: String,
    skill_status: String,
    skill_logos: HashMap<String, Option<TextureHandle>>,
    skill_logo_pending: std::collections::HashSet<String>,
}
impl Desktop {
    fn new(ctx: &Context, offline: bool) -> Self {
        let (app, rx) = AppHandle::new(ctx.clone());
        let assets = Assets::new(ctx);
        let platform = platform::Platform::new(&app, offline);
        let d = Self {
            app,
            rx,
            assets,
            platform,
            quit: false,
            session: Value::Null,
            owner: String::new(),
            prefs: Preferences::default(),
            saved: Preferences::default(),
            save_at: None,
            loading: !offline,
            step: 0,
            config: auth::GatewayConfig {
                format: "openai".into(),
                url: String::new(),
                model: String::new(),
                auth_method: "bearer".into(),
                auth_header_name: String::new(),
                models: vec![],
                discover: false,
            },
            key: String::new(),
            provider: "auto".into(),
            discovered: vec![],
            model_input: String::new(),
            gateway_pending: false,
            skills_filter: String::new(),
            provider_status: String::new(),
            chats: vec![],
            id: String::new(),
            messages: vec![],
            stream: String::new(),
            live: String::new(),
            busy: false,
            focus: true,
            draft: String::new(),
            goal: false,
            plan: false,
            permission: 1,
            model: String::new(),
            effort: "low".into(),
            attachments: vec![],
            project: String::new(),
            projects: vec![],
            editor: Editor::default(),
            skills: vec![],
            selection: Value::Null,
            narrow: ctx.content_rect().width() < 900.,
            sidebar: ctx.content_rect().width() >= 900.,
            search: false,
            filter: String::new(),
            settings_filter: String::new(),
            model_filter: String::new(),
            settings_tab: 0,
            dialog: Dialog::None,
            field: String::new(),
            editing_project: String::new(),
            error: String::new(),
            notice: String::new(),
            quota: Value::Null,
            quota_due: Instant::now(),
            quota_busy: false,
            context: Value::Null,
            update: None,
            download: None,
            snow: Default::default(),
            pending: None,
            cancel: Default::default(),
            activity: vec![],
            undo: vec![],
            legacy: 0,
            pending_nav: None,
            offline,
            #[cfg(all(not(feature = "ui-check"), not(test)))]
            tray_check: 0,
            rendered: vec![],
            details_copied: None,
            copied_msg: None,
            copied_user: None,
            gateway_stats: Value::Null,
            search_index: 0,
            modal_opened: None,
            skill_updates: Value::Null,
            skill_updates_busy: false,
            skill_updating: String::new(),
            skill_status: String::new(),
            skill_logos: HashMap::new(),
            skill_logo_pending: std::collections::HashSet::new(),
        };
        if !offline {
            updater::spawn_update_watcher(d.app.clone());
            job(&d.app, "boot", |a| async move {
                load_session(a.clone(), a.state(), None).await
            });
        }
        d
    }
    fn open_dialog(&mut self, dialog: Dialog) {
        if self.dialog != dialog {
            self.modal_opened = Some(Instant::now());
        }
        self.dialog = dialog;
        if dialog == Dialog::Search {
            self.filter.clear();
            self.search_index = 0;
        }
    }
    fn refresh_context(&self) {
        if self.model.is_empty() || self.offline || self.owner.is_empty() {
            return;
        }
        let (m, c) = (
            self.model.clone(),
            (!self.id.is_empty()).then_some(self.id.clone()),
        );
        job(&self.app, "context", move |a| async move {
            context_window(a.clone(), a.state(), m, c).await
        });
    }
    fn refresh_gateway_stats(&self) {
        if self.session["localGateway"] != true || self.offline {
            return;
        }
        job(&self.app, "gateway-stats", |a| async move {
            gateway_usage_stats(a.clone(), a.state()).await
        });
    }
    fn t(&self, key: &str) -> &'static str {
        translate(&self.prefs.language, key)
    }
    fn flush(&mut self) {
        if !self.offline && !self.owner.is_empty() && self.prefs != self.saved {
            match self.prefs.save(&self.app, &self.owner) {
                Ok(()) => self.saved = self.prefs.clone(),
                Err(e) => self.error = e,
            }
        }
        self.save_at = None;
    }
    fn login(&mut self, data: Value) {
        self.loading = false;
        self.owner = string(&data["user"], "id");
        self.quota = data["user"]["usage"]["daily"].clone();
        self.session = data;
        self.error.clear();
        self.key.clear();
        if self.session["codeAccess"] != true || self.owner.is_empty() {
            return;
        }
        self.prefs = match Preferences::load(&self.app, &self.owner) {
            Ok(mut p) => {
                if self.step > 0 {
                    p.theme = self.prefs.theme.clone()
                }
                p
            }
            Err(e) => {
                self.error = e;
                self.owner.clear();
                return;
            }
        };
        self.saved = self.prefs.clone();
        if self.step > 0 {
            self.saved.theme.clear();
        }
        self.projects = list_projects(self.app.state()).unwrap_or_default();
        self.model = array(&self.session["models"])
            .iter()
            .find(|m| string(m, "id").contains("deepseek-v4.1-flash"))
            .or_else(|| array(&self.session["models"]).first())
            .map(|m| string(m, "id"))
            .unwrap_or_default();
        self.new_chat_in_last_project();
        if self.session["localGateway"] == true {
            self.provider = "local".into();
            job(&self.app, "local-config", |_| async {
                gateway::configuration()
            });
        }
        self.refresh_chats();
        self.skills_action("list", "");
        self.refresh_quota();
        self.refresh_context();
        if self.session["localGateway"] == true {
            self.refresh_gateway_stats();
        }
        self.legacy = 0;
        if self.session["localGateway"] != true {
            job(&self.app, "legacy", |a| async move {
                legacy_chat_count(a.clone(), a.state())
            });
        }
    }
    fn refresh_quota(&mut self) {
        let has_account =
            self.session["localGateway"] != true || self.session["accountUser"].is_object();
        if self.quota_busy || self.owner.is_empty() || !has_account || self.offline {
            return;
        }
        self.quota_busy = true;
        job(&self.app, "quota", |_| async {
            load_quota(Some(true)).await
        });
    }
    fn refresh_chats(&self) {
        let owner = self.owner.clone();
        job(&self.app, "chats", move |a| async move {
            let mut list = list_chats(a.clone(), a.state()).await?;
            list["owner"] = json!(owner);
            Ok(list)
        });
    }
    fn skills_action(&self, op: &str, id: &str) {
        let (op, id) = (op.to_owned(), id.to_owned());
        job(&self.app, "skills", move |a| async move {
            manage_skills(a.clone(), a.state(), op, Some(id)).await
        });
    }
    fn new_chat_in_last_project(&mut self) {
        let project = self.prefs.last.clone();
        if !project.is_empty() && !self.projects.iter().any(|entry| entry.id == project) {
            self.forget_project_reference(&project);
        }
        self.navigate(String::new(), self.prefs.last.clone());
    }

    fn forget_project_reference(&mut self, project: &str) {
        if self.prefs.last == project {
            self.prefs.last.clear();
        }
        self.prefs.projects.retain(|_, id| id != project);
    }

    fn navigate(&mut self, id: String, project: String) {
        if self.busy || self.download.is_some() {
            return;
        }
        if self.editor.dirty() {
            self.pending_nav = Some((id, project));
            self.dialog = Dialog::Discard;
            return;
        }
        self.editor = Editor::default();
        self.undo.clear();
        self.activity.clear();
        self.project.clear();
        self.permission = 1;
        self.plan = false;
        self.goal = false;
        *self.app.state::<ActiveProject>().0.lock().unwrap() = None;
        self.app.state::<Workspace>().0.lock().unwrap().clear();
        if !project.is_empty() {
            match select_project(
                self.app.state(),
                self.app.state(),
                self.app.state(),
                project,
            ) {
                Ok(p) => self.project = p.id,
                Err(e) => self.error = e,
            }
        }
        self.id = id.clone();
        self.focus = true;
        self.messages.clear();
        self.rendered.clear();
        self.live.clear();
        self.context = Value::Null;
        self.attachments.clear();
        let _ = self.app.state::<Attachments>().clear_all();
        self.draft.clear();
        self.search = false;
        self.filter.clear();
        if let Some((m, e)) = self.prefs.models.get(&id) {
            if array(&self.session["models"]).iter().any(|v| v["id"] == *m) {
                self.model = m.clone();
                self.effort = e.clone();
            }
        }
        self.permission = *self.prefs.permissions.get(&id).unwrap_or(&1).min(&2);
        if !id.is_empty() {
            self.reload();
        }
    }
    fn on_gateway_models(&mut self) {
        let models = array(&self.session["models"]);
        if !models.iter().any(|entry| entry["id"] == self.model) {
            self.model = models.first().map(|m| string(m, "id")).unwrap_or_default();
        }
    }
    fn reload(&self) {
        let id = self.id.clone();
        job(&self.app, "chat", move |a| async move {
            get_chat(a.clone(), a.state(), id).await
        });
    }
    fn events(&mut self, ctx: &Context) {
        while let Ok((kind, mut data)) = self.rx.try_recv() {
            if kind == "quota" {
                self.quota_busy = false;
                self.quota_due = Instant::now()
                    + Duration::from_secs(if self.busy || data["daily"].is_null() {
                        12
                    } else {
                        45
                    });
            }
            if kind == "failure" {
                let target = string(&data, "kind");
                let err = string(&data, "error");
                match target.as_str() {
                    "local-draft" => continue,
                    "boot" => {
                        self.loading = false;
                        continue;
                    }
                    "signed" => self.loading = false,
                    "local-saved" | "discover" | "account-enabled" => {
                        self.gateway_pending = false;
                        self.provider_status = err;
                        continue;
                    }
                    "quota" => {
                        self.quota_busy = false;
                        self.quota_due = Instant::now() + Duration::from_secs(12);
                        continue;
                    }
                    "turn" | "create" => {
                        self.busy = false;
                        self.pending = None;
                        if !self.id.is_empty() {
                            self.reload();
                            self.refresh_chats();
                        }
                    }
                    "download" => self.download = None,
                    "task" => {
                        self.busy = false;
                        self.editor.task_id.clear();
                        self.editor.output = err;
                        continue;
                    }
                    "skills" => {
                        let key = format!("skills.{err}");
                        let message = self.t(&key);
                        self.error = if message == "—" {
                            self.t("skills.loadError")
                        } else {
                            message
                        }
                        .into();
                        continue;
                    }
                    "skill-updates" => {
                        self.skill_updates_busy = false;
                        self.skill_status = err;
                        continue;
                    }
                    "skill-updated" => {
                        self.skill_updating.clear();
                        self.skill_status = err;
                        continue;
                    }
                    "skill-logo" => continue,
                    _ => {}
                }
                self.error = err;
                continue;
            }
            match kind {
                "exit" => {
                    #[cfg(all(not(feature = "ui-check"), not(test)))]
                    if self.offline {
                        assert_eq!(self.tray_check, 3);
                    }

                    if self.editor.dirty() {
                        self.dialog = Dialog::Discard;
                        self.pending_nav = None;
                        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    } else {
                        self.quit = true;
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                }
                "show" | "quick" => {
                    #[cfg(all(not(feature = "ui-check"), not(test)))]
                    if self.offline {
                        assert_eq!(self.tray_check, 1);
                        self.tray_check = 2;
                        ctx.request_repaint();
                    }

                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                    if kind == "quick" && !self.busy && !self.owner.is_empty() {
                        self.dialog = Dialog::None;
                        self.navigate(String::new(), String::new())
                    }
                }
                "boot" | "signed" => self.login(data),
                "account-enabled" => {
                    self.gateway_pending = false;
                    self.flush();
                    self.provider = "auto".into();
                    self.provider_status.clear();
                    self.chats.clear();
                    self.messages.clear();
                    self.login(data);
                }
                "account-signed-in" => {
                    self.gateway_pending = false;
                    self.session["accountUser"] = data["accountUser"].take();
                    self.provider_status.clear();
                    self.refresh_quota();
                }
                "account-signed-out" => {
                    self.gateway_pending = false;
                    if let Some(obj) = self.session.as_object_mut() {
                        obj.remove("accountUser");
                    }
                    self.quota = Value::Null;
                }
                "gateway-disconnected" => {
                    self.gateway_pending = false;
                    self.flush();
                    self.provider = "auto".into();
                    self.provider_status.clear();
                    self.discovered.clear();
                    self.config.models.clear();
                    self.config.discover = false;
                    self.chats.clear();
                    self.messages.clear();
                    self.gateway_stats = Value::Null;
                    if data.is_null() {
                        self.owner.clear();
                        self.session = Value::Null;
                        self.projects.clear();
                        self.dialog = Dialog::None;
                        self.step = 2;
                    } else {
                        self.login(data);
                    }
                }
                "gateway-stats" => self.gateway_stats = data,
                "local-draft" if self.provider == "local" && !self.config.url.is_empty() => {
                    if let Ok(config) = serde_json::from_value(data) {
                        self.config = config;
                    }
                }
                "local-saved" => {
                    self.gateway_pending = false;
                    self.key.clear();
                    self.provider_status = self.t("gateway.saved").into();
                    if self.session["localGateway"] == true {
                        self.session["models"] = data["models"].take();
                        self.config.model = self.session["models"][0]["name"]
                            .as_str()
                            .unwrap_or("")
                            .into();
                        self.on_gateway_models();
                    } else {
                        self.flush();
                        self.chats.clear();
                        self.login(data);
                    }
                }
                "local-config" => {
                    if self.session["localGateway"] == true {
                        if let Ok(config) = serde_json::from_value::<auth::GatewayConfig>(data) {
                            self.config = config;
                            if self.config.discover && !self.gateway_pending {
                                self.discover_models(false);
                            }
                        }
                    }
                }
                "discover" => {
                    self.gateway_pending = false;
                    if data["url"] != self.config.url
                        || data["format"] != self.config.format
                        || data["auth"] != self.config.auth_method
                        || data["header"] != self.config.auth_header_name
                    {
                        continue;
                    }
                    self.discovered =
                        serde_json::from_value(data["models"].take()).unwrap_or_default();
                    self.provider_status = format!(
                        "{} · {}",
                        self.t("gateway.discovered"),
                        self.discovered.len()
                    );
                    if data["active"] == true && self.session["localGateway"] == true {
                        self.session["models"] = json!(gateway::model_entries(
                            &self.config.model,
                            &self.config.models,
                            &self.discovered
                        ));
                        self.on_gateway_models();
                    }
                }
                "logout" => {
                    self.legacy = 0;
                    self.discovered.clear();
                    self.config.models.clear();
                    self.config.discover = false;
                    self.provider = "auto".into();
                    self.config.url.clear();
                    self.config.model.clear();
                    self.stream.clear();
                    self.field.clear();
                    self.provider_status.clear();
                    self.owner.clear();
                    self.quota_busy = false;
                    self.effort = "low".into();
                    self.model.clear();
                    self.error.clear();
                    ctx.data_mut(|d| d.clear());
                    self.project.clear();
                    self.projects.clear();
                    self.session = Value::Null;
                    self.prefs = Preferences::default();
                    self.saved = self.prefs.clone();
                    self.chats.clear();
                    self.navigate(String::new(), String::new());
                    self.dialog = Dialog::None;
                    self.step = 2;
                    self.key.clear();
                    self.skills.clear();
                    self.quota = Value::Null;
                    self.selection = Value::Null;
                }
                "quota"
                    if data["accountId"] == self.owner
                        || self.session["accountUser"]["id"] == data["accountId"] => {
                    if let Some(hue) = data["workspaceHue"].as_str() {
                        self.session["user"]["preferences"]["workspaceHue"] = json!(hue);
                    }
                    let d = data["daily"].take();
                    if d["creditsUnlimited"] == true
                        || d["creditsRemaining"].is_number()
                        || d["creditsRemainingLive"].is_number()
                    {
                        self.quota = d;
                    }
                }
                "legacy" => self.legacy = data.as_u64().unwrap_or_default() as usize,
                "imported" => {
                    if data["cancelled"] != true {
                        self.legacy = 0;
                        self.refresh_chats();
                    }
                }
                "chats" if data["owner"] == self.owner && !self.owner.is_empty() => {
                    self.chats = array(&data["chats"]).to_vec()
                }
                "files" if data["project"] == self.project => {
                    self.editor.files =
                        serde_json::from_value(data["files"].take()).unwrap_or_default();
                    self.editor.scripts =
                        serde_json::from_value(data["scripts"].take()).unwrap_or_default();
                }
                "git" if data["project"] == self.project => {
                    self.editor.git =
                        serde_json::from_value(data["entries"].take()).unwrap_or_default();
                    self.editor.branches =
                        serde_json::from_value(data["branches"].take()).unwrap_or_default();
                }
                "task" => {
                    self.busy = false;
                    self.editor.task_id.clear();
                    self.editor.output =
                        format!("{}\nExit {}", string(&data, "output"), data["code"]);
                    self.refresh_files();
                }
                "git-modified" => self.refresh_files(),
                "chat" if !self.busy && data["chat"]["id"] == self.id => {
                    self.messages = match data["chat"]["messages"].take() {
                        Value::Array(v) => v,
                        _ => vec![],
                    };
                    self.rendered.clear();
                    self.live.clear();
                    self.refresh_context();
                }
                "desktop-chat-title" => self.refresh_chats(),
                "duplicate" => {
                    let id = string(&data, "id");
                    let project = string(&data, "project");
                    self.prefs.projects.insert(id.clone(), project.clone());
                    self.navigate(id, project);
                    self.refresh_chats();
                }
                "delete" => {
                    if let Some(id) = data.as_str() {
                        self.prefs.titles.remove(id);
                        self.prefs.projects.remove(id);
                        self.prefs.changes.remove(id);
                        self.prefs.models.remove(id);
                        self.prefs.permissions.remove(id);
                    }
                    if data == self.id {
                        self.navigate(String::new(), self.project.clone())
                    }
                    self.refresh_chats();
                }
                "create" => {
                    self.id = string(&data["chat"], "id");
                    if self.id.is_empty() || self.cancel.load(Ordering::Acquire) {
                        self.busy = false;
                        if !self.id.is_empty() {
                            let id = std::mem::take(&mut self.id);
                            job(&self.app, "cancelled-create", move |a| async move {
                                delete_chat(a.clone(), a.state(), id).await
                            });
                        }
                        continue;
                    }
                    self.prefs
                        .projects
                        .insert(self.id.clone(), self.project.clone());
                    self.busy = false;
                    self.send();
                }
                "desktop-stream" if data["stream_id"] == self.stream => {
                    if let Ok(bytes) = serde_json::from_value::<Vec<u8>>(data["bytes"].take()) {
                        if !bytes.starts_with(&[1]) {
                            self.live.push_str(&String::from_utf8_lossy(&bytes))
                        }
                    }
                }
                "activity" => self.activity.push(data),
                "next-round" => self.live.clear(),
                "changed" => self.undo.push((string(&data, "id"), string(&data, "path"))),
                "turn" => {
                    self.busy = false;
                    self.pending = None;
                    self.reload();
                    self.refresh_chats();
                    self.refresh_quota();
                    self.refresh_context();
                    if self.session["localGateway"] == true {
                        self.refresh_gateway_stats();
                    }
                    if self.prefs.sound_on_done {
                        platform::sound();
                    }
                }
                "skills" => {
                    if data["skills"].is_array() {
                        self.skills = array(&data["skills"]).to_vec()
                    } else if data["id"].is_string() {
                        self.selection = data;
                        self.open_dialog(Dialog::Skill);
                    }
                }
                "skill-updates" => {
                    self.skill_updates_busy = false;
                    let any = data
                        .as_object()
                        .is_some_and(|m| m.values().any(|v| v["available"] == true));
                    self.skill_updates = data;
                    self.skill_status = if any {
                        String::new()
                    } else {
                        self.t("skills.upToDate").into()
                    };
                }
                "skill-updated" => {
                    let updated_name = std::mem::take(&mut self.skill_updating);
                    if data["skills"].is_array() {
                        self.skills = array(&data["skills"]).to_vec();
                    }
                    if let Some(map) = self.skill_updates.as_object_mut() {
                        map.remove(&updated_name);
                    }
                    self.skill_status = self.t("skills.updated").into();
                }
                "skill-logo" => {
                    let url = string(&data, "url");
                    self.skill_logo_pending.remove(&url);
                    let tex = (|| {
                        let bytes: Vec<u8> =
                            serde_json::from_value(data["bytes"].clone()).ok()?;
                        if bytes.starts_with(b"<svg") || bytes.starts_with(b"<?xml") {
                            let tree =
                                resvg::usvg::Tree::from_data(&bytes, &Default::default()).ok()?;
                            let mut pixels = resvg::tiny_skia::Pixmap::new(64, 64)?;
                            let sx = 64. / tree.size().width().max(1.);
                            let sy = 64. / tree.size().height().max(1.);
                            let s = sx.min(sy);
                            resvg::render(
                                &tree,
                                resvg::tiny_skia::Transform::from_scale(s, s),
                                &mut pixels.as_mut(),
                            );
                            Some(ctx.load_texture(
                                &url,
                                ColorImage::from_rgba_premultiplied([64, 64], pixels.data()),
                                TextureOptions::LINEAR,
                            ))
                        } else {
                            let img = image::load_from_memory(&bytes)
                                .ok()?
                                .thumbnail(96, 96)
                                .to_rgba8();
                            Some(ctx.load_texture(
                                &url,
                                ColorImage::from_rgba_unmultiplied(
                                    [img.width() as usize, img.height() as usize],
                                    &img,
                                ),
                                TextureOptions::LINEAR,
                            ))
                        }
                    })();
                    if !url.is_empty() {
                        self.skill_logos.insert(url, tex);
                    }
                }
                "provider" if self.session["localGateway"] != true && self.provider != "local" => {
                    self.provider = string(&data, "providerPreference");
                    if let Ok(c) = serde_json::from_value(data["gateway"].clone()) {
                        self.config = c;
                    }
                    self.provider_status = if data["gateway"]["hasKey"] == true {
                        "✓".into()
                    } else {
                        String::new()
                    };
                }
                "context" if data["model"] == self.model => self.context = data,
                "update-available" | "updates" => {
                    if data["available"] == true {
                        self.update = serde_json::from_value(data).ok()
                    } else {
                        self.notice = self.t("settings.latest").into()
                    }
                }
                "update-progress" => self.download = data["percent"].as_u64(),
                _ => {}
            }
        }
        if let Ok(approval) = self.platform.approvals.try_recv() {
            self.pending = Some(approval);
            self.dialog = Dialog::Approve;
            ctx.send_viewport_cmd(ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(
                egui::UserAttentionType::Informational,
            ));
        }
    }
}
#[cfg(all(not(feature = "ui-check"), not(test)))]
impl Desktop {
    fn hide_for_tray_check(&self, ctx: &Context, action: &'static str) {
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        let app = self.app.clone();
        std::thread::spawn(move || {
            for _ in 0..80 {
                if !app.window_visible() {
                    // Leave the native window hidden long enough to stop its normal redraws.
                    std::thread::sleep(Duration::from_millis(240));
                    assert!(app.emit(action, ()).is_ok());
                    return;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        });
    }
}
impl eframe::App for Desktop {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        #[cfg(all(not(feature = "ui-check"), not(test)))]
        if self.offline && self.tray_check == 2 {
            if self.app.window_visible() {
                self.tray_check = 3;
                self.hide_for_tray_check(ctx, "exit");
            } else {
                ctx.request_repaint_after(Duration::from_millis(25));
            }
        }
        self.events(ctx);
        #[cfg(all(not(feature = "ui-check"), not(test)))]
        if self.offline && self.tray_check == 0 {
            if ctx.cumulative_frame_nr() >= 3 && self.app.window_visible() {
                self.tray_check = 1;
                self.hide_for_tray_check(ctx, "show");
            } else {
                ctx.request_repaint_after(Duration::from_millis(25));
            }
        }
        #[cfg(feature = "ui-check")]
        self.capture(ctx);
        let narrow = ctx.content_rect().width() < 900.;
        if self.narrow != narrow {
            self.sidebar = !narrow;
            self.narrow = narrow;
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.quit {
            if self.prefs.background_run && self.platform.can_hide() {
                self.flush();
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            } else if self.editor.dirty() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.dialog = Dialog::Discard;
                self.pending_nav = None;
            }
        }
        if self.quota_due <= Instant::now()
            || ctx.input(|i| {
                i.events
                    .iter()
                    .any(|e| matches!(e, Event::WindowFocused(true)))
            })
        {
            self.refresh_quota()
        }
        if !self.offline
            && self.session["codeAccess"] == true
            && self.dialog == Dialog::None
            && self.download.is_none()
        {
            if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::N)) {
                self.new_chat_in_last_project();
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::U)) {
                self.attach();
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Comma)) {
                self.settings(0)
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::B)) {
                self.sidebar = !self.sidebar
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::K)) {
                self.open_dialog(Dialog::Search);
            }
            if ctx.memory(|m| m.has_focus(Id::new("prompt")))
                && ctx.input(|i| {
                    i.modifiers.ctrl
                        && i.key_pressed(Key::V)
                        && !i.events.iter().any(|ev| matches!(ev, Event::Paste(_)))
                })
            {
                self.paste_image();
            }
        }
        if !self.owner.is_empty()
            && !self.offline
            && self.prefs != self.saved
            && self.save_at.is_none()
        {
            self.save_at = Some(Instant::now() + Duration::from_millis(450))
        }
        if self.save_at.is_some_and(|t| t <= Instant::now()) {
            self.flush()
        }
        ctx.request_repaint_after(Duration::from_millis(if self.save_at.is_some() {
            450
        } else {
            4000
        }));
        let dark = match self.prefs.theme.as_str() {
            "light" => false,
            "dark" => true,
            _ => ctx.system_theme() != Some(Theme::Light),
        };
        if dark != ctx.style().visuals.dark_mode {
            ctx.set_visuals(if dark {
                Visuals::dark()
            } else {
                Visuals::light()
            })
        }
        let mut p = Palette::new(dark);
        let hue = if self.prefs.accent == "account" {
            self.session["user"]["preferences"]["workspaceHue"]
                .as_str()
                .unwrap_or("")
        } else {
            &self.prefs.accent
        };
        p.accent = paint::accent(hue);
        ctx.style_mut(|style| {
            style.visuals.selection.bg_fill = p.accent.gamma_multiply(0.65);
            style.visuals.hyperlink_color = p.accent;
        });
        CentralPanel::default()
            .frame(Frame::NONE.fill(p.canvas))
            .show(ctx, |ui| {
                ui.visuals_mut().override_text_color = Some(p.text);
                let rect = ui.max_rect();
                let ready = self.session["codeAccess"] == true && !self.owner.is_empty();
                self.header(ui, rect, p, ready);
                let body = Rect::from_min_max(rect.min + vec2(0., 40.), rect.max);
                if self.loading {
                    let at = rect.center();
                    self.assets
                        .icon(ui, at - vec2(78., 0.), "logo", 44., p.text);
                    text(
                        ui,
                        at - vec2(42., 15.),
                        Align2::LEFT_CENTER,
                        "NextLLMs Code",
                        20.,
                        true,
                        p.text,
                    );
                    text(
                        ui,
                        at + vec2(-42., 12.),
                        Align2::LEFT_CENTER,
                        self.t("startup.loading"),
                        12.,
                        false,
                        p.muted,
                    );
                    let phase = ui.input(|i| i.time) as f32;
                    ui.painter().rect_filled(
                        r(at.x + ((phase * 5.).sin() * 32.), at.y + 29., 50., 2.),
                        1,
                        p.border,
                    );
                    ctx.request_repaint_after(Duration::from_millis(32));
                } else if self.session.is_null() {
                    self.onboard(ui, body, p)
                } else if !ready {
                    ui.scope_builder(
                        UiBuilder::new().max_rect(rect.shrink2(rect.size() * 0.32)),
                        |ui| {
                            ui.vertical_centered(|ui| {
                                ui.heading("NextLLMs Code");
                                ui.label("Premium · Pro");
                                if ui.button(self.t("settings.signOut")).clicked() {
                                    self.logout()
                                }
                            });
                        },
                    );
                } else {
                    self.workspace(ui, body, p)
                }
            });
        self.dialogs(ctx, p);
        if !self.error.is_empty() {
            Area::new("notice".into())
                .anchor(Align2::CENTER_TOP, [0., 44.])
                .order(Order::Foreground)
                .show(ctx, |ui| {
                    Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_max_width(580.);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(&self.error);
                            if ui.button("×").clicked() {
                                self.error.clear()
                            }
                        });
                    });
                });
        }
        if ctx.output(|output| output.cursor_icon == CursorIcon::Default) {
            let hovered = ctx.interaction_snapshot(|snapshot| snapshot.hovered.clone());
            if hovered.into_iter().any(|id| {
                ctx.read_response(id).is_some_and(|response| {
                    response.enabled() && response.hovered() && response.sense.senses_click()
                })
            }) {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
        }
    }
    fn on_exit(&mut self) {
        self.app.detach_window();
        self.flush();
        self.cancel.store(true, Ordering::Release);
        if let Some(action) = self.pending.take() {
            let _ = action.answer.send(false);
        }
        let id = if self.editor.task_id.is_empty() {
            &self.stream
        } else {
            &self.editor.task_id
        };
        let _ = cancel_agent_command(self.app.state(), id.clone());
    }
}
pub fn run() -> eframe::Result {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(3)
        .enable_all()
        .build()
        .unwrap();
    let _guard = runtime.enter();
    let offline = cfg!(feature = "ui-check")
        || std::env::args_os()
            .nth(1)
            .is_some_and(|s| s == "--installation-check");
    let Some(_instance) = platform::instance(offline) else {
        return Ok(());
    };
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../icons/icon.png")).unwrap();
    let opts = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([1280., 800.])
            .with_min_inner_size([720., 500.])
            .with_decorations(false)
            .with_icon(icon),
        ..Default::default()
    };
    let result = eframe::run_native(
        "NextLLMs Code",
        opts,
        Box::new(move |cc| {
            let desktop = Desktop::new(&cc.egui_ctx, offline);
            desktop.app.attach_window(cc);
            Ok(Box::new(desktop))
        }),
    );
    drop(_guard);
    runtime.shutdown_background();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn native_chat_round_trip_and_shortcut() {
        let ctx = Context::default();
        let mut d = Desktop::new(&ctx, true);
        let app = d.app.clone();
        let account = app.state::<AccountAccess>();
        account.code.store(true, Ordering::Release);
        let local = app.state::<local_chats::LocalChats>();
        local.set_owner(Some("alice")).unwrap();
        d.owner = "alice".into();
        let original = create_chat(app.clone(), account).await.unwrap();
        let id = string(&original["chat"], "id");
        assert!(!id.is_empty());
        let copy = duplicate_chat(app.clone(), account, id.clone())
            .await
            .unwrap();
        let duplicate = string(&copy, "id");
        assert!(!duplicate.is_empty());
        assert_ne!(duplicate, id);
        d.id = duplicate.clone();
        d.project = "demo".into();
        d.draft = "unsubmitted".into();
        app.emit("chats",json!({"owner":"alice","chats":list_chats(app.clone(),account).await.unwrap()["chats"]})).unwrap();
        app.emit("chats", json!({"owner":"bob","chats":[]}))
            .unwrap();
        app.emit("quick", ()).unwrap();
        d.events(&ctx);
        assert!(d.id.is_empty() && d.project.is_empty() && d.draft.is_empty());
        assert_eq!(d.chats.len(), 2);
        delete_chat(app.clone(), account, duplicate).await.unwrap();
        assert_eq!(
            get_chat(app.clone(), account, id.clone()).await.unwrap()["chat"]["id"],
            id
        );
        local.set_owner(Some("bob")).unwrap();
        assert!(get_chat(app.clone(), account, id).await.is_err());
    }
    #[test]
    fn deleted_last_project_is_cleared_on_start_and_stays_cleared() {
        let mut desktop = Desktop::new(&Context::default(), true);
        desktop.prefs.last = "deleted".into();
        desktop
            .prefs
            .projects
            .insert("old-chat".into(), "deleted".into());
        desktop
            .prefs
            .projects
            .insert("other-chat".into(), "other-project".into());
        desktop.prefs.save(&desktop.app, "demo").unwrap();
        desktop.prefs = Preferences::load(&desktop.app, "demo").unwrap();
        desktop.new_chat_in_last_project();
        assert!(desktop.error.is_empty());
        assert!(desktop.project.is_empty());
        assert!(desktop.prefs.last.is_empty());
        assert!(!desktop.prefs.projects.contains_key("old-chat"));
        assert_eq!(desktop.prefs.projects["other-chat"], "other-project");
        desktop.prefs.save(&desktop.app, "demo").unwrap();
        assert!(Preferences::load(&desktop.app, "demo")
            .unwrap()
            .last
            .is_empty());
    }
    #[test]
    fn native_ui_interaction() {
        let ctx = Context::default();
        let mut app = Desktop::new(&ctx, true);
        app.owner = "demo".into();
        app.session = json!({"codeAccess":true, "user":{"displayName":"Test"}});
        app.sidebar = true;
        app.prefs.snow_theme = false;
        let mut frame = |events: Vec<Event>| {
            let input = RawInput {
                screen_rect: Some(r(0., 0., 1280., 800.)),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                let p = Palette::new(true);
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    app.header(ui, ui.max_rect(), p, true);
                    app.workspace(ui, r(0., 40., 1280., 760.), p);
                });
                app.dialogs(ctx, p);
            });
            (app.editor.open, app.sidebar, app.dialog)
        };
        frame(vec![]);
        frame(vec![]);
        let mut click = |pos: Pos2| {
            for pressed in [true, false] {
                frame(vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ]);
            }
            frame(vec![])
        };
        assert!(click(pos2(1118., 20.)).0);
        assert!(!click(pos2(1249., 68.)).0);
        assert!(!click(pos2(24., 20.)).1);
        assert!(click(pos2(24., 20.)).1);
        assert!(click(pos2(260., 770.)).2 == Dialog::Settings);
    }

    #[test]
    fn response_details_dialog_renders_single_model_and_rich_metrics() {
        let ctx = Context::default();
        let mut app = Desktop::new(&ctx, true);
        app.owner = "demo".into();
        app.prefs.language = "de".into();
        app.prefs.snow_theme = false;
        app.session = json!({"codeAccess":true, "user":{"displayName":"Test"}});
        app.dialog = Dialog::Details;
        app.selection = json!({
            "model": "qwen3-vl:8b-instruct",
            "requestedModel": "qwen3-vl:8b-instruct",
            "provider": "Ollama",
            "localGateway": true,
            "apiFormat": "openai",
            "endpoint": "http://localhost:11434/v1/chat/completions",
            "transport": "Stream (SSE)",
            "effort": "medium",
            "finishReason": "stop",
            "durationMs": 2480,
            "ttftMs": 340,
            "generationMs": 2140,
            "outputTokensPerSec": 57.9,
            "msPerToken": 17.3,
            "inputTokens": 108,
            "outputTokens": 124,
            "totalTokens": 232,
            "cachedTokens": 32,
            "outputChars": 612,
            "outputWords": 98,
            "outputLines": 12
        });
        let mut run_frame = || {
            let input = RawInput {
                screen_rect: Some(r(0., 0., 1280., 800.)),
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                let p = Palette::new(true);
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    app.workspace(ui, r(0., 40., 1280., 760.), p);
                });
                app.dialogs(ctx, p);
            })
        };
        let _ = run_frame();
        let output = run_frame();
        let mut texts = Vec::new();
        for shape in output.shapes {
            if let egui::Shape::Text(t) = shape.shape {
                texts.push(t.galley.job.text.clone());
            }
        }
        let joined = texts.join("\n");
        assert!(joined.contains("Verwendetes Modell"), "Missing Verwendetes Modell in:\n{joined}");
        assert!(!joined.contains("Angefragtes Modell"), "Unexpected Angefragtes Modell in:\n{joined}");
        assert!(joined.contains("57.9 tok/s"), "Missing tok/s in:\n{joined}");
        assert!(joined.contains("Ollama"), "Missing Ollama in:\n{joined}");
        assert!(joined.contains("Schließen"), "Missing Schließen in:\n{joined}");
        assert!(!joined.contains("Abbrechen"), "Unexpected Abbrechen in:\n{joined}");
    }

    #[test]
    fn conversation_renders_empty_reply_notice_for_protocol_only_message() {
        let ctx = Context::default();
        let mut app = Desktop::new(&ctx, true);
        app.owner = "demo".into();
        app.id = "c1".into();
        app.prefs.language = "de".into();
        app.prefs.snow_theme = false;
        app.session = json!({"codeAccess":true, "user":{"displayName":"Test"}});
        app.messages = vec![
            json!({"role":"user","content":"test"}),
            json!({"role":"assistant","content":":::  \n:::"}),
        ];
        let input = RawInput {
            screen_rect: Some(r(0., 0., 1280., 800.)),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            let p = Palette::new(true);
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                app.workspace(ui, r(0., 40., 1280., 760.), p);
            });
        });
        let mut texts = Vec::new();
        for shape in output.shapes {
            if let egui::Shape::Text(t) = shape.shape {
                texts.push(t.galley.job.text.clone());
            }
        }
        let joined = texts.join("\n");
        assert!(joined.contains("Es wurde kein Antworttext empfangen."));
    }

    #[test]
    fn search_dialog_filters_projects_and_chats() {
        let ctx = Context::default();
        let mut app = Desktop::new(&ctx, true);
        app.owner = "demo".into();
        app.prefs.language = "de".into();
        app.prefs.snow_theme = false;
        app.session = json!({"codeAccess":true, "user":{"displayName":"Test"}});
        app.projects = vec![
            Project { id: "p1".into(), name: "Orbit".into() },
            Project { id: "p2".into(), name: "Solaris".into() },
        ];
        app.chats = vec![
            json!({"id":"c1","title":"Orbit Landingpage"}),
            json!({"id":"c2","title":"Sonstiges"}),
        ];
        app.open_dialog(Dialog::Search);
        app.filter = "orbit".into();
        let mut run_frame = || {
            ctx.run(
                RawInput {
                    screen_rect: Some(r(0., 0., 1280., 800.)),
                    ..Default::default()
                },
                |ctx| {
                    let p = Palette::new(true);
                    app.dialogs(ctx, p);
                },
            )
        };
        let _ = run_frame();
        let output = run_frame();
        let joined: String = output
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(joined.contains("Orbit"));
        assert!(joined.contains("Orbit Landingpage"));
        assert!(!joined.contains("Solaris"));
        assert!(!joined.contains("Sonstiges"));
    }

    #[test]
    fn gateway_session_preserves_nextllms_account_display() {
        let ctx = Context::default();
        let mut app = Desktop::new(&ctx, true);
        app.owner = "local-gateway".into();
        app.prefs.language = "de".into();
        app.prefs.snow_theme = false;
        app.session = json!({
            "codeAccess": true,
            "localGateway": true,
            "user": {"id": "local-gateway", "displayName": "Lokaler Gateway"},
            "accountUser": {"id": "acc1", "displayName": "Ali Test", "plan": "Pro"}
        });
        let mut run_frame = || {
            ctx.run(
                RawInput {
                    screen_rect: Some(r(0., 0., 1280., 800.)),
                    ..Default::default()
                },
                |ctx| {
                    let p = Palette::new(true);
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        app.workspace(ui, r(0., 40., 1280., 760.), p);
                    });
                },
            )
        };
        let _ = run_frame();
        let output = run_frame();
        let joined: String = output
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(joined.contains("Ali Test"), "Expected account displayName in sidebar, got:\n{joined}");
        assert!(!joined.contains("Lokaler Gateway"));
    }
}
