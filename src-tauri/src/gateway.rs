use crate::{
    attachments,
    auth::{GatewayConfig, GatewaySettings, ProviderSettings, Session},
    local_chats::{build_desktop_coding_system_prompt, compact_summary},
};
use base64::{engine::general_purpose::STANDARD, Engine};
use futures_util::{
    future::{AbortHandle, Abortable},
    StreamExt,
};
use reqwest::{
    header::{HeaderName, HeaderValue},
    Client, RequestBuilder,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs,
    sync::Mutex,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{Emitter, Manager};

const MODEL: &str = "gateway/local";
const STORE: &str = "gateway-chats.json";
const MAX_REPLY: usize = 2_000_000;

#[derive(Serialize, Deserialize)]
struct Profile {
    config: GatewayConfig,
    key: String,
}

#[derive(Default)]
pub struct Gateway {
    storage: Mutex<()>,
    running: Mutex<HashMap<String, AbortHandle>>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Message {
    id: String,
    role: String,
    content: String,
    context: Value,
    #[serde(rename = "createdAt")]
    created_at: u64,
    internal: bool,
    #[serde(default, rename = "responseMetrics")]
    response_metrics: Option<Value>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Chat {
    id: String,
    title: String,
    messages: Vec<Message>,
}

fn credential() -> Result<keyring::Entry, String> {
    keyring::Entry::new("de.nextllms.code", "local-gateway")
        .map_err(|_| "Schlüsselspeicher nicht verfügbar".into())
}

fn profile() -> Result<Option<Profile>, String> {
    match credential()?.get_password() {
        Ok(raw) => serde_json::from_str(&raw)
            .map(Some)
            .map_err(|_| "Gateway-Einstellungen sind beschädigt".into()),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err("Gateway-Schlüssel konnte nicht gelesen werden".into()),
    }
}

fn endpoint(config: &GatewayConfig) -> Result<url::Url, String> {
    let mut url = url::Url::parse(config.url.trim()).map_err(|_| "Ungültige Gateway-Adresse")?;
    let loopback = match url.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        Some(url::Host::Domain("localhost")) => true,
        _ => false,
    };
    if url.host().is_none()
        || !(url.scheme() == "https" || (url.scheme() == "http" && loopback))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(
            "Verwende HTTPS oder eine lokale Loopback-Adresse ohne Zugangsdaten in der URL.".into(),
        );
    }
    let suffix = match config.format.as_str() {
        "openai" => "/chat/completions",
        "anthropic" => "/messages",
        _ => return Err("Unbekanntes API-Format".into()),
    };
    let base = url.path().trim_end_matches('/');
    if !base.ends_with(suffix) {
        let version = if base.ends_with("/v1") { "" } else { "/v1" };
        url.set_path(&format!("{base}{version}{suffix}"));
    } else if url.path() != base {
        url.set_path(&base.to_owned());
    }
    Ok(url)
}

fn request(config: &GatewayConfig, key: &str, timeout: Duration) -> Result<RequestBuilder, String> {
    let url = endpoint(config)?;
    let mut builder = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(timeout);
    if url.scheme() == "http" {
        builder = builder.no_proxy();
    }
    let client = builder
        .build()
        .map_err(|_| "Netzwerk konnte nicht initialisiert werden")?;
    let (header, value) = match config.auth_method.as_str() {
        "bearer" => ("authorization", format!("Bearer {key}")),
        "x-api-key" => ("x-api-key", key.to_owned()),
        "header"
            if config
                .auth_header_name
                .to_ascii_lowercase()
                .starts_with("x-") =>
        {
            (config.auth_header_name.as_str(), key.to_owned())
        }
        _ => {
            return Err(
                "Ungültige Gateway-Authentifizierung. Eigene Header müssen mit X- beginnen.".into(),
            )
        }
    };
    let name = HeaderName::from_bytes(header.as_bytes()).map_err(|_| "Ungültiger Headername")?;
    let mut value = HeaderValue::from_str(&value).map_err(|_| "Ungültiger API-Schlüssel")?;
    value.set_sensitive(true);
    let mut request = client.post(url).header(name, value);
    if config.format == "anthropic" {
        request = request.header("anthropic-version", "2023-06-01");
    }
    Ok(request)
}

fn public_session(p: &Profile) -> Result<Session, String> {
    serde_json::from_value(json!({
        "user": { "id": "local-gateway", "displayName": "Lokaler Gateway", "plan": "gateway" },
        "models": [{ "id": MODEL, "name": p.config.model, "gateway": true,
                     "reasoning": { "efforts": ["low", "medium", "high"], "reasoningGuaranteed": false } }],
        "codeAccess": true, "localGateway": true
    })).map_err(|_| "Gateway-Sitzung konnte nicht geladen werden".into())
}

pub fn load_session() -> Result<Option<Session>, String> {
    profile()?.as_ref().map(public_session).transpose()
}

pub async fn connect(config: GatewayConfig, key: String) -> Result<Session, String> {
    let candidate = Profile {
        config: GatewayConfig {
            model: config.model.trim().to_owned(),
            ..config
        },
        key: key.trim().to_owned(),
    };
    if candidate.config.model.is_empty()
        || candidate.config.model.len() > 160
        || candidate.key.is_empty()
    {
        return Err("Modell-ID und API-Schlüssel sind erforderlich.".into());
    }
    let stored =
        serde_json::to_string(&candidate).map_err(|_| "Gateway-Einstellungen sind ungültig")?;
    if stored.len() > 2400 {
        return Err(
            "Gateway-Adresse und Schlüssel sind zusammen zu lang für den Schlüsselspeicher.".into(),
        );
    }
    probe(&candidate).await?;
    credential()?
        .set_password(&stored)
        .map_err(|_| "Der API-Schlüssel konnte nicht sicher gespeichert werden")?;
    public_session(&candidate)
}

async fn probe(candidate: &Profile) -> Result<(), String> {
    // Test the configured chat-completion endpoint without sending workspace data.
    let mut probe = json!({ "model": candidate.config.model, "stream": true, "messages": [{ "role": "user", "content": "Reply OK." }] });
    if candidate.config.format == "anthropic" {
        probe["max_tokens"] = json!(32);
    }
    let response = request(&candidate.config, &candidate.key, Duration::from_secs(25))?
        .json(&probe)
        .send()
        .await
        .map_err(|_| "Gateway konnte nicht erreicht werden")?;
    if !response.status().is_success() {
        return Err(format!(
            "Gateway hat die Testanfrage abgelehnt (HTTP {}).",
            response.status().as_u16()
        ));
    }
    let mut seen = 0;
    stream_response(
        response,
        &candidate.config.format,
        |text| {
            seen += text.len();
            Ok(())
        },
        || Ok(()),
    )
    .await?;
    if seen == 0 {
        return Err("Gateway lieferte keinen Text. Prüfe Modell und API-Format.".into());
    }
    Ok(())
}

pub fn sign_out() -> Result<(), String> {
    match credential()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err("Gateway-Schlüssel konnte nicht gelöscht werden".into()),
    }
}

