use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

pub(crate) const ORIGIN: &str = "https://api.nextllms.de";
const CLIENT_ID: &str = "nextllms-code";
const SCOPE: &str = "desktop-app";
static SIGN_IN_ACTIVE: AtomicBool = AtomicBool::new(false);

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    token_type: String,
    scope: String,
}

#[derive(Serialize, Deserialize)]
pub struct Session {
    pub user: serde_json::Value,
    pub models: Vec<serde_json::Value>,
    #[serde(rename = "codeAccess")]
    pub code_access: bool,
    #[serde(default, rename = "localGateway")]
    pub local_gateway: bool,
    #[serde(default, rename = "accountUser", skip_serializing_if = "Option::is_none")]
    pub account_user: Option<serde_json::Value>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayConfig {
    pub format: String,
    pub url: String,
    pub model: String,
    pub auth_method: String,
    pub auth_header_name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<String>,
    #[serde(default)]
    pub discover: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSettings {
    pub provider_preference: String,
    pub gateway: GatewaySettings,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewaySettings {
    pub format: String,
    pub url: String,
    pub model: String,
    #[serde(default)]
    pub model_id: String,
    pub auth_method: String,
    pub auth_header_name: String,
    pub has_key: bool,
}

struct SignInGuard;
impl Drop for SignInGuard {
    fn drop(&mut self) {
        SIGN_IN_ACTIVE.store(false, Ordering::Release);
    }
}

fn secret() -> Result<keyring::Entry, String> {
    keyring::Entry::new("de.nextllms.code", "nextllms.de/app")
        .map_err(|_| "Anmeldespeicher nicht verfügbar".into())
}

pub fn bearer_token() -> Result<String, String> {
    secret()?
        .get_password()
        .map_err(|_| "Nicht angemeldet".into())
}

fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(20))
        .https_only(true)
        .build()
        .map_err(|_| "Netzwerk konnte nicht initialisiert werden".into())
}

pub(crate) fn random_token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

fn callback(mut stream: TcpStream, expected_state: &str) -> Result<Option<String>, String> {
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .map_err(|_| "Anmeldung fehlgeschlagen")?;
    let mut line = String::new();
    {
        use std::io::Read;
        let mut reader = BufReader::new((&mut stream).take(8192));
        reader
            .read_line(&mut line)
            .map_err(|_| "Ungültige Anmeldeantwort")?;
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");
    let version = parts.next().unwrap_or("");
    if method != "GET"
        || !target.starts_with("/oauth/callback?")
        || !version.starts_with("HTTP/1.")
        || parts.next().is_some()
    {
        return Ok(None);
    }
    let result = parse_callback_target(target, expected_state);
    let body = "Freigabe empfangen. Bitte kehre zu NextLLMs Code zurück.";
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
        body.len(),
        body
    );
    let _ = stream.write_all(response.as_bytes());
    result
}

fn parse_callback_target(target: &str, expected_state: &str) -> Result<Option<String>, String> {
    if !target.starts_with("/oauth/callback?") {
        return Ok(None);
    }
    let url = url::Url::parse(&format!("http://127.0.0.1{target}"))
        .map_err(|_| "Ungültige Anmeldeantwort")?;
    let pairs: Vec<_> = url.query_pairs().collect();
    let state: Vec<_> = pairs.iter().filter(|(k, _)| k == "state").collect();
    let codes: Vec<_> = pairs.iter().filter(|(k, _)| k == "code").collect();
    let errors: Vec<_> = pairs.iter().filter(|(k, _)| k == "error").collect();
    if state.len() != 1
        || state[0].1 != expected_state
        || pairs.len() != 2
        || (codes.len(), errors.len()) != (1, 0) && (codes.len(), errors.len()) != (0, 1)
    {
        return Ok(None);
    }
    if !errors.is_empty() {
        return Err("Anmeldung abgebrochen".into());
    }
    Ok(Some(codes[0].1.to_string()))
}

fn session_with_token(token: &str, code: bool) -> Result<Session, String> {
    let query = if code { "?code=1" } else { "" };
    let response = client()?
        .get(format!("{ORIGIN}/api/desktop/session{query}"))
        .bearer_auth(token)
        .send()
        .map_err(|_| "NextLLMs API ist nicht erreichbar")?;
    if !response.status().is_success() {
        let status = response.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err("Nicht angemeldet".into());
        }
        return Err(format!("Sitzung konnte nicht geladen werden ({status})"));
    }
    response
        .json()
        .map_err(|_| "Ungültige Sitzungsantwort".into())
}

