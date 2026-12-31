use base64::{engine::general_purpose::STANDARD, Engine};
use ring::digest::{Context, SHA256};
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::Deserialize;
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use windows::core::PCWSTR;
use windows::Win32::Networking::WinHttp::*;

pub const UPDATE_URL: &str = "https://api.nextllms.de/api/desktop/update";
const MAX_MANIFEST_BYTES: usize = 65_536;
const MAX_BINARY_BYTES: u64 = 200 * 1024 * 1024;

#[derive(Debug, Clone, Deserialize)]
pub struct ReleaseManifest {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default, rename = "pubDate")]
    pub pub_date: String,
    #[serde(rename = "downloadUrl")]
    pub download_url: String,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub critical: bool,
    #[serde(default)]
    pub signature: String,
}

#[derive(Debug, Clone)]
pub struct DownloadProgress {
    pub downloaded: u64,
    pub total: u64,
    pub speed_mbps: f64,
}

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn valid_version(value: &str) -> bool {
    let parts: Vec<_> = value.split('.').collect();
    parts.len() == 3
        && parts.iter().all(|part| {
            !part.is_empty() && part.len() <= 9 && part.bytes().all(|byte| byte.is_ascii_digit())
        })
}

pub fn parse_semver(v: &str) -> (u64, u64, u64) {
    let clean = v.trim().trim_start_matches(['v', 'V']);
    let mut parts = clean.split(['.', '-', '+']);
    let major = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let patch = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    (major, minor, patch)
}

pub fn is_allowed_url(raw: &str) -> bool {
    let Some(rest) = raw.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return false;
    }
    let host = if let Some((h, port)) = authority.split_once(':') {
        if port != "443" {
            return false;
        }
        h
    } else {
        authority
    };
    matches!(host, "nextllms.de" | "www.nextllms.de" | "api.nextllms.de")
}

fn split_https_url(raw: &str) -> Result<(String, String), String> {
    if !is_allowed_url(raw) {
        return Err("Ungültige oder nicht vertrauenswürdige Download-Adresse.".into());
    }
    let rest = raw.strip_prefix("https://").unwrap();
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let host = authority.split(':').next().unwrap_or(authority);
    Ok((host.to_string(), path.to_string()))
}

fn release_message(manifest: &ReleaseManifest) -> Result<Vec<u8>, String> {
    serde_json::to_vec(&(
        "nextllms-desktop-update-v1",
        &manifest.version,
        &manifest.download_url,
        &manifest.sha256,
        manifest.size,
        &manifest.notes,
        &manifest.pub_date,
        manifest.critical,
    ))
    .map_err(|_| "Update-Metadaten konnten nicht verarbeitet werden.".into())
}

pub fn verify_manifest_with_key(
    manifest: &ReleaseManifest,
    public_key: &[u8],
) -> Result<(), String> {
    if !valid_version(&manifest.version)
        || !is_allowed_url(&manifest.download_url)
        || !manifest.download_url.to_ascii_lowercase().ends_with(".exe")
        || !(1..=MAX_BINARY_BYTES).contains(&manifest.size)
        || manifest.sha256.len() != 64
        || !manifest.sha256.bytes().all(|b| b.is_ascii_hexdigit())
        || manifest.signature.len() != 88
    {
        return Err("Update-Metadaten sind ungültig oder unvollständig.".into());
    }
    let sig = STANDARD
        .decode(&manifest.signature)
        .map_err(|_| "Ungültige Update-Signatur.".to_string())?;
    UnparsedPublicKey::new(&ED25519, public_key)
        .verify(&release_message(manifest)?, &sig)
        .map_err(|_| "Digitale Signatur konnte nicht verifiziert werden.".into())
}

pub fn verify_manifest(manifest: &ReleaseManifest) -> Result<(), String> {
    let encoded = option_env!("NEXTLLMS_UPDATE_PUBLIC_KEY")
        .ok_or("Kein Signaturschlüssel im Installer eingebettet.")?;
    let pub_key = STANDARD
        .decode(encoded)
        .map_err(|_| "Eingebetteter Signaturschlüssel ist ungültig.".to_string())?;
    verify_manifest_with_key(manifest, &pub_key)
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0xf) as usize] as char);
    }
    out
}