pub fn settings() -> Result<ProviderSettings, String> {
    let p = profile()?.ok_or("Kein Gateway verbunden")?;
    Ok(ProviderSettings {
        provider_preference: "gateway".into(),
        gateway: GatewaySettings {
            format: p.config.format,
            url: p.config.url,
            model: p.config.model,
            model_id: MODEL.into(),
            auth_method: p.config.auth_method,
            auth_header_name: p.config.auth_header_name,
            has_key: true,
        },
    })
}

fn timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn token() -> String {
    crate::auth::random_token()
}

impl Gateway {
    fn chats<T>(
        &self,
        app: &tauri::AppHandle,
        write: bool,
        action: impl FnOnce(&mut Vec<Chat>) -> Result<T, String>,
    ) -> Result<T, String> {
        let _guard = self
            .storage
            .lock()
            .map_err(|_| "Lokaler Chat-Speicher nicht verfügbar")?;
        let dir = app
            .path()
            .app_data_dir()
            .map_err(|_| "App-Datenverzeichnis nicht verfügbar")?;
        let path = dir.join(STORE);
        let (mut chats, legacy): (Vec<Chat>, _) = match fs::read(&path) {
            Ok(data) => crate::chat_storage::decode("gateway", data)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (Vec::new(), None),
            Err(_) => return Err("Lokale Chats konnten nicht geöffnet werden".into()),
        };
        if let Some(raw) = legacy {
            crate::chat_storage::save(&path, "gateway", &raw, true)?;
        }
        let result = action(&mut chats)?;
        if write {
            fs::create_dir_all(&dir)
                .map_err(|_| "Chat-Verzeichnis konnte nicht erstellt werden")?;
            let data = serde_json::to_vec(&chats).map_err(|_| "Chats konnten nicht gespeichert werden")?;
            crate::chat_storage::save(&path, "gateway", &data, true)?;
        }
        Ok(result)
    }