pub fn sign_in() -> Result<Session, String> {
    if SIGN_IN_ACTIVE
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err("Anmeldung läuft bereits".into());
    }
    let _guard = SignInGuard;
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|_| "Lokale Anmeldung konnte nicht gestartet werden")?;
    listener
        .set_nonblocking(true)
        .map_err(|_| "Lokale Anmeldung konnte nicht gestartet werden")?;
    let port = listener
        .local_addr()
        .map_err(|_| "Lokale Anmeldung konnte nicht gestartet werden")?
        .port();
    let redirect = format!("http://127.0.0.1:{port}/oauth/callback");
    let verifier = random_token();
    let state = random_token();
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let mut authorize = url::Url::parse(&format!("{ORIGIN}/oauth/authorize"))
        .map_err(|_| "Ungültige Serveradresse")?;
    authorize
        .query_pairs_mut()
        .append_pair("client_id", CLIENT_ID)
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", &redirect)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", &state)
        .append_pair("scope", SCOPE);
    webbrowser::open(authorize.as_str()).map_err(|_| "Browser konnte nicht geöffnet werden")?;
    let deadline = Instant::now() + Duration::from_secs(300);
    let poll_client = reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(3))
        .https_only(true)
        .build()
        .map_err(|_| "Netzwerk konnte nicht initialisiert werden")?;
    let mut next_poll = Instant::now();
    let code = loop {
        if Instant::now() >= deadline {
            return Err("Anmeldung abgelaufen".into());
        }
        match listener.accept() {
            Ok((stream, peer)) if peer.ip().is_loopback() => match callback(stream, &state) {
                Ok(Some(code)) => break code,
                Ok(None) => (),
                Err(error) if error == "Anmeldung abgebrochen" => return Err(error),
                Err(_) => (),
            },
            Ok(_) => (),
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100))
            }
            Err(_) => return Err("Lokale Anmeldung unterbrochen".into()),
        }
        if Instant::now() >= next_poll {
            next_poll = Instant::now() + Duration::from_secs(2);
            if let Ok(response) = poll_client
                .post(format!("{ORIGIN}/oauth/desktop/poll"))
                .form(&[
                    ("client_id", CLIENT_ID),
                    ("redirect_uri", &redirect),
                    ("state", &state),
                    ("code_verifier", &verifier),
                ])
                .send()
            {
                if response.status().is_success() {
                    if let Ok(body) = response.json::<serde_json::Value>() {
                        match body.get("status").and_then(|v| v.as_str()) {
                            Some("approved") => {
                                if let Some(code) = body.get("code").and_then(|v| v.as_str()) {
                                    break code.to_owned();
                                }
                            }
                            Some("denied") => return Err("Anmeldung abgebrochen".into()),
                            _ => (),
                        }
                    }
                }
            }
        }
    };
    let response = client()?
        .post(format!("{ORIGIN}/oauth/desktop/token"))
        .form(&[
            ("grant_type", "authorization_code"),
            ("client_id", CLIENT_ID),
            ("redirect_uri", &redirect),
            ("code", &code),
            ("code_verifier", &verifier),
        ])
        .send()
        .map_err(|_| "Anmeldung konnte nicht abgeschlossen werden")?;
    if !response.status().is_success() {
        return Err("Anmeldung wurde vom Server abgelehnt".into());
    }
    let issued: TokenResponse = response.json().map_err(|_| "Ungültige Anmeldeantwort")?;
    if issued.token_type != "Bearer" || issued.scope != SCOPE || issued.access_token.len() < 40 {
        return Err("Ungültige Anmeldeantwort".into());
    }
    let session = match session_with_token(&issued.access_token, true) {
        Ok(session) => session,
        Err(error) => {
            if let Ok(http) = client() {
                let _ = http
                    .post(format!("{ORIGIN}/api/desktop/revoke"))
                    .bearer_auth(&issued.access_token)
                    .send();
            }
            return Err(error);
        }
    };
    let saved = secret().and_then(|entry| {
        entry
            .set_password(&issued.access_token)
            .map_err(|_| "Anmeldung konnte nicht sicher gespeichert werden".to_string())
    });
    if let Err(error) = saved {
        // An issued token must not remain active when local storage fails.
        if let Ok(http) = client() {
            let _ = http
                .post(format!("{ORIGIN}/api/desktop/revoke"))
                .bearer_auth(&issued.access_token)
                .send();
        }
        return Err(error);
    }
    Ok(session)
}

