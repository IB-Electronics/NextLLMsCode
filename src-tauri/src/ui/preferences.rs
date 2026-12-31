use super::*;
use std::collections::BTreeMap;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Preferences {
    pub language: String,
    pub theme: String,
    pub accent: String,
    pub font_size: u8,
    pub snow_theme: bool,
    pub enter_to_send: bool,
    pub auto_scroll: bool,
    pub background_run: bool,
    pub default_instructions: bool,
    pub custom_instructions: String,
    pub sound_on_done: bool,
    pub permissions: BTreeMap<String, usize>,
    pub last: String,
    pub projects: BTreeMap<String, String>,
    pub titles: BTreeMap<String, String>,
    pub models: BTreeMap<String, (String, String)>,
    pub include_project_instructions: BTreeMap<String, bool>,
    pub favorites: BTreeMap<String, Vec<String>>,
    pub changes: BTreeMap<String, Vec<(usize, String, String)>>,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            language: "system".into(),
            theme: "system".into(),
            accent: "account".into(),
            font_size: 14,
            snow_theme: true,
            enter_to_send: true,
            auto_scroll: true,
            background_run: true,
            default_instructions: true,
            custom_instructions: String::new(),
            sound_on_done: false,
            include_project_instructions: Default::default(),
            favorites: Default::default(),
            permissions: Default::default(),
            last: String::new(),
            projects: Default::default(),
            titles: Default::default(),
            models: Default::default(),
            changes: Default::default(),
        }
    }
}
fn decode(bytes: &[u8]) -> Option<String> {
    match bytes.split_first()? {
        (1, raw) => Some(raw.iter().map(|b| char::from(*b)).collect()),
        (0, raw) if raw.len() % 2 == 0 => String::from_utf16(
            &raw.chunks_exact(2)
                .map(|p| u16::from_le_bytes([p[0], p[1]]))
                .collect::<Vec<_>>(),
        )
        .ok(),
        _ => None,
    }
}
// Chromium's database must never be opened for writing or locked by our app.
fn migrate(app: &AppHandle, owner: &str) -> Option<Preferences> {
    let dir = app
        .app_local_data_dir()
        .ok()?
        .join("EBWebView/Default/Local Storage/leveldb");
    let temp = tempfile::tempdir().ok()?;
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let name = entry.file_name();
        let n = name.to_str()?;
        if entry.file_type().ok()?.is_file()
            && (n == "CURRENT"
                || n.starts_with("MANIFEST-")
                || n.ends_with(".ldb")
                || n.ends_with(".log"))
        {
            fs::copy(entry.path(), temp.path().join(name)).ok()?;
        }
    }
    let mut db = rusty_leveldb::DB::open(
        temp.path(),
        rusty_leveldb::Options {
            create_if_missing: false,
            ..Default::default()
        },
    )
    .ok()?;
    let mut get = |key: &str| {
        [
            "http://tauri.localhost",
            "https://tauri.localhost",
            "tauri://localhost",
        ]
        .iter()
        .find_map(|origin| {
            let key = format!("_{origin}\0\x01{key}");
            decode(&db.get(key.as_bytes())?)
        })
    };
    let mut prefs: Preferences = get("nextllms-code:preferences")
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default();
    if let Some(features) =
        get("nextllms-code:features").and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
    {
        prefs.include_project_instructions =
            serde_json::from_value(features["includeProjectInstructions"].clone())
                .unwrap_or_default();
        prefs.favorites = serde_json::from_value(features["favorites"].clone()).unwrap_or_default();
    }
    prefs.last = get(&format!("nextllms.last-project.{owner}")).unwrap_or_default();
    if let Some(items) = get(&format!("nextllms.project-chats.{owner}"))
        .and_then(|s| serde_json::from_str::<Vec<(String, String)>>(&s).ok())
    {
        if prefs.last.is_empty() {
            prefs.last = items
                .last()
                .map(|(_, project)| project.clone())
                .unwrap_or_default();
        }
        prefs.projects = items.into_iter().collect();
    }
    if let Some(items) = get("nextllms-code:chat-titles")
        .and_then(|s| serde_json::from_str::<BTreeMap<String, String>>(&s).ok())
    {
        prefs.titles = items;
    }
    let encoded = url::form_urlencoded::byte_serialize(owner.as_bytes())
        .collect::<String>()
        .replace('+', "%20");
    let models = get(&format!("nextllms-code:chat-model-prefs:{encoded}"))
        .or_else(|| get(&format!("nextllms-code:chat-model-prefs:{owner}")))
        .and_then(|s| serde_json::from_str::<Value>(&s).ok());
    if let Some(items) = models.as_ref().and_then(Value::as_object) {
        for (key, v) in items {
            prefs.permissions.insert(
                key.clone(),
                match v["permission"].as_str() {
                    Some("ask") => 0,
                    Some("act") => 2,
                    _ => 1,
                },
            );
            prefs
                .models
                .insert(key.clone(), (string(v, "model"), string(v, "effort")));
        }
    }
    Some(prefs)
}
impl Preferences {
    fn location(app: &AppHandle, owner: &str) -> Result<(PathBuf, String), String> {
        use sha2::{Digest, Sha256};
        let scope = format!("desktop-prefs-{:x}", Sha256::digest(owner.as_bytes()));
        let path = app
            .app_local_data_dir()
            .map_err(|_| "AppData")?
            .join(format!("{scope}.dat"));
        Ok((path, scope))
    }
    pub fn load(app: &AppHandle, owner: &str) -> Result<Self, String> {
        let (path, scope) = Self::location(app, owner)?;
        match fs::read(path) {
            Ok(raw) => chat_storage::decode(&scope, raw).map(|(p, _)| p),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Ok(migrate(app, owner).unwrap_or_default())
            }
            Err(e) => Err(e.to_string()),
        }
    }
    pub fn save(&self, app: &AppHandle, owner: &str) -> Result<(), String> {
        let (path, scope) = Self::location(app, owner)?;
        fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        chat_storage::save(
            &path,
            &scope,
            &serde_json::to_vec(self).map_err(|e| e.to_string())?,
            true,
        )
    }
}
#[test]
fn legacy_strings() {
    assert_eq!(decode(&[1, 228]).as_deref(), Some("ä"));
    assert_eq!(decode(&[0, 0x13, 0x27]).as_deref(), Some("✓"));
    assert_eq!(decode(&[0, 1]), None);
}

