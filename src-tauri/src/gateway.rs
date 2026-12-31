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

const MODEL: &str = "gateway/local";
const STORE: &str = "gateway-chats.json";
const MAX_REPLY: usize = 2_000_000;

#[derive(Serialize, Deserialize)]
struct Profile {
    #[serde(default = "active_default")]
    active: bool,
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

fn active_default() -> bool {
    true
}

pub fn use_account() -> Result<(), String> {
    if let Some(mut profile) = profile()? {
        profile.active = false;
        save_profile(&profile)?;
    }
    Ok(())
}

fn save_profile(profile: &Profile) -> Result<(), String> {
    let stored =
        serde_json::to_string(profile).map_err(|_| "Gateway-Einstellungen sind ungültig")?;
    if stored.len() > 2400 {
        return Err("Gateway-Einstellungen sind zu lang für den Schlüsselspeicher.".into());
    }
    credential()?
        .set_password(&stored)
        .map_err(|_| "Gateway-Einstellungen konnten nicht gespeichert werden.".into())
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
    let local = match url.host() {
        Some(url::Host::Ipv4(ip)) => {
            ip.is_loopback() || (ip.is_private() && config.auth_method == "none")
        }
        Some(url::Host::Ipv6(ip)) => {
            ip.is_loopback() || (ip.is_unique_local() && config.auth_method == "none")
        }
        Some(url::Host::Domain("localhost")) => true,
        _ => false,
    };
    if url.host().is_none()
        || !(url.scheme() == "https" || (url.scheme() == "http" && local))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(
            "Verwende HTTPS oder eine lokale HTTP-Adresse ohne Zugangsdaten in der URL.".into(),
        );
    }
    let suffix = match config.format.as_str() {
        "openai" => "/chat/completions",
        "anthropic" => "/messages",
        _ => return Err("Unbekanntes API-Format".into()),
    };
    let base = url.path().trim_end_matches('/');
    let base = if config.format == "openai" && base == "/api" {
        ""
    } else {
        base
    };
    if !base.ends_with(suffix) {
        let version = if base.ends_with("/v1") { "" } else { "/v1" };
        url.set_path(&format!("{base}{version}{suffix}"));
    } else if url.path() != base {
        url.set_path(&base.to_owned());
    }
    Ok(url)
}

fn request(config: &GatewayConfig, key: &str, timeout: Duration) -> Result<RequestBuilder, String> {
    gateway_request(
        config,
        key,
        timeout,
        reqwest::Method::POST,
        endpoint(config)?,
    )
}

fn gateway_request(
    config: &GatewayConfig,
    key: &str,
    timeout: Duration,
    method: reqwest::Method,
    url: url::Url,
) -> Result<RequestBuilder, String> {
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
    let mut request = client.request(method, url);
    if config.format == "anthropic" {
        request = request.header("anthropic-version", "2023-06-01");
    }
    if config.auth_method == "none" {
        return Ok(request);
    }
    if key.is_empty() {
        return Err("API-Schlüssel fehlt.".into());
    }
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
    Ok(request.header(name, value))
}

fn effective_key(config: &GatewayConfig, input: String) -> Result<String, String> {
    if config.auth_method == "none" {
        return Ok(String::new());
    }
    if !input.trim().is_empty() {
        return Ok(input.trim().to_owned());
    }
    if let Some(previous) = profile()? {
        if endpoint(&previous.config)? == endpoint(config)?
            && previous.config.format == config.format
            && previous.config.auth_method == config.auth_method
            && previous.config.auth_header_name == config.auth_header_name
        {
            return Ok(previous.key);
        }
    }
    Err("API-Schlüssel fehlt.".into())
}

pub async fn discover(config: GatewayConfig, key: String) -> Result<Vec<String>, String> {
    let mut url = endpoint(&config)?;
    let path = url.path().trim_end_matches(if config.format == "openai" {
        "/chat/completions"
    } else {
        "/messages"
    });
    url.set_path(&format!("{path}/models"));
    let key = effective_key(&config, key)?;
    let response = gateway_request(
        &config,
        &key,
        Duration::from_secs(12),
        reqwest::Method::GET,
        url,
    )?
    .send()
    .await
    .map_err(|_| "Modellliste konnte nicht geladen werden.")?;
    if !response.status().is_success() {
        return Err(format!(
            "Modellliste nicht verfügbar (HTTP {}).",
            response.status().as_u16()
        ));
    }
    let mut bytes = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| "Modellliste unvollständig.")?;
        if bytes.len() + chunk.len() > 2_000_000 {
            return Err("Modellliste ist zu groß.".into());
        }
        bytes.extend(chunk);
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| "Ungültige Modellliste.")?;
    let data = value["data"].as_array().ok_or("Ungültige Modellliste.")?;
    let mut ids: Vec<_> = data
        .iter()
        .filter_map(|m| m["id"].as_str())
        .filter(|id| valid_model(id))
        .take(1000)
        .map(str::to_owned)
        .collect();
    ids.sort_unstable();
    ids.dedup();
    Ok(ids)
}

fn valid_model(model: &str) -> bool {
    !model.trim().is_empty() && model.len() <= 160 && !model.chars().any(char::is_control)
}

fn gateway_origin(config: &GatewayConfig) -> Result<url::Url, String> {
    let base = endpoint(config)?;
    let mut origin = base.clone();
    origin.set_path("");
    origin.set_query(None);
    origin.set_fragment(None);
    Ok(origin)
}

fn ollama_model_matches(candidate: &str, selected: &str) -> bool {
    let c = candidate.trim();
    let s = selected.trim();
    if c.eq_ignore_ascii_case(s) {
        return true;
    }
    let c_base = c.strip_suffix(":latest").unwrap_or(c);
    let s_base = s.strip_suffix(":latest").unwrap_or(s);
    c_base.eq_ignore_ascii_case(s_base)
}