pub fn use_automatic_provider() -> Result<(), String> {
    desktop_mutation(
        reqwest::Method::PUT,
        "/provider",
        Some(serde_json::json!({"providerPreference":"auto"})),
    )
}

pub fn load_session(_code: bool) -> Result<Session, String> {
    let token = secret()?.get_password().map_err(|_| "Nicht angemeldet")?;
    session_with_token(&token, true)
}

fn has_quota_values(daily: &serde_json::Value) -> bool {
    daily["creditsUnlimited"].as_bool() == Some(true)
        || (daily["creditsLimit"]
            .as_f64()
            .is_some_and(|limit| limit > 0.0)
            && (daily["creditsRemainingLive"].is_number() || daily["creditsRemaining"].is_number()))
}

pub fn load_quota(verify: bool) -> Result<serde_json::Value, String> {
    let token = bearer_token()?;
    // The lightweight desktop session can return an unverified billing snapshot.
    // The full Code session refreshes billing on the existing server.
    let session = session_with_token(&token, false)?;
    let session = if verify && !has_quota_values(&session.user["usage"]["daily"]) {
        session_with_token(&token, true)?
    } else {
        session
    };
    Ok(serde_json::json!({
        "accountId": session.user["id"],
        "workspaceHue": session.user["preferences"]["workspaceHue"],
        "daily": session.user["usage"]["daily"],
    }))
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 100
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

fn response_error(response: reqwest::blocking::Response, label: &str) -> String {
    use std::io::Read;
    let status = response.status();
    let mut bytes = Vec::new();
    if response.take(4096).read_to_end(&mut bytes).is_ok() {
        if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) {
            if let Some(detail) = value["error"].as_str().filter(|s| !s.trim().is_empty()) {
                let detail: String = detail
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(400)
                    .collect();
                return format!("{label} ({status}): {detail}");
            }
        }
    }
    format!("{label} ({status})")
}

fn desktop_request(
    method: reqwest::Method,
    path: &str,
    body: Option<serde_json::Value>,
) -> Result<serde_json::Value, String> {
    use std::io::Read;
    let token = secret()?.get_password().map_err(|_| "Nicht angemeldet")?;
    let http = client()?;
    let mut request = http
        .request(method, format!("{ORIGIN}/api/desktop{path}"))
        .bearer_auth(token);
    if let Some(body) = body {
        request = request.json(&body);
    }
    let response = request
        .send()
        .map_err(|_| "NextLLMs API ist nicht erreichbar")?;
    if !response.status().is_success() {
        return Err(response_error(response, "Anfrage fehlgeschlagen"));
    }
    let mut bytes = Vec::new();
    response
        .take(2_000_001)
        .read_to_end(&mut bytes)
        .map_err(|_| "Antwort konnte nicht gelesen werden")?;
    if bytes.len() > 2_000_000 {
        return Err("Antwort ist zu groß".into());
    }
    serde_json::from_slice(&bytes).map_err(|_| "Ungültige Serverantwort".into())
}

pub fn list_chats() -> Result<serde_json::Value, String> {
    desktop_request(reqwest::Method::GET, "/chats", None)
}

pub fn get_provider_settings() -> Result<ProviderSettings, String> {
    let value = desktop_request(reqwest::Method::GET, "/provider", None)?;
    serde_json::from_value(value).map_err(|_| "Ungültige Anbietereinstellungen".into())
}

