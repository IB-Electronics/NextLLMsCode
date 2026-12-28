use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, io::Read, sync::Mutex};

const MAX_FILE: usize = 5 * 1024 * 1024;
const MAX_TOTAL: usize = 10 * 1024 * 1024;
const MAX_FILES: usize = 10;

#[derive(Default)]
pub struct Attachments(Mutex<HashMap<String, File>>);
impl Attachments {
    pub fn stats(&self) -> Result<(usize, u64), String> {
        let files = self.0.lock().map_err(|_| "Anhänge sind nicht verfügbar")?;
        Ok((files.len(), files.values().map(|file| file.bytes.len() as u64).sum()))
    }

    pub fn clear_all(&self) -> Result<u64, String> {
        let mut files = self.0.lock().map_err(|_| "Anhänge sind nicht verfügbar")?;
        let bytes = files.values().map(|file| file.bytes.len() as u64).sum();
        files.clear();
        Ok(bytes)
    }
}
#[derive(Clone)]
struct File { name: String, mime: String, bytes: Vec<u8> }
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentInfo {
    id: String,
    name: String,
    size: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    preview_url: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ModelAttachment {
    pub name: String,
    pub mime: String,
    pub data: String,
}

pub fn model_attachments(state: &Attachments, ids: &[String]) -> Result<Vec<ModelAttachment>, String> {
    use base64::engine::general_purpose::STANDARD;
    gateway_files(state, ids)?.into_iter().map(|(name, mime, bytes)| {
        if name.is_empty() || name.len() > 180 || name.chars().any(|c| c.is_control() || c == '/' || c == '\\') {
            return Err("Ungültiger Dateiname".into());
        }
        match mime.as_str() {
            "image/png" | "image/jpeg" | "image/webp" => (),
            "text/plain" => {
                if bytes.len() > 200_000 || std::str::from_utf8(&bytes).is_err() {
                    return Err("Textanhänge müssen UTF-8 sein und dürfen höchstens 200 KB groß sein.".into());
                }
            }
            _ => return Err("Dieses Modell unterstützt in der App nur Text- und Bildanhänge.".into()),
        }
        Ok(ModelAttachment { name, mime, data: STANDARD.encode(bytes) })
    }).collect()
}

impl File {
    fn info(&self, id: String) -> AttachmentInfo {
        use base64::engine::general_purpose::STANDARD;
        let preview_url = matches!(self.mime.as_str(), "image/png" | "image/jpeg" | "image/webp")
            .then(|| format!("data:{};base64,{}", self.mime, STANDARD.encode(&self.bytes)));
        AttachmentInfo { id, name: self.name.clone(), size: self.bytes.len(), preview_url }
    }
}

pub fn stage_image(state: &Attachments, name: String, data: String) -> Result<AttachmentInfo, String> {
    use base64::engine::general_purpose::STANDARD;
    let lower_name = name.to_ascii_lowercase();
    if name.len() > 180 || ![".png", ".jpg", ".jpeg", ".webp"].iter().any(|suffix| lower_name.ends_with(suffix)) {
        return Err("Ungültiger Bildname".into());
    }
    if data.len() > (MAX_FILE + 2) / 3 * 4 { return Err("Bild ist größer als 5 MB".into()); }
    let bytes = STANDARD.decode(data).map_err(|_| "Ungültige Bilddaten")?;
    if bytes.is_empty() || bytes.len() > MAX_FILE { return Err("Bild muss kleiner als 5 MB sein".into()); }
    let mime = mime(&name, &bytes);
    if !["image/png", "image/jpeg", "image/webp"].contains(&mime) { return Err("Nur PNG-, JPEG- und WebP-Bilder werden unterstützt".into()); }
    let mut files = state.0.lock().map_err(|_| "Dateiauswahl nicht verfügbar")?;
    if files.len() >= MAX_FILES || files.values().map(|f| f.bytes.len()).sum::<usize>() + bytes.len() > MAX_TOTAL {
        return Err("Höchstens zehn Dateien und insgesamt 10 MB auswählen".into());
    }
    let mut random = [0u8; 24]; OsRng.fill_bytes(&mut random);
    let id = URL_SAFE_NO_PAD.encode(random);
    let file = File { name, mime: mime.to_string(), bytes };
    let info = file.info(id.clone());
    files.insert(id, file);
    Ok(info)
}

fn mime(name: &str, bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") { return "image/png"; }
    if bytes.starts_with(b"\xff\xd8\xff") { return "image/jpeg"; }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" { return "image/webp"; }
    if bytes.starts_with(b"%PDF-") { return "application/pdf"; }
    match name.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "txt" | "md" | "js" | "ts" | "rs" | "py" | "html" | "css" | "json" | "csv" => "text/plain",
        _ => "application/octet-stream",
    }
}