pub async fn context_limit(config: &GatewayConfig, model: &str) -> Option<u64> {
    let selected = model.strip_prefix("gateway/model/").unwrap_or(model).trim();
    if selected.is_empty() {
        return None;
    }
    let origin = gateway_origin(config).ok()?;
    let mut builder = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(2))
        .timeout(Duration::from_secs(2));
    if origin.scheme() == "http" {
        builder = builder.no_proxy();
    }
    let client = builder.build().ok()?;

    // 1. Check currently loaded models via Ollama /api/ps
    if let Ok(mut ps_url) = origin.join("/api/ps") {
        let _ = &mut ps_url;
        if let Ok(resp) = client.get(ps_url).send().await {
            if resp.status().is_success() {
                if let Ok(val) = resp.json::<Value>().await {
                    if let Some(models) = val["models"].as_array() {
                        for item in models {
                            let name = item["name"]
                                .as_str()
                                .or_else(|| item["model"].as_str())
                                .unwrap_or("");
                            if ollama_model_matches(name, selected) {
                                if let Some(ctx) =
                                    item["context_length"].as_u64().filter(|&n| n > 0)
                                {
                                    return Some(ctx);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Fallback: query model metadata via Ollama /api/show
    if let Ok(show_url) = origin.join("/api/show") {
        if let Ok(resp) = client
            .post(show_url)
            .json(&json!({ "model": selected }))
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(val) = resp.json::<Value>().await {
                    if let Some(params) = val["parameters"].as_str() {
                        for line in params.lines() {
                            let mut parts = line.split_whitespace();
                            if parts.next() == Some("num_ctx") {
                                if let Some(n) = parts.next().and_then(|v| v.parse::<u64>().ok()) {
                                    if n > 0 {
                                        return Some(n);
                                    }
                                }
                            }
                        }
                    }
                    if let Some(info) = val["model_info"].as_object() {
                        for (k, v) in info {
                            if k.ends_with(".context_length") {
                                if let Some(n) = v.as_u64().filter(|&n| n > 0) {
                                    return Some(n);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

pub fn model_entries(default: &str, manual: &[String], discovered: &[String]) -> Vec<Value> {
    let mut models = vec![default.to_string()];
    models.extend(
        manual
            .iter()
            .chain(discovered)
            .filter(|m| valid_model(m))
            .cloned(),
    );
    let mut seen = std::collections::HashSet::new();
    models
        .into_iter()
        .filter(|m| valid_model(m) && seen.insert(m.clone()))
        .map(|name| {
            json!({
                "id": format!("gateway/model/{name}"), "name": name, "gateway": true,
                "reasoning": {"efforts": ["low","medium","high"], "reasoningGuaranteed":false}
            })
        })
        .collect()
}

fn select_model(config: &mut GatewayConfig, model: &str) {
    if let Some(id) = model
        .strip_prefix("gateway/model/")
        .filter(|id| valid_model(id))
    {
        config.model = id.to_owned();
    }
}

pub fn configuration() -> Result<GatewayConfig, String> {
    Ok(profile()?.ok_or("Kein Gateway verbunden")?.config)
}

fn public_session(p: &Profile) -> Result<Session, String> {
    serde_json::from_value(json!({
        "user": { "id": "local-gateway", "displayName": "Lokaler Gateway", "plan": "gateway" },
        "models": model_entries(&p.config.model, &p.config.models, &[]),
        "codeAccess": true, "localGateway": true
    }))
    .map_err(|_| "Gateway-Sitzung konnte nicht geladen werden".into())
}

pub fn load_session() -> Result<Option<Session>, String> {
    profile()?
        .as_ref()
        .filter(|p| p.active)
        .map(public_session)
        .transpose()
}

pub async fn connect(config: GatewayConfig, key: String) -> Result<Session, String> {
    let key = effective_key(&config, key)?;
    let mut candidate = Profile {
        active: true,
        config: GatewayConfig {
            model: config.model.trim().to_owned(),
            ..config
        },
        key: key.trim().to_owned(),
    };
    let mut discovered = Vec::new();
    if candidate.config.discover {
        discovered = discover(candidate.config.clone(), candidate.key.clone())
            .await
            .or_else(|error| {
                if valid_model(&candidate.config.model) {
                    Ok(Vec::new())
                } else {
                    Err(error)
                }
            })?;
    }
    if candidate.config.model.is_empty() {
        candidate.config.model = candidate
            .config
            .models
            .first()
            .or_else(|| discovered.first())
            .cloned()
            .ok_or("Keine Modelle gefunden. Trage eine Modell-ID ein.")?;
    }
    if !valid_model(&candidate.config.model)
        || candidate.config.models.iter().any(|m| !valid_model(m))
    {
        return Err("Ungültige Modell-ID.".into());
    }
    probe(&candidate).await?;
    save_profile(&candidate)?;
    let mut session = public_session(&candidate)?;
    session.models = model_entries(
        &candidate.config.model,
        &candidate.config.models,
        &discovered,
    );
    Ok(session)
}

#[derive(Default, Debug, Clone)]
pub(crate) struct StreamMetrics {
    model: Option<String>,
    response_id: Option<String>,
    system_fingerprint: Option<String>,
    finish_reason: Option<String>,
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    total_tokens: Option<u64>,
    cached_tokens: Option<u64>,
    cache_write_tokens: Option<u64>,
    reasoning_tokens: Option<u64>,
    reasoning_chars: usize,
    prompt_eval_ms: Option<f64>,
    prompt_tokens_per_sec: Option<f64>,
    eval_ms: Option<f64>,
    output_tokens_per_sec: Option<f64>,
    ms_per_token: Option<f64>,
    cost_usd: Option<f64>,
    first_token_at: Option<Instant>,
    first_content_at: Option<Instant>,
    last_token_at: Option<Instant>,
    chunks: u64,
    transport: &'static str,
    retries: u32,
    used_reasoning_fallback: bool,
}

impl StreamMetrics {
    fn reset_attempt(&mut self) {
        self.model = None;
        self.response_id = None;
        self.system_fingerprint = None;
        self.finish_reason = None;
        self.input_tokens = None;
        self.output_tokens = None;
        self.total_tokens = None;
        self.cached_tokens = None;
        self.cache_write_tokens = None;
        self.reasoning_tokens = None;
        self.reasoning_chars = 0;
        self.prompt_eval_ms = None;
        self.prompt_tokens_per_sec = None;
        self.eval_ms = None;
        self.output_tokens_per_sec = None;
        self.ms_per_token = None;
        self.cost_usd = None;
        self.first_token_at = None;
        self.first_content_at = None;
        self.last_token_at = None;
        self.chunks = 0;
    }

    fn record_usage(&mut self, usage: &Value) {
        if !usage.is_object() {
            return;
        }
        if let Some(v) = usage["prompt_tokens"]
            .as_u64()
            .or_else(|| usage["input_tokens"].as_u64())
        {
            self.input_tokens = Some(v);
        }
        if let Some(v) = usage["completion_tokens"]
            .as_u64()
            .or_else(|| usage["output_tokens"].as_u64())
        {
            self.output_tokens = Some(v);
        }
        if let Some(v) = usage["total_tokens"].as_u64() {
            self.total_tokens = Some(v);
        }
        if let Some(v) = usage
            .pointer("/prompt_tokens_details/cached_tokens")
            .and_then(Value::as_u64)
            .or_else(|| usage["cache_read_input_tokens"].as_u64())
        {
            self.cached_tokens = Some(v);
        }
        if let Some(v) = usage["cache_creation_input_tokens"].as_u64() {
            self.cache_write_tokens = Some(v);
        }
        if let Some(v) = usage
            .pointer("/completion_tokens_details/reasoning_tokens")
            .and_then(Value::as_u64)
        {
            self.reasoning_tokens = Some(v);
        }
        if let Some(v) = usage["cost"]
            .as_f64()
            .filter(|cost| cost.is_finite() && *cost >= 0.0)
        {
            self.cost_usd = Some(v);
        }
    }

    fn record_timings(&mut self, timings: &Value) {
        if !timings.is_object() {
            return;
        }
        if let Some(v) = timings["prompt_n"].as_u64() {
            if self.input_tokens.is_none() {
                self.input_tokens = Some(v);
            }
        }
        if let Some(v) = timings["prompt_ms"].as_f64().filter(|n| n.is_finite() && *n >= 0.0) {
            self.prompt_eval_ms = Some(v);
        }
        if let Some(v) = timings["prompt_per_second"]
            .as_f64()
            .filter(|n| n.is_finite() && *n > 0.0)
        {
            self.prompt_tokens_per_sec = Some(v);
        }
        if let Some(v) = timings["predicted_n"].as_u64() {
            if self.output_tokens.is_none() {
                self.output_tokens = Some(v);
            }
        }
        if let Some(v) = timings["predicted_ms"].as_f64().filter(|n| n.is_finite() && *n >= 0.0) {
            self.eval_ms = Some(v);
        }
        if let Some(v) = timings["predicted_per_second"]
            .as_f64()
            .filter(|n| n.is_finite() && *n > 0.0)
        {
            self.output_tokens_per_sec = Some(v);
        }
        if let Some(v) = timings["predicted_per_token_ms"]
            .as_f64()
            .filter(|n| n.is_finite() && *n > 0.0)
        {
            self.ms_per_token = Some(v);
        }
    }

    fn to_json(
        &self,
        config: &GatewayConfig,
        effort: &str,
        started: Instant,
        rendered: &str,
    ) -> Value {
        let duration_ms = started.elapsed().as_millis() as u64;
        let sanitized_endpoint = endpoint(config)
            .ok()
            .map(|mut url| {
                let _ = url.set_username("");
                let _ = url.set_password(None);
                url.set_fragment(None);
                url.to_string()
            })
            .unwrap_or_else(|| config.url.clone());
        let port = url::Url::parse(config.url.trim())
            .ok()
            .and_then(|u| u.port_or_known_default());
        let provider = if self.system_fingerprint.as_deref() == Some("fp_ollama") || port == Some(11434) {
            "Ollama"
        } else if port == Some(1234) {
            "LM Studio"
        } else {
            "Direktes Gateway"
        };
        let actual_model = self
            .model
            .clone()
            .filter(|m| !m.trim().is_empty())
            .unwrap_or_else(|| config.model.clone());
        let total_tokens = self.total_tokens.or_else(|| {
            match (self.input_tokens, self.output_tokens) {
                (Some(i), Some(o)) => Some(i.saturating_add(o)),
                _ => None,
            }
        });
        let ttft_ms = self
            .first_token_at
            .map(|t| t.saturating_duration_since(started).as_millis() as u64);
        let thinking_ms = match (self.first_token_at, self.first_content_at) {
            (Some(t0), Some(t1)) if self.reasoning_chars > 0 && t1 > t0 => {
                Some(t1.saturating_duration_since(t0).as_millis() as u64)
            }
            _ => None,
        };
        let generation_ms = self
            .eval_ms
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(|v| v.round() as u64)
            .or_else(|| match (self.first_content_at, self.last_token_at) {
                (Some(t0), Some(t1)) if t1 > t0 => {
                    Some(t1.saturating_duration_since(t0).as_millis() as u64)
                }
                _ => ttft_ms.map(|t| duration_ms.saturating_sub(t)).filter(|&g| g > 0),
            });
        let output_tps = self.output_tokens_per_sec.or_else(|| {
            let out = self.output_tokens?;
            if out == 0 {
                return None;
            }
            let ms = generation_ms.filter(|&m| m > 0).or(if duration_ms > 0 { Some(duration_ms) } else { None })?;
            Some(out as f64 * 1000.0 / ms as f64)
        });
        let ms_per_tok = self.ms_per_token.or_else(|| {
            let out = self.output_tokens?;
            if out == 0 {
                return None;
            }
            let ms = generation_ms.filter(|&m| m > 0).or(if duration_ms > 0 { Some(duration_ms) } else { None })?;
            Some(ms as f64 / out as f64)
        });
        let prompt_tps = self.prompt_tokens_per_sec.or_else(|| {
            let inp = self.input_tokens?;
            let pm = self.prompt_eval_ms?;
            if inp == 0 || pm <= 0.0 {
                return None;
            }
            Some(inp as f64 * 1000.0 / pm)
        });
        let parsed = crate::ui::tools::parse(rendered);
        let text = if parsed.text.is_empty() { rendered } else { &parsed.text };
        let mut metrics = json!({
            "model": actual_model,
            "requestedModel": config.model,
            "provider": provider,
            "localGateway": true,
            "apiFormat": config.format,
            "endpoint": sanitized_endpoint,
            "transport": if self.transport.is_empty() { "Stream (SSE)" } else { self.transport },
            "effort": effort,
            "durationMs": duration_ms,
            "chunks": self.chunks,
            "retries": self.retries,
            "outputChars": text.chars().count(),
            "outputWords": text.split_whitespace().count(),
            "outputLines": text.lines().count(),
            "toolCalls": parsed.calls.len(),
            "usedReasoningFallback": self.used_reasoning_fallback,
        });
        if let Some(v) = &self.finish_reason { metrics["finishReason"] = json!(v); }
        if let Some(v) = &self.response_id { metrics["responseId"] = json!(v); }
        if let Some(v) = &self.system_fingerprint { metrics["systemFingerprint"] = json!(v); }
        if let Some(v) = self.input_tokens { metrics["inputTokens"] = json!(v); }
        if let Some(v) = self.output_tokens { metrics["outputTokens"] = json!(v); }
        if let Some(v) = total_tokens { metrics["totalTokens"] = json!(v); }
        if let Some(v) = self.cached_tokens { metrics["cachedTokens"] = json!(v); }
        if let Some(v) = self.cache_write_tokens { metrics["cacheWriteTokens"] = json!(v); }
        if let Some(v) = self.reasoning_tokens { metrics["reasoningTokens"] = json!(v); }
        if self.reasoning_chars > 0 { metrics["reasoningChars"] = json!(self.reasoning_chars); }
        if let Some(v) = self.cost_usd { metrics["costUsd"] = json!(v); }
        if let Some(v) = ttft_ms { metrics["ttftMs"] = json!(v); }
        if let Some(v) = thinking_ms { metrics["thinkingMs"] = json!(v); }
        if let Some(v) = generation_ms { metrics["generationMs"] = json!(v); }
        if let Some(v) = self.prompt_eval_ms { metrics["promptEvalMs"] = json!(v.round() as u64); }
        if let Some(v) = prompt_tps { metrics["promptTokensPerSec"] = json!((v * 10.0).round() / 10.0); }
        if let Some(v) = output_tps { metrics["outputTokensPerSec"] = json!((v * 10.0).round() / 10.0); }
        if let Some(v) = ms_per_tok { metrics["msPerToken"] = json!((v * 10.0).round() / 10.0); }
        metrics
    }
}

pub(crate) fn has_meaningful_reply(raw: &str) -> bool {
    let reply = crate::ui::tools::parse(raw);
    !reply.text.trim().is_empty() || !reply.calls.is_empty() || !reply.steps.is_empty()
}

pub(crate) fn gateway_system_prompt(content: &str, effort: &str) -> String {
    if content.starts_with("[NextLLMs Code: compact history]\n")
        || content == crate::subagents::MARKER
        || content.starts_with("[PLANMODUS AKTIV")
    {
        return build_desktop_coding_system_prompt(content);
    }
    if content
        .lines()
        .any(|line| line == "[NextLLMs Code: local workspace v2]")
    {
        let mut prompt = format!(
            "{}\nFor ordinary questions or conversation that do not require workspace actions, answer directly in plain Markdown. Never emit empty ::: lines or ::: without a complete valid tool block.",
            build_desktop_coding_system_prompt(content)
        );
        if !effort.is_empty() && effort != "auto" {
            prompt.push_str(&format!("\nAim for {effort} reasoning effort."));
        }
        return prompt;
    }
    let os_name = if cfg!(windows) {
        "Windows (PowerShell)"
    } else {
        "Linux / macOS"
    };
    format!(
        "You are NextLLMs Code, a helpful Senior Software Engineer assistant.\n\
        OS: {os_name}\n\
        Answer the user directly, clearly, and helpfully in the user's language using plain Markdown and code examples when appropriate.\n\
        No project folder is selected, so workspace file tools are unavailable. Do not emit ::: tool blocks. If the user asks to create or edit files on disk, briefly ask them to select a project folder."
    )
}

async fn probe(candidate: &Profile) -> Result<(), String> {
    // Test the configured chat-completion endpoint without sending workspace data.
    let mut probe = json!({ "model": candidate.config.model, "stream": true, "messages": [{ "role": "user", "content": "Reply OK." }] });
    if candidate.config.format == "anthropic" {
        probe["max_tokens"] = json!(32);
    }
    let mut metrics = StreamMetrics::default();
    complete(
        candidate,
        probe,
        Duration::from_secs(60),
        &mut metrics,
        |_| Ok(()),
        || Ok(()),
        || {},
    )
    .await
    .map(|_| ())
}

fn append_plain_text_reminder(body: &mut Value, format: &str) {
    let reminder = "\nRespond directly to the user in plain text without ::: markers.";
    if format == "anthropic" {
        if let Some(sys) = body["system"].as_str() {
            body["system"] = json!(format!("{sys}{reminder}"));
        } else {
            body["system"] = json!(reminder.trim_start());
        }
    } else if let Some(messages) = body["messages"].as_array_mut() {
        if let Some(first) = messages.first_mut().filter(|m| m["role"] == "system") {
            if let Some(sys) = first["content"].as_str() {
                first["content"] = json!(format!("{sys}{reminder}"));
                return;
            }
        }
        messages.insert(0, json!({"role": "system", "content": reminder.trim_start()}));
    }
}

// Some compatible servers yield a terminal event without meaningful text in
// streaming mode (or reject stream_options with 400/422). Retry cleanly only
// before any meaningful answer has been emitted to the UI.
async fn complete(
    profile: &Profile,
    mut body: Value,
    timeout: Duration,
    metrics: &mut StreamMetrics,
    mut emit: impl FnMut(&str) -> Result<(), String>,
    mut signal: impl FnMut() -> Result<(), String>,
    mut accepted: impl FnMut(),
) -> Result<String, String> {
    let deadline = tokio::time::Instant::now() + timeout;
    let mut include_usage = profile.config.format == "openai";
    let mut attempts: Vec<bool> = vec![true, false];
    let mut index = 0;
    let mut fallback_reasoning = String::new();
    let mut saw_protocol_only = false;

    while index < attempts.len() {
        let streaming = attempts[index];
        index += 1;
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err("Das Gateway hat das Zeitlimit erreicht.".into());
        }
        metrics.reset_attempt();
        metrics.transport = if streaming { "Stream (SSE)" } else { "JSON" };
        body["stream"] = json!(streaming);
        if streaming && include_usage {
            body["stream_options"] = json!({"include_usage": true});
        } else if let Some(map) = body.as_object_mut() {
            map.remove("stream_options");
        }
        if !streaming && saw_protocol_only {
            append_plain_text_reminder(&mut body, &profile.config.format);
        }
        let response = request(&profile.config, &profile.key, remaining)?
            .header(
                "accept",
                if streaming {
                    "text/event-stream, application/json"
                } else {
                    "application/json"
                },
            )
            .json(&body)
            .send()
            .await
            .map_err(|error| {
                if error.is_timeout() {
                    "Das Gateway hat das Zeitlimit erreicht."
                } else {
                    "Gateway konnte nicht erreicht werden"
                }
            })?;
        let status = response.status();
        if !status.is_success() {
            if streaming
                && include_usage
                && matches!(status.as_u16(), 400 | 422)
            {
                include_usage = false;
                metrics.retries += 1;
                attempts.insert(index, true);
                continue;
            }
            return Err(format!(
                "Gateway hat die Nachricht abgelehnt (HTTP {}).",
                status.as_u16()
            ));
        }
        accepted();
        let mut attempt_content = String::new();
        let mut attempt_reasoning = String::new();
        let mut flushed = false;
        let stream_res = stream_response(
            response,
            &profile.config.format,
            metrics,
            |text| {
                attempt_content.push_str(text);
                if flushed {
                    emit(text)?;
                } else if has_meaningful_reply(&attempt_content) {
                    flushed = true;
                    emit(&attempt_content)?;
                }
                Ok(())
            },
            |reasoning| {
                if attempt_reasoning.len().saturating_add(reasoning.len()) <= MAX_REPLY {
                    attempt_reasoning.push_str(reasoning);
                }
            },
            &mut signal,
        )
        .await;
        stream_res?;
        if has_meaningful_reply(&attempt_content) {
            if !flushed {
                emit(&attempt_content)?;
            }
            return Ok(attempt_content);
        }
        if !attempt_content.trim().is_empty() {
            saw_protocol_only = true;
        }
        if !attempt_reasoning.trim().is_empty() && fallback_reasoning.trim().is_empty() {
            fallback_reasoning = attempt_reasoning;
        }
        if index < attempts.len() {
            metrics.retries += 1;
        }
    }
    if !fallback_reasoning.trim().is_empty() {
        let answer = fallback_reasoning.trim().to_owned();
        metrics.used_reasoning_fallback = true;
        emit(&answer)?;
        return Ok(answer);
    }
    Err("Das Gateway hat auch ohne Streaming keinen Antworttext geliefert. Prüfe das Modell und das Gateway-Protokoll.".into())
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
            has_key: !p.key.is_empty(),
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
        app: &crate::host::AppHandle,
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
            let data =
                serde_json::to_vec(&chats).map_err(|_| "Chats konnten nicht gespeichert werden")?;
            crate::chat_storage::save(&path, "gateway", &data, true)?;
        }
        Ok(result)
    }

    pub fn list(&self, app: &crate::host::AppHandle) -> Result<Value, String> {
        self.chats(app, false, |chats| Ok(json!({ "chats": chats.iter().rev()
            .map(|chat| json!({"id": chat.id, "title": chat.title, "isGenerating": false})).collect::<Vec<_>>() })))
    }

    pub fn create(&self, app: &crate::host::AppHandle) -> Result<Value, String> {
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

    pub fn duplicate(&self, app: &crate::host::AppHandle, id: &str) -> Result<Value, String> {
        self.chats(app, true, |chats| {
            let mut copy = chats
                .iter()
                .find(|chat| chat.id == id)
                .cloned()
                .ok_or("Lokaler Chat nicht gefunden")?;
            copy.id = token();
            let response = json!({ "id": copy.id });
            chats.push(copy);
            Ok(response)
        })
    }

    fn load(&self, app: &crate::host::AppHandle, id: &str) -> Result<Chat, String> {
        self.chats(app, false, |chats| {
            chats
                .iter()
                .find(|c| c.id == id)
                .cloned()
                .ok_or("Lokaler Chat nicht gefunden".into())
        })
    }

    pub fn get(&self, app: &crate::host::AppHandle, id: &str) -> Result<Value, String> {
        let chat = self.load(app, id)?;
        let messages: Vec<_> = chat.messages.iter().filter(|m| !m.internal).map(|m|
            json!({"id": m.id, "role": m.role, "content": m.content, "createdAt": m.created_at, "responseMetrics": m.response_metrics})).collect();
        Ok(json!({"chat": {"id": chat.id, "title": chat.title, "messages": messages}}))
    }

    pub fn delete(&self, app: &crate::host::AppHandle, id: &str) -> Result<Value, String> {
        self.stop(id)?;
        self.chats(app, true, |chats| {
            chats.retain(|chat| chat.id != id);
            Ok(json!({ "ok": true }))
        })
    }

    pub fn last_usage(
        &self,
        app: &crate::host::AppHandle,
        chat_id: &str,
        model: &str,
    ) -> Option<Value> {
        let chat = self.load(app, chat_id).ok()?;
        let selected = model.strip_prefix("gateway/model/").unwrap_or(model);
        chat.messages
            .iter()
            .rev()
            .filter_map(|message| message.response_metrics.as_ref())
            .find_map(|metrics| {
                let actual = metrics["model"].as_str()?;
                if actual != selected && metrics["requestedModel"].as_str() != Some(selected) {
                    return None;
                }
                Some(json!({
                    "models": [actual],
                    "requestedModel": metrics["requestedModel"],
                    "inputTokens": metrics["inputTokens"].as_u64()?,
                    "outputTokens": metrics["outputTokens"].as_u64(),
                    "totalTokens": metrics["totalTokens"].as_u64(),
                    "inputEstimated": false
                }))
            })
    }

    pub fn usage_stats(&self, app: &crate::host::AppHandle) -> Result<Value, String> {
        let cfg = configuration().ok();
        let (chats_count, replies, input_tokens, output_tokens, total_tokens, speed_sum, speed_n) =
            self.chats(app, false, |chats| {
                let mut replies = 0u64;
                let mut input_tokens = 0u64;
                let mut output_tokens = 0u64;
                let mut total_tokens = 0u64;
                let mut speed_sum = 0f64;
                let mut speed_n = 0u64;
                for chat in chats.iter() {
                    for m in &chat.messages {
                        if m.role == "assistant" && !m.internal {
                            replies += 1;
                            if let Some(metrics) = &m.response_metrics {
                                let inp = metrics["inputTokens"].as_u64().unwrap_or(0);
                                let out = metrics["outputTokens"].as_u64().unwrap_or(0);
                                let tot = metrics["totalTokens"]
                                    .as_u64()
                                    .unwrap_or_else(|| inp.saturating_add(out));
                                input_tokens = input_tokens.saturating_add(inp);
                                output_tokens = output_tokens.saturating_add(out);
                                total_tokens = total_tokens.saturating_add(tot);
                                if let Some(tps) = metrics["outputTokensPerSec"]
                                    .as_f64()
                                    .filter(|n| n.is_finite() && *n > 0.0)
                                {
                                    speed_sum += tps;
                                    speed_n += 1;
                                }
                            }
                        }
                    }
                }
                Ok((
                    chats.len() as u64,
                    replies,
                    input_tokens,
                    output_tokens,
                    total_tokens,
                    speed_sum,
                    speed_n,
                ))
            })?;
        let avg_tps = if speed_n > 0 {
            Some(((speed_sum / speed_n as f64) * 10.0).round() / 10.0)
        } else {
            None
        };
        let port = cfg
            .as_ref()
            .and_then(|c| url::Url::parse(c.url.trim()).ok())
            .and_then(|u| u.port_or_known_default());
        let provider = if port == Some(11434) {
            "Ollama"
        } else if port == Some(1234) {
            "LM Studio"
        } else {
            "Direktes Gateway"
        };
        Ok(json!({
            "chats": chats_count,
            "replies": replies,
            "inputTokens": input_tokens,
            "outputTokens": output_tokens,
            "totalTokens": total_tokens,
            "avgTokensPerSec": avg_tps,
            "endpoint": cfg.as_ref().map(|c| c.url.clone()).unwrap_or_default(),
            "model": cfg.as_ref().map(|c| c.model.clone()).unwrap_or_default(),
            "provider": provider,
        }))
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
    pub model: String,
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
    let start = history
        .windows(2)
        .rposition(|pair| {
            pair[0].role == "user"
                && pair[0].content == "/compact"
                && pair[0]
                    .context
                    .as_str()
                    .is_some_and(|text| text.starts_with("[NextLLMs Code: compact history]\n"))
                && pair[1].role == "assistant"
                && compact_summary(&pair[1].content).is_some()
                && !pair[1]
                    .content
                    .lines()
                    .any(|line| line.starts_with("Error:"))
        })
        .map_or(0, |index| index + 1);
    let history = &history[start..];
    let anthro = config.format == "anthropic";
    let mut messages: Vec<Value> = Vec::new();
    let mut budget = 200_000;
    for (index, item) in history.iter().enumerate().rev() {
        // Never feed corrupted/empty protocol-only assistant replies (e.g. ":::\n:::")
        // back to the model, as small local models will imitate them.
        if item.role == "assistant"
            && item
                .context
                .as_str()
                .is_some_and(|text| !has_meaningful_reply(text))
        {
            continue;
        }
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
    let prompt = gateway_system_prompt(content, effort);
    if anthro {
        json!({ "system": prompt, "model": config.model, "stream": true, "max_tokens": 8192, "messages": messages })
    } else {
        messages.insert(0, json!({ "role": "system", "content": prompt }));
        json!({ "model": config.model, "stream": true, "messages": messages })
    }
}

pub async fn subagent_reply(model: &str, content: &str) -> Result<String, String> {
    let mut profile = profile()?.ok_or("Gateway ist nicht konfiguriert.")?;
    select_model(&mut profile.config, model);
    let history = [message("user", String::new(), json!(content), false)];
    let mut body = request_body(&profile.config, &history, "low", crate::subagents::MARKER);
    body["max_tokens"] = json!(4096);
    let response = request(&profile.config, &profile.key, Duration::from_secs(60))?
        .header("accept", "text/event-stream")
        .json(&body)
        .send()
        .await
        .map_err(|_| "Gateway für Unteragenten nicht erreichbar")?;
    if !response.status().is_success() {
        return Err(format!(
            "Gateway-Unteragenten-Anfrage fehlgeschlagen ({})",
            response.status()
        ));
    }
    let mut answer = String::new();
    let mut metrics = StreamMetrics::default();
    stream_response(
        response,
        &profile.config.format,
        &mut metrics,
        |part| {
            answer.push_str(part);
            Ok(())
        },
        |_| {},
        || Ok(()),
    )
    .await?;
    if answer.trim().is_empty() {
        return Err("Unteragent hat keine Antwort geliefert.".into());
    }
    Ok(answer)
}

async fn stream_response(
    response: reqwest::Response,
    format: &str,
    metrics: &mut StreamMetrics,
    mut emit: impl FnMut(&str) -> Result<(), String>,
    mut on_reasoning: impl FnMut(&str),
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
        if let Some(model) = value["model"]
            .as_str()
            .filter(|m| !m.trim().is_empty() && m.len() <= 200)
        {
            metrics.model = Some(model.to_owned());
        }
        if let Some(id) = value["id"]
            .as_str()
            .filter(|m| !m.trim().is_empty() && m.len() <= 200)
        {
            metrics.response_id = Some(id.to_owned());
        }
        if let Some(fp) = value["system_fingerprint"]
            .as_str()
            .filter(|m| !m.trim().is_empty() && m.len() <= 200)
        {
            metrics.system_fingerprint = Some(fp.to_owned());
        }
        if let Some(usage) = value.get("usage") {
            metrics.record_usage(usage);
        }
        if let Some(timings) = value.get("timings") {
            metrics.record_timings(timings);
        }
        if format == "anthropic" {
            if value["type"] == "message_start" {
                let message = &value["message"];
                if let Some(model) = message["model"]
                    .as_str()
                    .filter(|m| !m.trim().is_empty() && m.len() <= 200)
                {
                    metrics.model = Some(model.to_owned());
                }
                if let Some(id) = message["id"]
                    .as_str()
                    .filter(|m| !m.trim().is_empty() && m.len() <= 200)
                {
                    metrics.response_id = Some(id.to_owned());
                }
                if let Some(usage) = message.get("usage") {
                    metrics.record_usage(usage);
                }
            }
            if let Some(stop) = value
                .pointer("/delta/stop_reason")
                .and_then(Value::as_str)
                .or_else(|| value["stop_reason"].as_str())
            {
                metrics.finish_reason = Some(stop.to_owned());
            }
        } else if let Some(finish) = value
            .pointer("/choices/0/finish_reason")
            .and_then(Value::as_str)
        {
            metrics.finish_reason = Some(finish.to_owned());
        }

        let mut reasoning_parts: Vec<&str> = Vec::new();
        let parts: Vec<&str> = if format == "anthropic" {
            if let Some(blocks) = value["content"].as_array() {
                for block in blocks {
                    if block["type"] == "thinking" {
                        if let Some(t) = block["thinking"].as_str() {
                            reasoning_parts.push(t);
                        }
                    }
                }
                blocks
                    .iter()
                    .filter(|block| block["type"] == "text")
                    .filter_map(|block| block["text"].as_str())
                    .collect()
            } else if value["delta"]["type"] == "text_delta" {
                value["delta"]["text"].as_str().into_iter().collect()
            } else if value["delta"]["type"] == "thinking_delta" {
                if let Some(t) = value["delta"]["thinking"].as_str() {
                    reasoning_parts.push(t);
                }
                Vec::new()
            } else {
                Vec::new()
            }
        } else {
            let choice = &value["choices"][0];
            for container in [&choice["delta"], &choice["message"]] {
                for field in ["reasoning", "reasoning_content", "thinking"] {
                    if let Some(t) = container[field].as_str().filter(|s| !s.is_empty()) {
                        reasoning_parts.push(t);
                    }
                }
            }
            let content = if choice["delta"]["content"].is_null() {
                &choice["message"]["content"]
            } else {
                &choice["delta"]["content"]
            };
            if let Some(blocks) = content.as_array() {
                blocks
                    .iter()
                    .filter_map(|block| block["text"].as_str())
                    .collect()
            } else {
                content
                    .as_str()
                    .or_else(|| choice["text"].as_str())
                    .into_iter()
                    .collect()
            }
        };
        let now = Instant::now();
        for text in reasoning_parts {
            if !text.is_empty() {
                metrics.first_token_at.get_or_insert(now);
                metrics.last_token_at = Some(now);
                metrics.reasoning_chars = metrics.reasoning_chars.saturating_add(text.chars().count());
                metrics.chunks = metrics.chunks.saturating_add(1);
                on_reasoning(text);
            }
        }
        for text in parts {
            if !text.is_empty() {
                metrics.first_token_at.get_or_insert(now);
                metrics.first_content_at.get_or_insert(now);
                metrics.last_token_at = Some(now);
                metrics.chunks = metrics.chunks.saturating_add(1);
            }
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
            if data.is_empty() {
                continue;
            }
            if data == "[DONE]" {
                return Ok(());
            }
            let value: Value =
                serde_json::from_str(data).map_err(|_| "Ungültiger Gateway-Stream")?;
            emit_value(&value)?;
            if value
                .pointer("/choices/0/finish_reason")
                .and_then(Value::as_str)
                == Some("length")
                || value.pointer("/delta/stop_reason").and_then(Value::as_str) == Some("max_tokens")
            {
                return Err(
                    "Die Gateway-Antwort wurde wegen des Ausgabelimits abgeschnitten.".into(),
                );
            }
            if value
                .pointer("/choices/0/finish_reason")
                .and_then(Value::as_str)
                .is_some()
            {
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
            if !data.is_empty() && data != "[DONE]" {
                let value: Value =
                    serde_json::from_str(data).map_err(|_| "Ungültiger Gateway-Stream")?;
                emit_value(&value)?;
                if value
                    .pointer("/choices/0/finish_reason")
                    .and_then(Value::as_str)
                    == Some("length")
                    || value.pointer("/delta/stop_reason").and_then(Value::as_str)
                        == Some("max_tokens")
                {
                    return Err(
                        "Die Gateway-Antwort wurde wegen des Ausgabelimits abgeschnitten.".into(),
                    );
                }
                if value
                    .pointer("/choices/0/finish_reason")
                    .and_then(Value::as_str)
                    .is_some()
                    || value["type"] == "message_stop"
                {
                    stream_finished = true;
                }
            } else if data == "[DONE]" {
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
    app: &crate::host::AppHandle,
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
    let mut profile = profile()?.ok_or("Kein Gateway verbunden")?;
    select_model(&mut profile.config, &turn.model);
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
        chat.messages
            .push(message("user", turn.display, context, turn.continuation));
    }
    let body = request_body(&profile.config, &chat.messages, &turn.effort, &turn.content);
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
    let mut stream_metrics = StreamMetrics::default();
    let result = Abortable::new(
        complete(
            &profile,
            body,
            Duration::from_millis(turn.timeout_ms.clamp(1, 660_000)),
            &mut stream_metrics,
            |text| {
                rendered.push_str(text);
                emit(text)
            },
            || emit("\u{1}PING|\u{1}"),
            || {
                accepted = true;
            },
        ),
        registration,
    )
    .await;
    let mut metrics = stream_metrics.to_json(&profile.config, &turn.effort, started, &rendered);
    if crate::local_chats::project_missing_for_reply(&turn.content, &rendered) {
        metrics["projectRequired"] = json!(true);
    }
    let persisted = if accepted {
        if matches!(&result, Ok(Ok(_))) && has_meaningful_reply(&rendered) {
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
        Ok(Ok(_)) if !has_meaningful_reply(&rendered) => {
            Err("Das Gateway hat ohne Antworttext geantwortet.".into())
        }
        Ok(result) => result.map(|_| metrics),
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
            models: vec![],
            discover: false,
        }
    }

    #[tokio::test]
    async fn local_gateway_lists_models_and_uses_selected_model_without_auth() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let worker = std::thread::spawn(move || {
            for (method, body) in [
                (
                    "GET /v1/models ",
                    r#"{"data":[{"id":"second"},{"id":"first"},{"id":"first"}]}"#,
                ),
                ("POST /v1/chat/completions ", r#"{"ok":true}"#),
            ] {
                let (mut socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut bytes = Vec::new();
                loop {
                    let mut buf = [0; 1024];
                    let count = socket.read(&mut buf).unwrap();
                    assert!(count > 0);
                    bytes.extend_from_slice(&buf[..count]);
                    if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                        let headers = String::from_utf8_lossy(&bytes[..end]).to_ascii_lowercase();
                        let size = headers
                            .lines()
                            .find_map(|line| line.strip_prefix("content-length:"))
                            .and_then(|len| len.trim().parse::<usize>().ok())
                            .unwrap_or_default();
                        if bytes.len() < end + 4 + size {
                            continue;
                        }
                        assert!(bytes.starts_with(method.as_bytes()));
                        assert!(!headers.contains("authorization:"));
                        if size > 0 {
                            let body: Value = serde_json::from_slice(&bytes[end + 4..]).unwrap();
                            assert_eq!(body["model"], "second");
                        }
                        break;
                    }
                }
                write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
            }
        });
        let mut cfg = config(format!("http://{address}/api"), "openai");
        cfg.auth_method = "none".into();
        let models = discover(cfg.clone(), String::new()).await.unwrap();
        assert_eq!(models, ["first", "second"]);
        select_model(&mut cfg, "gateway/model/second");
        let body = request_body(&cfg, &[], "low", "Hello");
        assert!(request(&cfg, "", Duration::from_secs(3))
            .unwrap()
            .json(&body)
            .send()
            .await
            .unwrap()
            .status()
            .is_success());
        worker.join().unwrap();
    }
    #[test]
    fn private_http_requires_no_auth_and_remote_requires_https() {
        let mut cfg = config("http://192.168.10.3:1234/v1".into(), "openai");
        assert!(endpoint(&cfg).is_err());
        cfg.auth_method = "none".into();
        assert!(endpoint(&cfg).is_ok());
        cfg.url = "http://example.com/v1".into();
        assert!(endpoint(&cfg).is_err());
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
        crate::host::block_on(async {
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
                    active: true,
                    config: config(url, format),
                    key: "dummy".into(),
                })
                .await
                .unwrap();
                worker.join().unwrap();
            }
        });
    }

    #[tokio::test]
    async fn blank_stream_retries_once_with_json() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let worker = std::thread::spawn(move || {
            for (stream,kind,response) in [
                (true,"text/event-stream","data: {\"choices\":[{\"delta\":{\"content\":\" \"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n"),
                (false,"application/json",r#"{"choices":[{"message":{"content":[{"type":"text","text":"Antwort"}]}}]}"#),
            ] {
                let (mut socket,_)=listener.accept().unwrap();
                socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut reader=BufReader::new(&mut socket);
                let mut size=0;
                loop{
                    let mut line=String::new();
                    reader.read_line(&mut line).unwrap();
                    if line.trim().is_empty(){break;}
                    if let Some(len)=line.to_ascii_lowercase().strip_prefix("content-length:"){size=len.trim().parse::<usize>().unwrap();}
                }
                let mut body=vec![0;size];
                reader.read_exact(&mut body).unwrap();
                assert_eq!(serde_json::from_slice::<Value>(&body).unwrap()["stream"],stream);
                write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",response.len()).unwrap();
            }
        });
        let mut cfg = config(format!("http://{address}"), "openai");
        cfg.auth_method = "none".into();
        let profile = Profile {
            active: true,
            config: cfg,
            key: String::new(),
        };
        let mut answer = String::new();
        let mut metrics = StreamMetrics::default();
        complete(
            &profile,
            json!({"model":"test-model"}),
            Duration::from_secs(5),
            &mut metrics,
            |text| {
                answer.push_str(text);
                Ok(())
            },
            || Ok(()),
            || {},
        )
        .await
        .unwrap();
        assert_eq!(answer, "Antwort");
        worker.join().unwrap();
    }
    #[test]
    fn incomplete_gateway_streams_cannot_succeed() {
        crate::host::block_on(async {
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
                let mut metrics = StreamMetrics::default();
                assert!(stream_response(response, "openai", &mut metrics, |_| Ok(()), |_| {}, || Ok(())).await.is_err());
                worker.join().unwrap();
            }
        });
    }

    #[test]
    fn non_workspace_gateway_prompt_omits_tool_block_syntax() {
        let prompt = gateway_system_prompt("test", "low");
        assert!(prompt.contains("No project folder is selected"));
        assert!(!prompt.contains(":::search"));
        assert!(!prompt.contains(":::read"));
        assert!(!prompt.contains(":::edit"));
        assert!(!prompt.contains(":::run"));
        assert!(!prompt.contains(":::delegate"));
        assert!(!prompt.contains(":::steps"));

        let ws_prompt = gateway_system_prompt("[NextLLMs Code: local workspace v2]\n[\"src/main.rs\"]\nfix", "high");
        assert!(ws_prompt.contains(":::read"));
        assert!(ws_prompt.contains("Never emit empty ::: lines"));
        assert!(ws_prompt.contains("Aim for high reasoning effort."));
    }

    #[test]
    fn request_body_strips_corrupted_protocol_only_assistant_history() {
        let cfg = config("http://127.0.0.1:11434".into(), "openai");
        let history = vec![
            message("user", "test".into(), json!("test"), false),
            message("assistant", ":::  \n:::".into(), json!(":::  \n:::"), false),
            message("user", "hey".into(), json!("hey"), false),
            message("assistant", "Hallo!".into(), json!("Hallo!"), false),
            message("user", "nochmal".into(), json!("nochmal"), false),
        ];
        let body = request_body(&cfg, &history, "low", "nochmal");
        let msgs = body["messages"].as_array().unwrap();
        assert_eq!(msgs[0]["role"], "system");
        assert!(!msgs.iter().any(|m| m["content"] == ":::  \n:::"));
        assert!(msgs.iter().any(|m| m["content"] == "Hallo!"));
        assert_eq!(msgs.len(), 5);
    }

    #[tokio::test]
    async fn bare_colon_stream_retries_in_json_mode_and_collects_ollama_metrics() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let worker = std::thread::spawn(move || {
            let sse = concat!(
                "data: {\"id\":\"c1\",\"model\":\"qwen3-vl:4b-instruct\",\"choices\":[{\"delta\":{\"content\":\":::  \\n:::\"},\"finish_reason\":\"stop\"}]}\n\n",
                "data: [DONE]\n\n"
            );
            let json_reply = r#"{"id":"c2","model":"qwen3-vl:4b-instruct","system_fingerprint":"fp_ollama","choices":[{"message":{"role":"assistant","content":"Hallo! Wie kann ich helfen?"},"finish_reason":"stop"}],"usage":{"prompt_tokens":62,"prompt_tokens_details":{"cached_tokens":10},"completion_tokens":14,"total_tokens":76},"timings":{"prompt_n":62,"prompt_ms":120.5,"prompt_per_second":514.5,"predicted_n":14,"predicted_ms":250.0,"predicted_per_token_ms":17.85,"predicted_per_second":56.0}}"#;
            for (expect_stream, kind, response) in [
                (true, "text/event-stream", sse),
                (false, "application/json", json_reply),
            ] {
                let (mut socket, _) = listener.accept().unwrap();
                socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut reader = BufReader::new(&mut socket);
                let mut size = 0;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line.trim().is_empty() {
                        break;
                    }
                    if let Some(len) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        size = len.trim().parse::<usize>().unwrap();
                    }
                }
                let mut req_body = vec![0; size];
                reader.read_exact(&mut req_body).unwrap();
                let parsed: Value = serde_json::from_slice(&req_body).unwrap();
                assert_eq!(parsed["stream"], expect_stream);
                if expect_stream {
                    assert_eq!(parsed["stream_options"]["include_usage"], true);
                } else {
                    assert!(parsed.get("stream_options").is_none());
                    assert!(parsed["messages"][0]["content"]
                        .as_str()
                        .unwrap()
                        .contains("without ::: markers"));
                }
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",
                    response.len()
                )
                .unwrap();
            }
        });
        let mut cfg = config(format!("http://{address}"), "openai");
        cfg.auth_method = "none".into();
        cfg.model = "qwen3-vl:4b-instruct".into();
        let profile = Profile {
            active: true,
            config: cfg.clone(),
            key: String::new(),
        };
        let mut metrics = StreamMetrics::default();
        let mut emitted = String::new();
        let started = Instant::now();
        let result = complete(
            &profile,
            json!({"model":"qwen3-vl:4b-instruct","messages":[{"role":"system","content":"Hi"},{"role":"user","content":"test"}]}),
            Duration::from_secs(5),
            &mut metrics,
            |text| {
                emitted.push_str(text);
                Ok(())
            },
            || Ok(()),
            || {},
        )
        .await
        .unwrap();
        assert_eq!(result, "Hallo! Wie kann ich helfen?");
        assert_eq!(emitted, "Hallo! Wie kann ich helfen?");
        let m = metrics.to_json(&cfg, "low", started, &emitted);
        assert_eq!(m["model"], "qwen3-vl:4b-instruct");
        assert_eq!(m["provider"], "Ollama");
        assert_eq!(m["inputTokens"], 62);
        assert_eq!(m["cachedTokens"], 10);
        assert_eq!(m["outputTokens"], 14);
        assert_eq!(m["totalTokens"], 76);
        assert_eq!(m["outputTokensPerSec"], 56.0);
        assert_eq!(m["promptEvalMs"], 121);
        assert_eq!(m["promptTokensPerSec"], 514.5);
        assert_eq!(m["msPerToken"], 17.9);
        assert_eq!(m["retries"], 1);
        worker.join().unwrap();
    }

    #[tokio::test]
    async fn openai_stream_options_400_falls_back_cleanly() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let worker = std::thread::spawn(move || {
            let responses = [
                ("400 Bad Request", "application/json", r#"{"error":"unknown field stream_options"}"#),
                ("200 OK", "text/event-stream", "data: {\"model\":\"local-m\",\"choices\":[{\"delta\":{\"content\":\"OK\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n"),
            ];
            for (idx, (status, kind, body)) in responses.into_iter().enumerate() {
                let (mut socket, _) = listener.accept().unwrap();
                socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut reader = BufReader::new(&mut socket);
                let mut size = 0;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line.trim().is_empty() {
                        break;
                    }
                    if let Some(len) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        size = len.trim().parse::<usize>().unwrap();
                    }
                }
                let mut req_body = vec![0; size];
                reader.read_exact(&mut req_body).unwrap();
                let parsed: Value = serde_json::from_slice(&req_body).unwrap();
                if idx == 0 {
                    assert!(parsed.get("stream_options").is_some());
                } else {
                    assert!(parsed.get("stream_options").is_none());
                }
                write!(
                    socket,
                    "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let mut cfg = config(format!("http://{address}"), "openai");
        cfg.auth_method = "none".into();
        let profile = Profile {
            active: true,
            config: cfg,
            key: String::new(),
        };
        let mut metrics = StreamMetrics::default();
        let mut emitted = String::new();
        complete(
            &profile,
            json!({"model":"local-m","messages":[{"role":"user","content":"hi"}]}),
            Duration::from_secs(5),
            &mut metrics,
            |t| {
                emitted.push_str(t);
                Ok(())
            },
            || Ok(()),
            || {},
        )
        .await
        .unwrap();
        assert_eq!(emitted, "OK");
        assert_eq!(metrics.retries, 1);
        worker.join().unwrap();
    }

    #[tokio::test]
    async fn reasoning_only_model_falls_back_gracefully() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let worker = std::thread::spawn(move || {
            let sse = "data: {\"model\":\"thinker\",\"choices\":[{\"delta\":{\"content\":\"\",\"reasoning\":\"Thinking answer\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
            let json_body = r#"{"model":"thinker","choices":[{"message":{"role":"assistant","content":"","reasoning":"Thinking answer"},"finish_reason":"stop"}]}"#;
            for (kind, body) in [("text/event-stream", sse), ("application/json", json_body)] {
                let (mut socket, _) = listener.accept().unwrap();
                socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut reader = BufReader::new(&mut socket);
                let mut size = 0;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line.trim().is_empty() {
                        break;
                    }
                    if let Some(len) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        size = len.trim().parse::<usize>().unwrap();
                    }
                }
                let mut req_body = vec![0; size];
                reader.read_exact(&mut req_body).unwrap();
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let mut cfg = config(format!("http://{address}"), "openai");
        cfg.auth_method = "none".into();
        let profile = Profile {
            active: true,
            config: cfg,
            key: String::new(),
        };
        let mut metrics = StreamMetrics::default();
        let mut emitted = String::new();
        complete(
            &profile,
            json!({"model":"thinker","messages":[{"role":"user","content":"hi"}]}),
            Duration::from_secs(5),
            &mut metrics,
            |t| {
                emitted.push_str(t);
                Ok(())
            },
            || Ok(()),
            || {},
        )
        .await
        .unwrap();
        assert_eq!(emitted, "Thinking answer");
        assert!(metrics.used_reasoning_fallback);
        assert!(metrics.reasoning_chars > 0);
        worker.join().unwrap();
    }

    #[tokio::test]
    async fn anthropic_stream_collects_model_and_usage_metrics() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let body = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"model\":\"claude-local\",\"usage\":{\"input_tokens\":15,\"cache_read_input_tokens\":5,\"output_tokens\":0}}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"hmm\"}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Hallo!\"}}\n\n",
            "event: message_delta\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":4}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n"
        );
        let worker = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut req = [0; 1024];
            let _ = socket.read(&mut req);
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        let response = reqwest::get(url).await.unwrap();
        let mut metrics = StreamMetrics::default();
        let mut text = String::new();
        stream_response(
            response,
            "anthropic",
            &mut metrics,
            |part| {
                text.push_str(part);
                Ok(())
            },
            |_| {},
            || Ok(()),
        )
        .await
        .unwrap();
        assert_eq!(text, "Hallo!");
        assert_eq!(metrics.model.as_deref(), Some("claude-local"));
        assert_eq!(metrics.response_id.as_deref(), Some("msg_1"));
        assert_eq!(metrics.input_tokens, Some(15));
        assert_eq!(metrics.cached_tokens, Some(5));
        assert_eq!(metrics.output_tokens, Some(4));
        assert_eq!(metrics.finish_reason.as_deref(), Some("end_turn"));
        assert_eq!(metrics.reasoning_chars, 3);
        worker.join().unwrap();
    }

    #[tokio::test]
    #[ignore = "requires running local Ollama on localhost:11434"]
    async fn live_ollama_all_models_reply_with_metrics() {
        for model_name in ["qwen3-vl:4b-instruct", "artex-qwen:latest", "qwen3-vl:8b-instruct"] {
            let cfg = GatewayConfig {
                format: "openai".into(),
                url: "http://localhost:11434".into(),
                model: model_name.into(),
                auth_method: "none".into(),
                auth_header_name: String::new(),
                models: vec![],
                discover: false,
            };
            let profile = Profile {
                active: true,
                config: cfg.clone(),
                key: String::new(),
            };
            let history = vec![
                message("user", "test".into(), json!("test"), false),
                message("assistant", ":::  \n:::".into(), json!(":::  \n:::"), false),
                message("user", "Sag kurz Hallo auf Deutsch.".into(), json!("Sag kurz Hallo auf Deutsch."), false),
            ];
            let body = request_body(&cfg, &history, "low", "Sag kurz Hallo auf Deutsch.");
            let started = Instant::now();
            let mut metrics = StreamMetrics::default();
            let mut emitted = String::new();
            let answer = complete(
                &profile,
                body,
                Duration::from_secs(60),
                &mut metrics,
                |text| {
                    emitted.push_str(text);
                    Ok(())
                },
                || Ok(()),
                || {},
            )
            .await
            .unwrap_or_else(|e| panic!("Ollama model {model_name} failed: {e}"));
            let m = metrics.to_json(&cfg, "low", started, &answer);
            println!("LIVE {model_name}: reply={answer:?} metrics={m}");
            assert!(has_meaningful_reply(&answer), "{model_name} produced empty/protocol-only reply: {answer:?}");
            assert_eq!(m["model"], model_name);
            assert!(m["inputTokens"].as_u64().is_some_and(|n| n > 0), "{model_name} missing inputTokens: {m}");
            assert!(m["outputTokens"].as_u64().is_some_and(|n| n > 0), "{model_name} missing outputTokens: {m}");
            assert!(m["outputTokensPerSec"].as_f64().is_some_and(|n| n > 0.0), "{model_name} missing outputTokensPerSec: {m}");
            assert!(m["ttftMs"].as_u64().is_some(), "{model_name} missing ttftMs: {m}");
        }
    }

    #[tokio::test]
    #[ignore = "requires running local Ollama on localhost:11434"]
    async fn live_ollama_context_limit_detected() {
        let cfg = GatewayConfig {
            format: "openai".into(),
            url: "http://localhost:11434".into(),
            model: "qwen3-vl:8b-instruct".into(),
            auth_method: "none".into(),
            auth_header_name: String::new(),
            models: vec![],
            discover: false,
        };
        let limit = context_limit(&cfg, "gateway/model/qwen3-vl:8b-instruct").await;
        println!("LIVE context_limit(qwen3-vl:8b-instruct) = {limit:?}");
        assert!(limit.is_some_and(|n| n >= 2048), "Expected valid Ollama context limit, got {limit:?}");
    }

    #[test]
    fn ollama_model_name_matching_handles_latest_suffix() {
        assert!(ollama_model_matches("artex-qwen:latest", "artex-qwen"));
        assert!(ollama_model_matches("artex-qwen", "artex-qwen:latest"));
        assert!(ollama_model_matches("qwen3-vl:8b-instruct", "qwen3-vl:8b-instruct"));
        assert!(!ollama_model_matches("qwen3-vl:4b-instruct", "qwen3-vl:8b-instruct"));
    }
}