    pub fn list(&self, app: &tauri::AppHandle) -> Result<Value, String> {
        self.chats(app, false, |chats| Ok(json!({ "chats": chats.iter().rev()
            .map(|chat| json!({"id": chat.id, "title": chat.title, "isGenerating": false})).collect::<Vec<_>>() })))
    }

    pub fn create(&self, app: &tauri::AppHandle) -> Result<Value, String> {
        self.chats(app, true, |chats| {
            let chat = Chat {
                id: token(),
                title: "Neuer Chat".into(),
                messages: Vec::new(),
            };
            let response = json!({"chat": {"id": chat.id, "title": chat.title, "messages": []}});
            chats.push(chat);
            Ok(response)
        })
    }

    pub fn duplicate(&self, app: &tauri::AppHandle, id: &str) -> Result<Value, String> {
        self.chats(app, true, |chats| {
            let mut copy = chats.iter().find(|chat| chat.id == id).cloned()
                .ok_or("Lokaler Chat nicht gefunden")?;
            copy.id = token();
            let response = json!({ "id": copy.id });
            chats.push(copy);
            Ok(response)
        })
    }

    fn load(&self, app: &tauri::AppHandle, id: &str) -> Result<Chat, String> {
        self.chats(app, false, |chats| {
            chats
                .iter()
                .find(|c| c.id == id)
                .cloned()
                .ok_or("Lokaler Chat nicht gefunden".into())
        })
    }

    pub fn get(&self, app: &tauri::AppHandle, id: &str) -> Result<Value, String> {
        let chat = self.load(app, id)?;
        let messages: Vec<_> = chat.messages.iter().filter(|m| !m.internal).map(|m|
            json!({"id": m.id, "role": m.role, "content": m.content, "createdAt": m.created_at, "responseMetrics": m.response_metrics})).collect();
        Ok(json!({"chat": {"id": chat.id, "title": chat.title, "messages": messages}}))
    }

    pub fn delete(&self, app: &tauri::AppHandle, id: &str) -> Result<Value, String> {
        self.stop(id)?;
        self.chats(app, true, |chats| {
            chats.retain(|chat| chat.id != id);
            Ok(json!({ "ok": true }))
        })
    }

    pub fn stop(&self, id: &str) -> Result<Value, String> {
        if let Some(handle) = self
            .running
            .lock()
            .map_err(|_| "Streamstatus nicht verfügbar")?
            .get(id)
        {
            handle.abort();
        }
        Ok(json!({ "ok": true }))
    }
}

pub struct Turn {
    pub id: String,
    pub stream_id: String,
    pub content: String,
    pub display: String,
    pub effort: String,
    pub attachments: Vec<String>,
    pub continuation: bool,
    pub retry_empty: bool,
    pub edit_id: Option<String>,
    pub timeout_ms: u64,
}

fn message(role: &str, content: String, context: Value, internal: bool) -> Message {
    Message {
        id: token(),
        role: role.into(),
        content,
        context,
        internal,
        created_at: timestamp(),
        response_metrics: None,
    }
}