struct WinHttpHandle(*mut core::ffi::c_void);
impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn open_https_request(url: &str, timeout_ms: i32) -> Result<(WinHttpHandle, WinHttpHandle, WinHttpHandle, u32), String> {
    let (host, path) = split_https_url(url)?;
    let agent = wide_null(concat!("NextLLMs-Code-Installer/", env!("CARGO_PKG_VERSION")));
    let host_w = wide_null(&host);
    let path_w = wide_null(&path);
    let method_w = wide_null("GET");

    unsafe {
        let session = WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            return Err("Netzwerksitzung konnte nicht gestartet werden.".into());
        }
        let session = WinHttpHandle(session);
        let _ = WinHttpSetTimeouts(session.0, 10_000, 15_000, 15_000, timeout_ms);

        let conn = WinHttpConnect(session.0, PCWSTR(host_w.as_ptr()), 443, 0);
        if conn.is_null() {
            return Err("Verbindung zu nextllms.de fehlgeschlagen.".into());
        }
        let conn = WinHttpHandle(conn);

        let req = WinHttpOpenRequest(
            conn.0,
            PCWSTR(method_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if req.is_null() {
            return Err("HTTPS-Anfrage konnte nicht erstellt werden.".into());
        }
        let req = WinHttpHandle(req);

        // Disable automatic redirects so only verified nextllms.de endpoints are hit.
        let mut disable_redirects: u32 = WINHTTP_DISABLE_REDIRECTS;
        let _ = WinHttpSetOption(
            Some(req.0),
            WINHTTP_OPTION_DISABLE_FEATURE,
            Some(std::slice::from_raw_parts(
                &mut disable_redirects as *mut u32 as *const u8,
                std::mem::size_of::<u32>(),
            )),
        );

        if WinHttpSendRequest(req.0, None, None, 0, 0, 0).is_err() {
            return Err("Update-Server ist nicht erreichbar. Prüfe deine Internetverbindung.".into());
        }
        if WinHttpReceiveResponse(req.0, std::ptr::null_mut()).is_err() {
            return Err("Keine Antwort vom Update-Server erhalten.".into());
        }

        let mut status: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        if WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut core::ffi::c_void),
            &mut status_len,
            std::ptr::null_mut(),
        )
        .is_err()
        {
            return Err("HTTP-Status konnte nicht gelesen werden.".into());
        }

        Ok((session, conn, req, status))
    }
}

pub fn fetch_manifest() -> Result<ReleaseManifest, String> {
    let (_session, _conn, req, status) = open_https_request(UPDATE_URL, 20_000)?;
    if status != 200 {
        return Err(format!("Update-Server antwortete mit HTTP {status}."));
    }
    let mut body = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let mut read: u32 = 0;
        unsafe {
            if WinHttpReadData(
                req.0,
                buf.as_mut_ptr() as *mut core::ffi::c_void,
                buf.len() as u32,
                &mut read,
            )
            .is_err()
            {
                return Err("Fehler beim Lesen der Update-Informationen.".into());
            }
        }
        if read == 0 {
            break;
        }
        if body.len().saturating_add(read as usize) > MAX_MANIFEST_BYTES {
            return Err("Update-Antwort ist unerwartet groß.".into());
        }
        body.extend_from_slice(&buf[..read as usize]);
    }
    let manifest: ReleaseManifest = serde_json::from_slice(&body)
        .map_err(|_| "Update-Metadaten sind ungültig.".to_string())?;
    verify_manifest(&manifest)?;
    Ok(manifest)
}

