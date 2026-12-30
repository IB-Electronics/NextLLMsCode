use std::{fs, io::Write, path::Path};

use rand::{rngs::OsRng, RngCore};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};

const HEADER: &[u8] = b"NLC-CHAT\x01";
const STORAGE_ERROR: &str = "Lokaler Chat-Speicher nicht verfügbar.";
const KEY_ERROR: &str = "Der Schlüssel für lokale Chats ist nicht verfügbar.";
const OPEN_ERROR: &str = "Die lokale Chat-Datei konnte nicht entschlüsselt werden.";
#[cfg(not(test))]
static KEY_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(not(test))]
fn key(create: bool) -> Result<LessSafeKey, String> {
    if !cfg!(any(target_os = "windows", target_os = "macos")) {
        return Err(KEY_ERROR.into());
    }
    let _guard = KEY_LOCK.lock().map_err(|_| KEY_ERROR)?;
    let entry = keyring::Entry::new("de.nextllms.code", "local-chat-encryption-v1")
        .map_err(|_| KEY_ERROR)?;
    let bytes = match entry.get_secret() {
        Ok(bytes) => bytes,
        Err(keyring::Error::NoEntry) if create => {
            let mut secret = vec![0; 32];
            OsRng.try_fill_bytes(&mut secret).map_err(|_| KEY_ERROR)?;
            entry.set_secret(&secret).map_err(|_| KEY_ERROR)?;
            secret
        }
        Err(_) => return Err(KEY_ERROR.into()),
    };
    make_key(&bytes)
}

fn make_key(bytes: &[u8]) -> Result<LessSafeKey, String> {
    UnboundKey::new(&AES_256_GCM, bytes)
        .map(LessSafeKey::new)
        .map_err(|_| KEY_ERROR.into())
}

#[cfg(test)]
fn key(_create: bool) -> Result<LessSafeKey, String> {
    make_key(&[42; 32])
}

fn seal(scope: &str, plaintext: &[u8]) -> Result<Vec<u8>, String> {
    let mut nonce = [0; 12];
    OsRng
        .try_fill_bytes(&mut nonce)
        .map_err(|_| STORAGE_ERROR)?;
    let mut body = plaintext.to_vec();
    key(true)?
        .seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(scope.as_bytes()),
            &mut body,
        )
        .map_err(|_| STORAGE_ERROR)?;
    let mut envelope = HEADER.to_vec();
    envelope.extend_from_slice(&nonce);
    envelope.extend_from_slice(&body);
    Ok(envelope)
}

pub fn decode<T: serde::de::DeserializeOwned>(
    scope: &str,
    mut data: Vec<u8>,
) -> Result<(T, Option<Vec<u8>>), String> {
    if data.starts_with(HEADER) {
        let body = &mut data[HEADER.len()..];
        let nonce = Nonce::try_assume_unique_for_key(body.get(..12).ok_or(OPEN_ERROR)?)
            .map_err(|_| OPEN_ERROR)?;
        let plaintext = key(false)?
            .open_in_place(nonce, Aad::from(scope.as_bytes()), &mut body[12..])
            .map_err(|_| OPEN_ERROR)?;
        let value = serde_json::from_slice(plaintext).map_err(|_| OPEN_ERROR)?;
        Ok((value, None))
    } else {
        let value = serde_json::from_slice(&data).map_err(|_| "Chat-Datei ist beschädigt.")?;
        Ok((value, Some(data)))
    }
}

pub fn save(path: &Path, scope: &str, plaintext: &[u8], replace: bool) -> Result<(), String> {
    let data = seal(scope, plaintext)?;
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().ok_or(STORAGE_ERROR)?)
        .map_err(|_| STORAGE_ERROR)?;
    temp.write_all(&data)
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|_| STORAGE_ERROR)?;
    if replace {
        temp.persist(path).map_err(|_| STORAGE_ERROR)?;
    } else {
        temp.persist_noclobber(path).map_err(|_| STORAGE_ERROR)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypted_chat_rejects_tampering_and_cross_chat_replacement() {
        let plain = br#"{"text":"private chat"}"#;
        let mut data = seal("account/chat", plain).unwrap();
        assert_ne!(data, seal("account/chat", plain).unwrap());
        assert!(!data.windows(plain.len()).any(|window| window == plain));
        assert_eq!(
            decode::<serde_json::Value>("account/chat", data.clone())
                .unwrap()
                .0["text"],
            "private chat"
        );
        assert!(decode::<serde_json::Value>("account/other", data.clone()).is_err());
        *data.last_mut().unwrap() ^= 1;
        assert!(decode::<serde_json::Value>("account/chat", data).is_err());
    }
}