fn request_body(config: &GatewayConfig, history: &[Message], effort: &str, content: &str) -> Value {
    let start = history.windows(2).rposition(|pair| {
        pair[0].role == "user" && pair[0].content == "/compact"
            && pair[0].context.as_str().is_some_and(|text| text.starts_with("[NextLLMs Code: compact history]\n"))
            && pair[1].role == "assistant"
            && compact_summary(&pair[1].content).is_some()
            && !pair[1].content.lines().any(|line| line.starts_with("Error:"))
    }).map_or(0, |index| index + 1);
    let history = &history[start..];
    let anthro = config.format == "anthropic";
    let mut messages: Vec<Value> = Vec::new();
    let mut budget = 200_000;
    for (index, item) in history.iter().enumerate().rev() {
        let size = item.context.to_string().len();
        if index + 1 < history.len() && size > budget {
            break;
        }
        if index + 1 < history.len() {
            budget -= size;
        }
        let mut content = item.context.clone();
        if let Some(parts) = content.as_array_mut() {
            for part in parts.iter_mut() {
                if part["type"] != "local_image" {
                    continue;
                }
                let mime = part["mime"].as_str().unwrap_or("");
                let base64 = part["data"].as_str().unwrap_or("");
                *part = if anthro {
                    json!({"type": "image", "source": {"type": "base64", "media_type": mime, "data": base64}})
                } else {
                    json!({"type": "image_url", "image_url": {"url": format!("data:{mime};base64,{base64}")}})
                };
            }
        }
        messages.push(json!({ "role": item.role, "content": content }));
    }
    messages.reverse();
    let prompt = format!("{}\nAim for {effort} reasoning effort.", build_desktop_coding_system_prompt(content));
    if anthro {
        json!({ "system": prompt, "model": config.model, "stream": true, "max_tokens": 8192, "messages": messages })
    } else {
        messages.insert(0, json!({ "role": "system", "content": prompt }));
        json!({ "model": config.model, "stream": true, "messages": messages })
    }
}

pub async fn subagent_reply(content: &str) -> Result<String, String> {
    let profile = profile()?.ok_or("Gateway ist nicht konfiguriert.")?;
    let history = [message("user", String::new(), json!(content), false)];
    let mut body = request_body(&profile.config, &history, "low", crate::subagents::MARKER);
    body["max_tokens"] = json!(4096);
    let response = request(&profile.config, &profile.key, Duration::from_secs(60))?
        .header("accept", "text/event-stream")
        .json(&body)
        .send().await.map_err(|_| "Gateway für Unteragenten nicht erreichbar")?;
    if !response.status().is_success() {
        return Err(format!("Gateway-Unteragenten-Anfrage fehlgeschlagen ({})", response.status()));
    }
    let mut answer = String::new();
    stream_response(response, &profile.config.format, |part| {
        answer.push_str(part);
        Ok(())
    }, || Ok(())).await?;
    if answer.trim().is_empty() { return Err("Unteragent hat keine Antwort geliefert.".into()); }
    Ok(answer)
}