#[test]
fn migrates_a_copy_and_scopes_settings_to_account() {
    let (app, _) = AppHandle::new(Context::default());
    let folder = app
        .app_local_data_dir()
        .unwrap()
        .join("EBWebView/Default/Local Storage/leveldb");
    fs::create_dir_all(&folder).unwrap();
    let mut db = rusty_leveldb::DB::open(&folder, Default::default()).unwrap();
    db.put(
        b"_http://tauri.localhost\0\x01nextllms-code:preferences",
        b"\x01{\"theme\":\"light\",\"fontSize\":16}",
    )
    .unwrap();
    db.put(
        b"_http://tauri.localhost\0\x01nextllms.project-chats.alice",
        b"\x01[[\"demo\",\"orbit\"]]",
    )
    .unwrap();
    db.put(b"_http://tauri.localhost\0\x01nextllms-code:features",b"\x01{\"includeProjectInstructions\":{\"orbit\":true},\"favorites\":{\"orbit\":[\"README.md\"]}}").unwrap();
    db.flush().unwrap();
    drop(db);
    let source = fs::read(folder.join("CURRENT")).unwrap();
    let mut prefs = Preferences::load(&app, "alice").unwrap();
    assert_eq!(prefs.include_project_instructions.get("orbit"), Some(&true));
    assert_eq!(prefs.favorites["orbit"][0], "README.md");
    assert_eq!(prefs.last, "orbit");
    assert_eq!(prefs.theme, "light");
    assert_eq!(prefs.font_size, 16);
    assert_eq!(prefs.projects["demo"], "orbit");
    assert_eq!(fs::read(folder.join("CURRENT")).unwrap(), source);
    prefs.custom_instructions = "private instructions".into();
    prefs.save(&app, "alice").unwrap();
    let raw = fs::read(Preferences::location(&app, "alice").unwrap().0).unwrap();
    assert!(!String::from_utf8_lossy(&raw).contains("private instructions"));
    assert_eq!(
        Preferences::load(&app, "alice")
            .unwrap()
            .custom_instructions,
        "private instructions"
    );
    assert!(Preferences::load(&app, "bob").unwrap().projects.is_empty());
}