pub fn choose(state: &Attachments) -> Result<Vec<AttachmentInfo>, String> {
    let Some(paths) = rfd::FileDialog::new().pick_files() else { return Ok(Vec::new()); };
    if paths.len() > MAX_FILES { return Err("Höchstens zehn Dateien auswählen".into()); }
    let mut selected = Vec::new();
    for path in paths {
        let name = path.file_name().and_then(|s| s.to_str()).ok_or("Ungültiger Dateiname")?.to_string();
        let file = std::fs::File::open(&path).map_err(|_| "Datei konnte nicht geöffnet werden")?;
        let mut bytes = Vec::new();
        file.take((MAX_FILE + 1) as u64).read_to_end(&mut bytes).map_err(|_| "Datei konnte nicht gelesen werden")?;
        if bytes.is_empty() || bytes.len() > MAX_FILE { return Err("Dateien müssen zwischen 1 Byte und 5 MB groß sein".into()); }
        let mime = mime(&name, &bytes).to_string();
        selected.push(File { name, mime, bytes });
    }
    let mut files = state.0.lock().map_err(|_| "Dateiauswahl nicht verfügbar")?;
    if files.len() + selected.len() > MAX_FILES || files.values().map(|f| f.bytes.len()).sum::<usize>() + selected.iter().map(|f| f.bytes.len()).sum::<usize>() > MAX_TOTAL {
        return Err("Höchstens zehn Dateien und insgesamt 10 MB auswählen".into());
    }
    let mut result = Vec::new();
    for file in selected {
        let mut random = [0u8; 24]; OsRng.fill_bytes(&mut random);
        let id = URL_SAFE_NO_PAD.encode(random);
        result.push(file.info(id.clone()));
        files.insert(id, file);
    }
    Ok(result)
}

pub fn remove(state: &Attachments, id: &str) -> Result<(), String> {
    state.0.lock().map_err(|_| "Dateiauswahl nicht verfügbar")?.remove(id); Ok(())
}

pub fn gateway_files(state: &Attachments, ids: &[String]) -> Result<Vec<(String, String, Vec<u8>)>, String> {
    let files = state.0.lock().map_err(|_| "Dateiauswahl nicht verfügbar")?;
    if ids.len() > MAX_FILES || ids.iter().collect::<std::collections::HashSet<_>>().len() != ids.len() {
        return Err("Ungültige Dateiauswahl".into());
    }
    ids.iter().map(|id| {
        let file = files.get(id).ok_or("Datei nicht mehr ausgewählt".to_owned())?;
        Ok((file.name.clone(), file.mime.clone(), file.bytes.clone()))
    }).collect()
}

pub fn upload(state: &Attachments, chat_id: &str, ids: &[String]) -> Result<Vec<String>, String> {
    use base64::engine::general_purpose::STANDARD;
    if ids.is_empty() || ids.len() > MAX_FILES || ids.iter().collect::<std::collections::HashSet<_>>().len() != ids.len() {
        return Err("Ungültige Dateiauswahl".into());
    }
    let files = {
        let guard = state.0.lock().map_err(|_| "Dateiauswahl nicht verfügbar")?;
        ids.iter().map(|id| guard.get(id).cloned().ok_or("Datei nicht mehr ausgewählt".to_string())).collect::<Result<Vec<_>, _>>()?
    };
    let payload: Vec<_> = files.iter().map(|f| serde_json::json!({ "name": f.name, "mime": f.mime, "data": STANDARD.encode(&f.bytes) })).collect();
    let response = crate::auth::upload_files(chat_id, payload)?;
    let uploaded = response.get("files").and_then(|v| v.as_array()).ok_or("Ungültige Upload-Antwort")?;
    let uploaded_ids = uploaded.iter().map(|v| v.get("id").and_then(|v| v.as_str()).map(str::to_owned).ok_or("Ungültige Upload-Antwort".to_string())).collect::<Result<Vec<_>, _>>()?;
    if uploaded_ids.len() != ids.len() { return Err("Upload nicht vollständig".into()); }
    let mut guard = state.0.lock().map_err(|_| "Dateiauswahl nicht verfügbar")?;
    for id in ids { guard.remove(id); }
    Ok(uploaded_ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gateway_rejects_duplicate_attachment_ids() {
        let state = Attachments::default();
        let image = stage_image(&state, "test.png".into(), "iVBORw0KGgo=".into()).unwrap();
        assert!(gateway_files(&state, &[image.id.clone(), image.id]).is_err());
    }

    #[test]
    fn account_attachments_validate_and_encode_before_send() {
        let state = Attachments::default();
        let image = stage_image(&state, "test.png".into(), "iVBORw0KGgo=".into()).unwrap();
        let encoded = model_attachments(&state, &[image.id]).unwrap();
        assert_eq!(encoded[0].mime, "image/png");
        assert_eq!(encoded[0].data, "iVBORw0KGgo=");
        state.0.lock().unwrap().insert("text".into(), File { name: "bad.txt".into(), mime: "text/plain".into(), bytes: vec![0xff] });
        assert!(model_attachments(&state, &["text".into()]).is_err());
        state.0.lock().unwrap().insert("pdf".into(), File { name: "file.pdf".into(), mime: "application/pdf".into(), bytes: b"%PDF-".to_vec() });
        assert!(model_attachments(&state, &["pdf".into()]).is_err());
    }
}