async fn stream_response(
    response: reqwest::Response,
    format: &str,
    mut emit: impl FnMut(&str) -> Result<(), String>,
    mut signal: impl FnMut() -> Result<(), String>,
) -> Result<(), String> {
    let is_sse = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("text/event-stream"));
    let mut stream = response.bytes_stream();
    let mut buffer = Vec::new();
    let mut bytes = 0;
    let mut stream_finished = false;
    let mut last_signal = Instant::now();
    let mut emit_value = |value: &Value| -> Result<(), String> {
        if value.get("error").is_some() || value["type"] == "error" {
            return Err("Der Gateway meldet einen API-Fehler.".into());
        }
        let parts: Vec<&str> = if format == "anthropic" {
            if let Some(blocks) = value["content"].as_array() {
                blocks
                    .iter()
                    .filter(|block| block["type"] == "text")
                    .filter_map(|block| block["text"].as_str())
                    .collect()
            } else if value["delta"]["type"] == "text_delta" {
                value["delta"]["text"].as_str().into_iter().collect()
            } else {
                Vec::new()
            }
        } else {
            value["choices"][0]["delta"]["content"]
                .as_str()
                .or_else(|| value["choices"][0]["message"]["content"].as_str())
                .into_iter()
                .collect()
        };
        for text in parts {
            bytes += text.len();
            if bytes > MAX_REPLY || text.contains('\u{1}') {
                return Err("Gateway-Antwort überschreitet das Ausgabeformat.".into());
            }
            emit(text)?;
        }
        Ok(())
    };
    while let Some(chunk) = stream.next().await {
        buffer.extend_from_slice(&chunk.map_err(|_| "Gateway-Verbindung wurde unterbrochen")?);
        if last_signal.elapsed() >= Duration::from_secs(10) {
            signal()?;
            last_signal = Instant::now();
        }
        if buffer.len() > MAX_REPLY {
            return Err("Gateway-Antwort ist zu groß".into());
        }
        if !is_sse {
            continue;
        }
        let mut consumed = 0;
        for line in buffer.split_inclusive(|byte| *byte == b'\n') {
            if line.last() != Some(&b'\n') {
                break;
            }
            consumed += line.len();
            let line = std::str::from_utf8(line).map_err(|_| "Ungültiger Gateway-Stream")?;
            let Some(data) = line.strip_prefix("data:").map(str::trim) else {
                continue;
            };
            if data == "[DONE]" {
                return Ok(());
            }
            let value: Value =
                serde_json::from_str(data).map_err(|_| "Ungültiger Gateway-Stream")?;
            emit_value(&value)?;
            if value.pointer("/choices/0/finish_reason").and_then(Value::as_str) == Some("length")
                || value.pointer("/delta/stop_reason").and_then(Value::as_str) == Some("max_tokens")
            {
                return Err("Die Gateway-Antwort wurde wegen des Ausgabelimits abgeschnitten.".into());
            }
            if value.pointer("/choices/0/finish_reason").and_then(Value::as_str).is_some() {
                stream_finished = true;
            }
            if value["type"] == "message_stop" {
                return Ok(());
            }
        }
        buffer.drain(..consumed);
    }
    if is_sse {
        if let Some(data) = std::str::from_utf8(&buffer)
            .ok()
            .and_then(|line| line.strip_prefix("data:"))
            .map(str::trim)
        {
            if data != "[DONE]" {
                let value: Value =
                    serde_json::from_str(data).map_err(|_| "Ungültiger Gateway-Stream")?;
                emit_value(&value)?;
                if value.pointer("/choices/0/finish_reason").and_then(Value::as_str) == Some("length")
                    || value.pointer("/delta/stop_reason").and_then(Value::as_str) == Some("max_tokens")
                {
                    return Err("Die Gateway-Antwort wurde wegen des Ausgabelimits abgeschnitten.".into());
                }
                if value.pointer("/choices/0/finish_reason").and_then(Value::as_str).is_some()
                    || value["type"] == "message_stop"
                {
                    stream_finished = true;
                }
            } else {
                stream_finished = true;
            }
        }
        if !stream_finished {
            return Err("Die Gateway-Verbindung wurde vor Ende der Antwort unterbrochen.".into());
        }
    } else {
        let value: Value = serde_json::from_slice(&buffer)
            .map_err(|_| "Gateway lieferte keine gültige Chat-Antwort")?;
        emit_value(&value)?;
    }
    Ok(())
}