pub fn save_provider_settings(
    config: GatewayConfig,
    provider_preference: String,
) -> Result<ProviderSettings, String> {
    if !["auto", "openrouter", "cheaperinference", "gateway"]
        .contains(&provider_preference.as_str())
        || !["openai", "anthropic"].contains(&config.format.as_str())
        || !["bearer", "x-api-key", "header"].contains(&config.auth_method.as_str())
        || config.url.len() > 2048
        || config.model.len() > 160
        || (provider_preference == "gateway"
            && (config.url.trim().is_empty() || config.model.trim().is_empty()))
        || config.auth_header_name.len() > 100
    {
        return Err("Ungültige Anbietereinstellungen".into());
    }
    if !config.url.trim().is_empty() {
        let endpoint =
            url::Url::parse(&config.url).map_err(|_| "Bitte eine gültige Gateway-URL eingeben")?;
        let host = endpoint.host_str().unwrap_or_default();
        let private_ip = host
            .parse::<std::net::IpAddr>()
            .map(|address| match address {
                std::net::IpAddr::V4(ip) => {
                    ip.is_private()
                        || ip.is_loopback()
                        || ip.is_link_local()
                        || ip.is_unspecified()
                        || ip.is_broadcast()
                        || ip.is_multicast()
                }
                std::net::IpAddr::V6(ip) => {
                    ip.is_loopback()
                        || ip.is_unspecified()
                        || ip.is_unique_local()
                        || ip.is_unicast_link_local()
                        || ip.is_multicast()
                }
            })
            .unwrap_or(false);
        if endpoint.scheme() != "https"
            || endpoint.host_str().is_none()
            || endpoint.username() != ""
            || endpoint.password().is_some()
            || host.eq_ignore_ascii_case("localhost")
            || host.ends_with(".localhost")
            || private_ip
        {
            return Err(
                "Das Gateway muss eine öffentliche HTTPS-Adresse ohne Zugangsdaten verwenden"
                    .into(),
            );
        }
    }
    if config.auth_method == "header"
        && (config.auth_header_name.is_empty()
            || !config
                .auth_header_name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-'))
    {
        return Err("Ungültiger Authentifizierungs-Headername".into());
    }
    let body = serde_json::json!({
        "providerPreference": provider_preference,
        "gateway": {
            "format": config.format,
            "url": config.url,
            "model": config.model,
            "authMethod": config.auth_method,
            "authHeaderName": config.auth_header_name
        }
    });
    desktop_mutation(reqwest::Method::PUT, "/provider", Some(body))?;
    get_provider_settings()
}

fn desktop_mutation(
    method: reqwest::Method,
    path: &str,
    body: Option<serde_json::Value>,
) -> Result<(), String> {
    let token = secret()?.get_password().map_err(|_| "Nicht angemeldet")?;
    let http = client()?;
    let mut request = http
        .request(method, format!("{ORIGIN}/api/desktop{path}"))
        .bearer_auth(token);
    if let Some(body) = body {
        request = request.json(&body);
    }
    let response = request
        .send()
        .map_err(|_| "NextLLMs API ist nicht erreichbar")?;
    if !response.status().is_success() {
        return Err(format!("Anfrage fehlgeschlagen ({})", response.status()));
    }
    Ok(())
}

pub fn save_provider_key(key: String) -> Result<ProviderSettings, String> {
    if key.trim().is_empty() || key.len() > 4096 || key.chars().any(char::is_control) {
        return Err("Bitte einen gültigen API-Schlüssel eingeben".into());
    }
    desktop_mutation(
        reqwest::Method::POST,
        "/provider/key",
        Some(serde_json::json!({ "key": key })),
    )?;
    get_provider_settings()
}

pub fn clear_provider_key() -> Result<ProviderSettings, String> {
    desktop_mutation(reqwest::Method::DELETE, "/provider/key", None)?;
    get_provider_settings()
}

pub fn context_window(model: String, chat_id: Option<String>) -> Result<serde_json::Value, String> {
    if model.is_empty() || model.len() > 200 || model.chars().any(char::is_control) {
        return Err("Ungültiges Modell".into());
    }
    if chat_id.as_ref().is_some_and(|id| !valid_id(id)) {
        return Err("Ungültiger Chat".into());
    }
    let mut params = url::form_urlencoded::Serializer::new(String::new());
    params.append_pair("model", &model);
    if let Some(id) = chat_id {
        params.append_pair("chatId", &id);
    }
    desktop_request(
        reqwest::Method::GET,
        &format!("/context-window?{}", params.finish()),
        None,
    )
}

pub fn create_chat() -> Result<serde_json::Value, String> {
    desktop_request(reqwest::Method::POST, "/chats", Some(serde_json::json!({})))
}

pub fn get_chat(id: String) -> Result<serde_json::Value, String> {
    if !valid_id(&id) {
        return Err("Ungültiger Chat".into());
    }
    desktop_request(reqwest::Method::GET, &format!("/chats/{id}"), None)
}

pub fn read_chat_workspace_file(id: String, path: String) -> Result<serde_json::Value, String> {
    if !valid_id(&id)
        || path.trim().is_empty()
        || path.len() > 240
        || path.chars().any(char::is_control)
    {
        return Err("Ungültiger Chat-Dateipfad".into());
    }
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("path", &path)
        .finish();
    desktop_request(
        reqwest::Method::GET,
        &format!("/chats/{id}/workspace/file?{query}"),
        None,
    )
}

pub fn delete_chat(id: String) -> Result<serde_json::Value, String> {
    if !valid_id(&id) {
        return Err("Ungültiger Chat".into());
    }
    desktop_request(reqwest::Method::DELETE, &format!("/chats/{id}"), None)
}

#[derive(Clone, Serialize)]
pub struct StreamChunk {
    pub stream_id: String,
    pub bytes: Vec<u8>,
}

#[allow(clippy::too_many_arguments)]
pub fn send_message(
    app: crate::host::AppHandle,
    id: String,
    stream_id: String,
    content: String,
    display_content: String,
    model: String,
    effort: String,
    attachments: Vec<String>,
    internal_continuation: bool,
    edit_message_id: Option<String>,
    provider_preference: String,
    timeout_ms: u64,
    desktop_web_search: bool,
) -> Result<(), String> {
    if !valid_id(&id)
        || !valid_id(&stream_id)
        || content.trim().is_empty()
        || content.len() > 200_000
        || display_content.len() > 100_000
        || !["auto", "low", "medium", "high", "xhigh", "max"].contains(&effort.as_str())
        || model.len() > 160
        || model.is_empty()
        || !["auto", "openrouter", "cheaperinference", "gateway"]
            .contains(&provider_preference.as_str())
        || attachments.len() > 10
        || attachments.iter().any(|id| !valid_id(id))
        || (internal_continuation && !attachments.is_empty())
    {
        return Err("Ungültige Nachricht oder Modellauswahl".into());
    }
    let token = secret()?.get_password().map_err(|_| "Nicht angemeldet")?;
    let http = reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_millis(timeout_ms.clamp(1, 11 * 60_000)))
        .https_only(true)
        .build()
        .map_err(|_| "Netzwerk konnte nicht initialisiert werden")?;
    let mut payload = serde_json::json!({
        "content": content,
        "displayContent": display_content,
        "model": model,
        "reasoningEffort": effort,
        "agentMode": "coding",
        "attachments": attachments,
        "internalContinuation": internal_continuation,
        "providerPreference": provider_preference,
        "desktopWebSearch": desktop_web_search
    });
    if let Some(edit_id) = edit_message_id {
        if internal_continuation
            || !attachments.is_empty()
            || !valid_id(&edit_id)
            || edit_id.len() > 80
        {
            return Err("Ungültige Nachrichtenbearbeitung".into());
        }
        payload["editMessageId"] = serde_json::Value::String(edit_id);
    }
    let response = http
        .post(format!("{ORIGIN}/api/desktop/chats/{id}/messages"))
        .bearer_auth(token)
        .json(&payload)
        .send()
        .map_err(|e| {
            if e.is_timeout() {
                "ZEITLIMIT"
            } else {
                "Nachricht konnte nicht gesendet werden"
            }
        })?;
    if !response.status().is_success() {
        return Err(response_error(response, "Nachricht abgelehnt"));
    }
    emit_chat_stream(app, stream_id, response)
}