pub fn download_and_verify(
    manifest: &ReleaseManifest,
    dest: &Path,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(DownloadProgress),
) -> Result<String, String> {
    let (_session, _conn, req, status) = open_https_request(&manifest.download_url, 300_000)?;
    if status != 200 {
        return Err(format!("Download fehlgeschlagen (HTTP {status})."));
    }
    let mut file = File::create(dest)
        .map_err(|e| format!("Temporäre Datei konnte nicht angelegt werden: {e}"))?;
    let mut hasher = Context::new(&SHA256);
    let mut buf = vec![0u8; 64 * 1024];
    let mut downloaded: u64 = 0;
    let total = manifest.size;
    let start = Instant::now();
    let mut last_report = Instant::now();

    loop {
        if cancel.load(Ordering::Relaxed) {
            drop(file);
            let _ = std::fs::remove_file(dest);
            return Err("Download abgebrochen.".into());
        }
        let mut read: u32 = 0;
        unsafe {
            if WinHttpReadData(
                req.0,
                buf.as_mut_ptr() as *mut core::ffi::c_void,
                buf.len() as u32,
                &mut read,
            )
            .is_err()
            {
                drop(file);
                let _ = std::fs::remove_file(dest);
                return Err("Download wurde unterbrochen.".into());
            }
        }
        if read == 0 {
            break;
        }
        let n = read as usize;
        downloaded = downloaded.saturating_add(n as u64);
        if downloaded > manifest.size {
            drop(file);
            let _ = std::fs::remove_file(dest);
            return Err("Heruntergeladene Datei ist größer als angekündigt.".into());
        }
        file.write_all(&buf[..n])
            .map_err(|e| format!("Schreibfehler: {e}"))?;
        hasher.update(&buf[..n]);

        if last_report.elapsed().as_millis() >= 60 || downloaded == total {
            last_report = Instant::now();
            let elapsed = start.elapsed().as_secs_f64().max(0.05);
            let speed_mbps = (downloaded as f64 / (1024.0 * 1024.0)) / elapsed;
            on_progress(DownloadProgress {
                downloaded,
                total,
                speed_mbps,
            });
        }
    }
    file.sync_all().ok();
    drop(file);

    if downloaded != manifest.size {
        let _ = std::fs::remove_file(dest);
        return Err("Download ist unvollständig.".into());
    }
    let computed = hex_encode(hasher.finish().as_ref());
    if !computed.eq_ignore_ascii_case(manifest.sha256.trim()) {
        let _ = std::fs::remove_file(dest);
        return Err("SHA-256 Prüfsumme stimmt nicht überein.".into());
    }
    Ok(computed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    #[test]
    fn url_allowlist_and_semver() {
        assert!(is_allowed_url(
            "https://nextllms.de/downloads/NextLLMs-Code-0.5.0.exe"
        ));
        assert!(is_allowed_url(
            "https://api.nextllms.de/api/desktop/update"
        ));
        assert!(!is_allowed_url("http://nextllms.de/downloads/app.exe"));
        assert!(!is_allowed_url("https://nextllms.de@evil.com/app.exe"));
        assert!(!is_allowed_url("https://evil.com/app.exe"));
        assert!(parse_semver("0.5.0") > parse_semver("0.4.30"));
        assert!(valid_version("0.5.0"));
        assert!(!valid_version("0.5"));
    }

    #[test]
    fn signature_verification_works() {
        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let mut m = ReleaseManifest {
            version: "0.5.0".into(),
            notes: "Test".into(),
            pub_date: "2026-12-31T00:00:00Z".into(),
            download_url: "https://nextllms.de/downloads/NextLLMs-Code-0.5.0.exe".into(),
            sha256: "aa".repeat(32),
            size: 12345,
            critical: false,
            signature: String::new(),
        };
        assert!(verify_manifest_with_key(&m, pair.public_key().as_ref()).is_err());
        m.signature = STANDARD.encode(pair.sign(&release_message(&m).unwrap()).as_ref());
        assert!(verify_manifest_with_key(&m, pair.public_key().as_ref()).is_ok());
        m.version = "0.5.1".into();
        assert!(verify_manifest_with_key(&m, pair.public_key().as_ref()).is_err());
    }
}