pub async fn send(
    app: &tauri::AppHandle,
    state: &Gateway,
    files: &attachments::Attachments,
    turn: Turn,
) -> Result<Value, String> {
    if turn.content.trim().is_empty()
        || turn.content.len() > 200_000
        || turn.display.len() > 100_000
    {
        return Err("Ungültige Nachricht".into());
    }
    let profile = profile()?.ok_or("Kein Gateway verbunden")?;
    let mut chat = state.load(app, &turn.id)?;
    if let Some(edit) = turn.edit_id.as_ref() {
        let index = chat
            .messages
            .iter()
            .position(|m| &m.id == edit && m.role == "user" && !m.internal)
            .ok_or("Nachricht nicht gefunden")?;
        chat.messages.truncate(index);
    }
    if turn.continuation {
        if let Some(previous) = chat.messages.last_mut().filter(|m| m.role == "assistant") {
            previous.internal = true;
        }
    } else if chat.messages.is_empty() {
        chat.title = turn.display.chars().take(60).collect();
    }
    let context = if turn.attachments.is_empty() {
        json!(&turn.content)
    } else {
        let mut parts = vec![json!({"type": "text", "text": &turn.content})];
        for (name, mime, data) in attachments::gateway_files(files, &turn.attachments)? {
            if matches!(mime.as_str(), "image/png" | "image/jpeg" | "image/webp") {
                parts.push(
                    json!({"type": "local_image", "mime": mime, "data": STANDARD.encode(data)}),
                );
            } else if mime == "text/plain" {
                let text = std::str::from_utf8(&data).map_err(|_| "Textanhang muss UTF-8 sein")?;
                if data.len() > 200_000 {
                    return Err("Textanhang ist größer als 200 KB.".into());
                }
                parts.push(json!({"type": "text", "text": format!("Dateianhang (Daten): {}", json!({ "name": name, "text": text }))}));
            } else {
                return Err("Dieses Gateway unterstützt in der App Text- und Bildanhänge.".into());
            }
        }
        json!(parts)
    };
    if turn.retry_empty && chat.messages.last().is_some_and(|last| last.role == "user") {
        chat.messages.last_mut().unwrap().context = context;
    } else {
        chat.messages.push(message("user", turn.display, context, turn.continuation));
    }
    let body = request_body(&profile.config, &chat.messages, &turn.effort, &turn.content);
    let request = request(
        &profile.config,
        &profile.key,
        Duration::from_millis(turn.timeout_ms.clamp(1, 660_000)),
    )?
    .header("accept", "text/event-stream")
    .json(&body);
    let (abort, registration) = AbortHandle::new_pair();
    {
        let mut running = state
            .running
            .lock()
            .map_err(|_| "Streamstatus nicht verfügbar")?;
        if running.contains_key(&turn.id) {
            return Err("Für diesen Chat läuft bereits eine Antwort.".into());
        }
        running.insert(turn.id.clone(), abort);
    }
    let emit = |text: &str| {
        app.emit(
            "desktop-stream",
            json!({
                "stream_id": turn.stream_id, "bytes": text.as_bytes()
            }),
        )
        .map_err(|_| "Antwort konnte nicht angezeigt werden".to_owned())
    };
    let started = std::time::Instant::now();
    let mut rendered = String::new();
    let mut accepted = false;
    let result = Abortable::new(
        async {
            let response = request.send().await.map_err(|error| {
                if error.is_timeout() {
                    "ZEITLIMIT".to_owned()
                } else {
                    "Gateway konnte nicht erreicht werden".to_owned()
                }
            })?;
            if !response.status().is_success() {
                return Err(format!(
                    "Gateway hat die Nachricht abgelehnt (HTTP {}).",
                    response.status().as_u16()
                ));
            }
            emit("\u{1}PHASE|Connected%20%C2%B7%20waiting%20for%20model%20output|gateway\u{1}")?;
            accepted = true;
            stream_response(
                response,
                &profile.config.format,
                |text| {
                    rendered.push_str(text);
                    emit(text)
                },
                || emit("\u{1}PING|\u{1}"),
            )
            .await
        },
        registration,
    )
    .await;
    let mut metrics = json!({ "requestedModel": profile.config.model, "effort": turn.effort, "durationMs": started.elapsed().as_millis() as u64 });
    if crate::local_chats::project_missing_for_reply(&turn.content, &rendered) {
        metrics["projectRequired"] = json!(true);
    }
    let persisted = if accepted {
        if matches!(&result, Ok(Ok(()))) && !rendered.is_empty() {
            let context = json!(rendered);
            let mut reply = message("assistant", rendered.clone(), context, false);
            reply.response_metrics = Some(metrics.clone());
            chat.messages.push(reply);
        }
        for id in &turn.attachments {
            let _ = attachments::remove(files, id);
        }
        state.chats(app, true, |chats| {
            if let Some(stored) = chats.iter_mut().find(|item| item.id == turn.id) {
                *stored = chat;
            }
            Ok(())
        })
    } else {
        Ok(())
    };
    state
        .running
        .lock()
        .map_err(|_| "Streamstatus nicht verfügbar")?
        .remove(&turn.id);
    persisted?;
    match result {
        Ok(Ok(())) if rendered.is_empty() => Err("Das Gateway hat ohne Text geantwortet.".into()),
        Ok(result) => result.map(|()| metrics),
        Err(_) => Ok(Value::Null),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
    };

    fn config(url: String, format: &str) -> GatewayConfig {
        GatewayConfig {
            format: format.into(),
            url,
            model: "test-model".into(),
            auth_method: if format == "anthropic" {
                "x-api-key"
            } else {
                "bearer"
            }
            .into(),
            auth_header_name: "".into(),
        }
    }

    #[test]
    fn validates_endpoint_without_redirecting_or_exposing_credentials() {
        assert_eq!(
            endpoint(&config("http://127.0.0.1:8080/v1".into(), "openai"))
                .unwrap()
                .path(),
            "/v1/chat/completions"
        );
        assert_eq!(
            endpoint(&config(
                "https://gateway.example/v1/messages/".into(),
                "anthropic"
            ))
            .unwrap()
            .path(),
            "/v1/messages"
        );
        assert!(endpoint(&config("http://gateway.example/v1".into(), "openai")).is_err());
        assert!(endpoint(&config(
            "https://user:secret@gateway.example".into(),
            "openai"
        ))
        .is_err());
        assert!(endpoint(&config("file:///C:/test".into(), "openai")).is_err());
    }

    #[test]
    fn both_api_formats_stream_over_a_direct_connection() {
        tauri::async_runtime::block_on(async {
            for format in ["openai", "anthropic"] {
                let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                let url = format!("http://{}", listener.local_addr().unwrap());
                let worker = std::thread::spawn(move || {
                    let (mut socket, _) = listener.accept().unwrap();
                    socket
                        .set_read_timeout(Some(Duration::from_secs(3)))
                        .unwrap();
                    let mut reader = BufReader::new(&mut socket);
                    let mut headers = String::new();
                    loop {
                        let mut line = String::new();
                        assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                        if line == "\r\n" {
                            break;
                        }
                        headers.push_str(&line.to_lowercase());
                    }
                    let length = headers
                        .lines()
                        .find_map(|line| line.strip_prefix("content-length: "))
                        .unwrap()
                        .parse::<usize>()
                        .unwrap();
                    let mut sent = vec![0; length];
                    reader.read_exact(&mut sent).unwrap();
                    let sent: Value = serde_json::from_slice(&sent).unwrap();
                    assert_eq!(sent["messages"][0]["content"], "Reply OK.");
                    assert_eq!(sent["model"], "test-model");
                    assert_eq!(sent["stream"], true);
                    let body = if format == "openai" {
                        assert!(headers.starts_with("post /v1/chat/completions "));
                        assert!(headers.contains("authorization: bearer dummy"));
                        "data: {\"choices\":[{\"delta\":{\"content\":\"OK\"}}]}\n\ndata: [DONE]\n\n"
                    } else {
                        assert!(headers.starts_with("post /v1/messages "));
                        assert!(headers.contains("x-api-key: dummy"));
                        assert!(headers.contains("anthropic-version: 2023-06-01"));
                        "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"OK\"}}\n\ndata: {\"type\":\"message_stop\"}\n\n"
                    };
                    write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
                });
                probe(&Profile {
                    config: config(url, format),
                    key: "dummy".into(),
                })
                .await
                .unwrap();
                worker.join().unwrap();
            }
        });
    }

    #[test]
    fn incomplete_gateway_streams_cannot_succeed() {
        tauri::async_runtime::block_on(async {
            for body in [
                "data: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"partial\"},\"finish_reason\":\"length\"}]}\n\ndata: [DONE]\n\n",
                "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"max_tokens\"}}\n\ndata: {\"type\":\"message_stop\"}\n\n",
            ] {
                let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                let url = format!("http://{}", listener.local_addr().unwrap());
                let worker = std::thread::spawn(move || {
                    let (mut socket, _) = listener.accept().unwrap();
                    let mut request = [0; 1024];
                    let _ = socket.read(&mut request);
                    write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
                });
                let response = reqwest::get(url).await.unwrap();
                assert!(stream_response(response, "openai", |_| Ok(()), || Ok(())).await.is_err());
                worker.join().unwrap();
            }
        });
    }
}
