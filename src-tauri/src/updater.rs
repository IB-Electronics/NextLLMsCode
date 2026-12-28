use base64::{engine::general_purpose::STANDARD, Engine};
use crate::auth::ORIGIN;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use tauri::{AppHandle, Emitter};

pub const UPDATE_URL: &str = "https://api.nextllms.de/api/desktop/update";
pub const UPDATE_STREAM_URL: &str = "https://api.nextllms.de/api/desktop/update/stream";

struct StagedUpdate {
    path: tempfile::TempPath,
    sha256: String,
}

static STAGED: std::sync::Mutex<Option<StagedUpdate>> = std::sync::Mutex::new(None);

pub fn spawn_update_watcher(app: AppHandle) {
    let current_version = env!("CARGO_PKG_VERSION").to_string();
    tauri::async_runtime::spawn(async move {
        let mut last_emitted = String::new();
        let stream_client = reqwest::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .ok();

        loop {
            // 1. Immediate HTTP check on startup / reconnect
            if let Ok(info) = check_for_updates(&current_version).await {
                if info.available && info.latest_version != last_emitted {
                    last_emitted = info.latest_version.clone();
                    let _ = app.emit("update-available", &info);
                }
            }

            // 2. Live SSE stream from server for instant push without polling delay
            if let Some(client) = &stream_client {
                if let Ok(resp) = client.get(UPDATE_STREAM_URL).send().await {
                    if resp.status().is_success() {
                        let mut stream = resp.bytes_stream();
                        let mut buffer = String::new();
                        while let Some(Ok(chunk)) = stream.next().await {
                            buffer.push_str(&String::from_utf8_lossy(&chunk));
                            if buffer.len() > 65_536 { break; }
                            while let Some(pos) = buffer.find("\n\n") {
                                let frame = buffer[..pos].to_string();
                                buffer.drain(..pos + 2);
                                for line in frame.lines() {
                                    if let Some(data) = line.strip_prefix("data:") {
                                        if let Ok(manifest) = serde_json::from_str::<RemoteManifest>(data.trim()) {
                                            let available = valid_version(&manifest.version) && parse_semver(&manifest.version) > parse_semver(&current_version);
                                            if available && manifest.version != last_emitted && verify_release(&manifest).is_ok() {
                                                last_emitted = manifest.version.clone();
                                                let info = UpdateInfo {
                                                    available: true,
                                                    current_version: current_version.clone(),
                                                    latest_version: manifest.version,
                                                    notes: manifest.notes,
                                                    pub_date: manifest.pub_date,
                                                    download_url: manifest.download_url,
                                                    sha256: manifest.sha256,
                                                    size: manifest.size,
                                                    critical: manifest.critical,
                                                };
                                                let _ = app.emit("update-available", &info);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            let _ = tauri::async_runtime::spawn_blocking(|| {
                std::thread::sleep(std::time::Duration::from_secs(30));
            })
            .await;
        }
    });
}

#[derive(Debug, Clone, Deserialize)]
struct RemoteManifest {
    version: String,
    #[serde(default)]
    notes: String,
    #[serde(default, rename = "pubDate")]
    pub_date: String,
    #[serde(rename = "downloadUrl")]
    download_url: String,
    #[serde(default)]
    sha256: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    critical: bool,
    #[serde(default)]
    signature: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub available: bool,
    pub current_version: String,
    pub latest_version: String,
    pub notes: String,
    pub pub_date: String,
    pub download_url: String,
    pub sha256: String,
    pub size: u64,
    #[serde(default)]
    pub critical: bool,
}

#[derive(Debug, Clone, Serialize)]
struct UpdateProgress {
    downloaded: u64,
    total: u64,
    percent: u8,
}

fn parse_semver(v: &str) -> (u64, u64, u64) {
    let clean = v.trim().trim_start_matches(['v', 'V']);
    let mut parts = clean.split(['.', '-', '+']);
    let major = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let patch = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    (major, minor, patch)
}

fn valid_version(value: &str) -> bool {
    let parts: Vec<_> = value.split('.').collect();
    parts.len() == 3 && parts.iter().all(|part| {
        !part.is_empty() && part.len() <= 9 && part.bytes().all(|byte| byte.is_ascii_digit())
    })
}

pub fn cleanup_old_binary() {
    if let Ok(exe) = std::env::current_exe() {
        let old = PathBuf::from(format!("{}.old", exe.display()));
        if old.exists() {
            let _ = fs::remove_file(old);
        }
    }
}

pub async fn check_for_updates(current_version: &str) -> Result<UpdateInfo, String> {
    let client = reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|_| "Netzwerkfehler beim Update-Check".to_string())?;
    let resp = client
        .get(UPDATE_URL)
        .send()
        .await
        .map_err(|_| format!("Update-Server ({ORIGIN}) ist nicht erreichbar"))?;
    if !resp.status().is_success() {
        return Err(format!("Update-Check fehlgeschlagen ({})", resp.status()));
    }
    let mut stream = resp.bytes_stream();
    let mut manifest_bytes = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| "Update-Antwort wurde unterbrochen")?;
        if manifest_bytes.len().saturating_add(chunk.len()) > 65_536 {
            return Err("Update-Antwort ist zu groß".into());
        }
        manifest_bytes.extend_from_slice(&chunk);
    }
    let manifest: RemoteManifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|_| "Ungültige Update-Antwort vom Server".to_string())?;
    if !valid_version(&manifest.version) {
        return Err("Ungültige Update-Version".into());
    }

    let available = parse_semver(&manifest.version) > parse_semver(current_version);
    if available {
        verify_release(&manifest)?;
    }
    Ok(UpdateInfo {
        available,
        current_version: current_version.to_string(),
        latest_version: manifest.version,
        notes: manifest.notes,
        pub_date: manifest.pub_date,
        download_url: manifest.download_url,
        sha256: manifest.sha256,
        size: manifest.size,
        critical: manifest.critical,
    })
}

fn release_message(manifest: &RemoteManifest) -> Result<Vec<u8>, String> {
    serde_json::to_vec(&(
        "nextllms-desktop-update-v1", &manifest.version, &manifest.download_url,
        &manifest.sha256, manifest.size, &manifest.notes, &manifest.pub_date, manifest.critical,
    )).map_err(|_| "Update-Metadaten konnten nicht gelesen werden".into())
}

fn verify_release(manifest: &RemoteManifest) -> Result<(), String> {
    let encoded = option_env!("NEXTLLMS_UPDATE_PUBLIC_KEY").ok_or("Kein Update-Signaturschlüssel in dieser App-Version.")?;
    let public_key = STANDARD.decode(encoded).map_err(|_| "Ungültiger Update-Signaturschlüssel.")?;
    verify_release_with_key(manifest, &public_key)
}

fn verify_release_with_key(manifest: &RemoteManifest, public_key: &[u8]) -> Result<(), String> {
    if !valid_version(&manifest.version)
        || !is_allowed_download_url(&manifest.download_url)
        || !(1..=200 * 1024 * 1024).contains(&manifest.size)
        || manifest.sha256.len() != 64
        || !manifest.sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
        || manifest.signature.len() != 88
    {
        return Err("Update-Metadaten sind ungültig oder ohne Signatur.".into());
    }
    let signature = STANDARD.decode(&manifest.signature).map_err(|_| "Ungültige Update-Signatur.")?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, public_key)
        .verify(&release_message(manifest)?, &signature)
        .map_err(|_| "Update-Signatur konnte nicht bestätigt werden.".into())
}

fn is_allowed_download_url(raw: &str) -> bool {
    let Ok(parsed) = url::Url::parse(raw) else {
        return false;
    };
    if parsed.scheme() != "https" || !parsed.username().is_empty()
        || parsed.password().is_some() || parsed.port().is_some_and(|port| port != 443)
    {
        return false;
    }
    matches!(
        parsed.host_str().unwrap_or(""),
        "nextllms.de" | "www.nextllms.de" | "api.nextllms.de"
    )
}

pub async fn download_update_only(app: AppHandle, _requested: UpdateInfo) -> Result<String, String> {
    let info = check_for_updates(env!("CARGO_PKG_VERSION")).await?;
    if !is_allowed_download_url(&info.download_url) {
        return Err("Ungültige Download-URL für das Update.".into());
    }
    let current_exe = std::env::current_exe()
        .map_err(|_| "Aktueller App-Pfad konnte nicht ermittelt werden".to_string())?;
    let exe_dir = current_exe
        .parent()
        .ok_or_else(|| "App-Verzeichnis nicht gefunden".to_string())?;
    if !info.available || info.sha256.len() != 64 || !info.sha256.bytes().all(|b| b.is_ascii_hexdigit()) || info.size == 0 || info.size > 200 * 1024 * 1024 {
        return Err("Unvollständige Update-Informationen.".into());
    }
    let mut file = tempfile::Builder::new()
        .prefix("nextllms-update-")
        .suffix(".new")
        .tempfile_in(exe_dir)
        .map_err(|e| format!("Update kann im Programmordner nicht gespeichert werden: {e}"))?;

    let client = reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(300))
        .build()
        .map_err(|_| "Netzwerkfehler beim Download".to_string())?;
    let resp = client
        .get(&info.download_url)
        .send()
        .await
        .map_err(|_| "Download konnte nicht gestartet werden".to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Download fehlgeschlagen ({})", resp.status()));
    }

    let total = resp.content_length().unwrap_or(info.size);
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut stream = resp.bytes_stream();
    let mut last_percent: u8 = 255;

    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|_| "Download wurde unterbrochen".to_string())?;
        if downloaded.saturating_add(bytes.len() as u64) > info.size {
            return Err("Update-Datei ist größer als angekündigt.".into());
        }
        file.write_all(&bytes)
            .map_err(|_| "Fehler beim Schreiben des Updates".to_string())?;
        hasher.update(&bytes);
        downloaded += bytes.len() as u64;
        let percent = if total > 0 {
            ((downloaded as f64 / total as f64) * 100.0).min(100.0) as u8
        } else {
            0
        };
        if percent != last_percent {
            last_percent = percent;
            let _ = app.emit("update-progress", UpdateProgress { downloaded, total, percent });
        }
    }
    file.flush().map_err(|_| "Fehler beim Abschließen der Update-Datei".to_string())?;
    file.as_file().sync_all().map_err(|e| e.to_string())?;
    let computed = format!("{:x}", hasher.finalize());
    if downloaded != info.size || !computed.eq_ignore_ascii_case(info.sha256.trim()) {
        return Err("Größe oder Prüfsumme des Updates stimmt nicht überein.".into());
    }
    let path = file.into_temp_path();
    let name = path.to_string_lossy().into_owned();
    *STAGED.lock().map_err(|_| "Update-Speicher gesperrt")? = Some(StagedUpdate { path, sha256: computed });
    Ok(name)
}

pub fn apply_downloaded_update(app: AppHandle, new_path: String) -> Result<(), String> {
    let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut slot = STAGED.lock().map_err(|_| "Update-Speicher gesperrt")?;
    let update = slot.as_ref().filter(|item| item.path.to_string_lossy() == new_path)
        .ok_or("Bitte lade das Update erneut herunter.")?;

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let shell = PathBuf::from(std::env::var_os("SystemRoot").ok_or("Windows-Ordner fehlt")?)
            .join("System32/WindowsPowerShell/v1.0/powershell.exe");
        let hash = update.sha256.clone();
        let path = slot.take().unwrap().path.keep().map_err(|e| e.to_string())?;
        if let Err(error) = std::process::Command::new(shell)
            .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", include_str!("install-update.ps1")])
            .env("NL_UPDATE_PID", std::process::id().to_string())
            .env("NL_UPDATE_SRC", &path)
            .env("NL_UPDATE_DST", &current_exe)
            .env("NL_UPDATE_HASH", hash)
            .creation_flags(0x0800_0000)
            .spawn()
        {
            let _ = fs::remove_file(path);
            return Err(format!("Update-Helfer konnte nicht gestartet werden: {error}"));
        }
    }
    #[cfg(not(windows))]
    {
        fs::rename(&update.path, &current_exe).map_err(|e| e.to_string())?;
        std::process::Command::new(&current_exe).spawn().map_err(|e| e.to_string())?;
        slot.take();
    }
    drop(slot);
    app.exit(0);
    Ok(())
}