pub fn resume_chat_stream(
    app: crate::host::AppHandle,
    id: String,
    stream_id: String,
) -> Result<(), String> {
    if !valid_id(&id) || !valid_id(&stream_id) {
        return Err("Ungültiger Chat".into());
    }
    let token = secret()?.get_password().map_err(|_| "Nicht angemeldet")?;
    let http = reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(600))
        .https_only(true)
        .build()
        .map_err(|_| "Netzwerk konnte nicht initialisiert werden")?;
    let response = http
        .get(format!("{ORIGIN}/api/desktop/chats/{id}/stream"))
        .bearer_auth(token)
        .send()
        .map_err(|_| "Antwort konnte nicht wieder verbunden werden")?;
    if !response.status().is_success() {
        return Err(format!("Antwort nicht verfügbar ({})", response.status()));
    }
    emit_chat_stream(app, stream_id, response)
}

fn emit_chat_stream(
    app: crate::host::AppHandle,
    stream_id: String,
    mut response: reqwest::blocking::Response,
) -> Result<(), String> {
    use std::io::Read;

    let mut buffer = [0u8; 8192];
    let mut total = 0usize;
    loop {
        let count = response.read(&mut buffer).map_err(|error| {
            if matches!(
                error.kind(),
                std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
            ) || error
                .get_ref()
                .and_then(|e| e.downcast_ref::<reqwest::Error>())
                .is_some_and(reqwest::Error::is_timeout)
            {
                "ZEITLIMIT"
            } else {
                "Verbindung während der Antwort unterbrochen"
            }
        })?;
        if count == 0 {
            break;
        }
        total += count;
        if total > 2_000_000 {
            return Err("Antwort ist zu groß".into());
        }
        app.emit(
            "desktop-stream",
            StreamChunk {
                stream_id: stream_id.clone(),
                bytes: buffer[..count].to_vec(),
            },
        )
        .map_err(|_| "Antwort konnte nicht angezeigt werden")?;
    }
    Ok(())
}