pub async fn download_and_install_update(app: AppHandle, info: UpdateInfo) -> Result<(), String> {
    let path = download_update_only(app.clone(), info).await?;
    apply_downloaded_update(app, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    #[test]
    fn release_signature_binds_all_fields_and_rejects_unsigned_manifests() {
        let random = ring::rand::SystemRandom::new();
        let private = Ed25519KeyPair::generate_pkcs8(&random).unwrap();
        let key = Ed25519KeyPair::from_pkcs8(private.as_ref()).unwrap();
        let mut manifest = RemoteManifest {
            version: "0.4.21".into(),
            notes: "Sicherheitsupdate".into(),
            pub_date: "2026-12-27T23:00:00Z".into(),
            download_url: "https://nextllms.de/downloads/NextLLMs-Code-0.4.21.exe".into(),
            sha256: "ab".repeat(32),
            size: 1024,
            critical: false,
            signature: String::new(),
        };
        let public = key.public_key().as_ref();
        assert!(verify_release_with_key(&manifest, public).is_err());
        assert_eq!(String::from_utf8(release_message(&manifest).unwrap()).unwrap(), format!(
            r#"["nextllms-desktop-update-v1","0.4.21","https://nextllms.de/downloads/NextLLMs-Code-0.4.21.exe","{}",1024,"Sicherheitsupdate","2026-12-27T23:00:00Z",false]"#,
            "ab".repeat(32),
        ));
        manifest.signature = STANDARD.encode(key.sign(&release_message(&manifest).unwrap()).as_ref());
        assert!(verify_release_with_key(&manifest, public).is_ok());
        let mut changed = manifest.clone();
        changed.version = "0.4.22".into();
        assert!(verify_release_with_key(&changed, public).is_err());
        changed = manifest.clone();
        changed.sha256 = "cd".repeat(32);
        assert!(verify_release_with_key(&changed, public).is_err());
        changed = manifest.clone();
        changed.notes.clear();
        assert!(verify_release_with_key(&changed, public).is_err());
        assert!(verify_release_with_key(&manifest, &[0; 32]).is_err());
    }

    #[test]
    fn download_urls_require_the_expected_https_origin() {
        assert!(is_allowed_download_url("https://nextllms.de/downloads/NextLLMs-Code.exe"));
        assert!(!is_allowed_download_url("https://nextllms.de@attacker.invalid/file"));
        assert!(!is_allowed_download_url("https://user@nextllms.de/file"));
        assert!(!is_allowed_download_url("https://nextllms.de:8443/file"));
        assert!(!is_allowed_download_url("http://nextllms.de/file"));
    }

    #[test]
    fn versions_contain_only_three_numeric_components() {
        assert!(valid_version("0.4.10"));
        assert!(!valid_version("0.4.10<img>"));
        assert!(!valid_version("0.4.10.1"));
        assert!(!valid_version("0..10"));
    }
}