pub fn upload_files(id: &str, files: Vec<serde_json::Value>) -> Result<serde_json::Value, String> {
    if !valid_id(id) {
        return Err("Ungültiger Chat".into());
    }
    desktop_request(
        reqwest::Method::POST,
        "/files",
        Some(serde_json::json!({ "chatId": id, "files": files })),
    )
}

pub fn answer_generation_interaction(
    id: String,
    job_id: String,
    action: String,
    answer: serde_json::Value,
) -> Result<serde_json::Value, String> {
    if !valid_id(&id)
        || !valid_id(&job_id)
        || !matches!(action.as_str(), "mcp-approval" | "answer-question")
    {
        return Err("Ungültige Rückmeldung".into());
    }
    desktop_request(
        reqwest::Method::POST,
        &format!("/chats/{id}/generations/{job_id}/{action}"),
        Some(answer),
    )
}

pub fn stop_chat(id: String) -> Result<serde_json::Value, String> {
    if !valid_id(&id) {
        return Err("Ungültiger Chat".into());
    }
    desktop_request(
        reqwest::Method::POST,
        &format!("/chats/{id}/stop"),
        Some(serde_json::json!({})),
    )
}

pub fn sign_out() -> Result<(), String> {
    let entry = secret()?;
    let revoked = match entry.get_password() {
        Ok(token) => client()
            .and_then(|http| {
                http.post(format!("{ORIGIN}/api/desktop/revoke"))
                    .bearer_auth(token)
                    .send()
                    .map_err(|_| "Widerruf nicht erreichbar".into())
            })
            .map(|r| r.status().is_success() || r.status() == reqwest::StatusCode::UNAUTHORIZED)
            .unwrap_or(false),
        Err(keyring::Error::NoEntry) => true,
        Err(_) => false,
    };
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) if revoked => Ok(()),
        Ok(()) | Err(keyring::Error::NoEntry) => {
            Err("Lokal abgemeldet; Server-Widerruf fehlgeschlagen.".into())
        }
        Err(_) => Err("Anmeldung konnte nicht gelöscht werden".into()),
    }
}
