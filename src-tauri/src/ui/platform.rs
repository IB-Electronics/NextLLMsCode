use super::*;
use global_hotkey::{hotkey::HotKey, GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem},
    TrayIcon, TrayIconBuilder, TrayIconEvent,
};
use windows_sys::Win32::{Foundation::*, System::Threading::*};
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "NextLLMs Code";
const INSTANCE: &[u8] = b"Local\\de.nextllms.code.native.open\0";
pub fn instance(offline: bool) -> Option<usize> {
    if offline {
        return Some(0);
    }
    unsafe {
        let h = CreateEventA(std::ptr::null(), 0, 0, INSTANCE.as_ptr());
        if h.is_null() {
            return None;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            SetEvent(h);
            CloseHandle(h);
            None
        } else {
            Some(h as usize)
        }
    }
}
fn build_chime_wav() -> Vec<u8> {
    const SAMPLE_RATE: u32 = 44_100;
    let duration_s = 0.42f32;
    let num_samples = (SAMPLE_RATE as f32 * duration_s) as usize;
    let data_bytes = (num_samples * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // Mono
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes()); // Byte rate
    wav.extend_from_slice(&2u16.to_le_bytes()); // Block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // Bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());

    let tau = std::f32::consts::TAU;
    for i in 0..num_samples {
        let t = i as f32 / SAMPLE_RATE as f32;
        let mut s = 0.0f32;
        // Note 1: soft E6 harmonic chime
        if t < 0.28 {
            let env = (t / 0.008).min(1.0) * (-t * 14.0).exp();
            s += env * ((tau * 1318.5 * t).sin() + 0.18 * (tau * 2637.0 * t).sin());
        }
        // Note 2: overlapping warm B6 chime
        let t2 = t - 0.09;
        if t2 >= 0.0 {
            let env = (t2 / 0.008).min(1.0) * (-t2 * 9.5).exp();
            s += env * (0.95 * (tau * 1975.5 * t2).sin() + 0.14 * (tau * 3951.0 * t2).sin());
        }
        let sample = (s * 0.24).clamp(-0.95, 0.95);
        wav.extend_from_slice(&((sample * i16::MAX as f32) as i16).to_le_bytes());
    }
    wav
}

pub fn sound() {
    use std::sync::OnceLock;
    static CHIME_WAV: OnceLock<Vec<u8>> = OnceLock::new();
    let wav = CHIME_WAV.get_or_init(build_chime_wav);
    unsafe {
        windows_sys::Win32::Media::Audio::PlaySoundW(
            wav.as_ptr() as *const u16,
            std::ptr::null_mut(),
            windows_sys::Win32::Media::Audio::SND_MEMORY
                | windows_sys::Win32::Media::Audio::SND_ASYNC
                | windows_sys::Win32::Media::Audio::SND_NODEFAULT,
        );
    }
}
pub fn startup(enable: Option<bool>) -> Result<bool, String> {
    let key = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let (key, _) = key.create_subkey(RUN).map_err(|e| e.to_string())?;
    if let Some(on) = enable {
        if on {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            key.set_value(NAME, &format!("\"{}\"", exe.display()))
                .map_err(|e| e.to_string())?
        } else if key.get_value::<String, _>(NAME).is_ok() {
            key.delete_value(NAME).map_err(|e| e.to_string())?
        }
    }
    Ok(key.get_value::<String, _>(NAME).is_ok())
}
fn make_tray(app: &AppHandle) -> Option<TrayIcon> {
    let menu = Menu::new();
    menu.append(&MenuItem::with_id("show", NAME, true, None))
        .ok()?;
    menu.append(&MenuItem::with_id(
        "exit",
        match sys_locale::get_locale()
            .unwrap_or_default()
            .split('-')
            .next()
        {
            Some("de") => "Beenden",
            Some("tr") => "Çıkış",
            _ => "Quit",
        },
        true,
        None,
    ))
    .ok()?;
    let a = app.clone();
    MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
        let _ = a.emit(
            if e.id.as_ref() == "exit" {
                "exit"
            } else {
                "show"
            },
            (),
        );
    }));
    let a = app.clone();
    TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
        if matches!(
            e,
            TrayIconEvent::Click {
                button: tray_icon::MouseButton::Left,
                button_state: tray_icon::MouseButtonState::Up,
                ..
            }
        ) {
            let _ = a.emit("show", ());
        }
    }));
    let img = image::load_from_memory(include_bytes!("../../icons/icon.png"))
        .ok()?
        .thumbnail(48, 48)
        .to_rgba8();
    let icon = tray_icon::Icon::from_rgba(img.to_vec(), img.width(), img.height()).ok()?;
    TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_icon(icon)
        .with_tooltip(NAME)
        .build()
        .ok()
}
pub struct Platform {
    tray: Option<TrayIcon>,
    manager: Option<GlobalHotKeyManager>,
    registered: Option<HotKey>,
    pub shortcut: String,
    pub startup: bool,
    pub approvals: Receiver<tools::Approval>,
    pub sender: std::sync::mpsc::Sender<tools::Approval>,
}
impl Platform {
    pub fn new(app: &AppHandle, offline: bool) -> Self {
        let (sender, approvals) = std::sync::mpsc::channel();
        let mut p = Self {
            tray: None,
            manager: None,
            registered: None,
            shortcut: String::new(),
            startup: false,
            approvals,
            sender,
        };
        if offline {
            return p;
        }
        p.startup = startup(None).unwrap_or_default();
        p.tray = make_tray(app);
        let a = app.clone();
        std::thread::spawn(move || unsafe {
            let h = OpenEventA(SYNCHRONIZATION_SYNCHRONIZE, 0, INSTANCE.as_ptr());
            if !h.is_null() {
                while WaitForSingleObject(h, INFINITE) == WAIT_OBJECT_0 {
                    if a.emit("show", ()).is_err() {
                        break;
                    }
                }
                CloseHandle(h);
            }
        });
        let a = app.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
            if e.state == HotKeyState::Pressed {
                let _ = a.emit("quick", ());
            }
        }));
        p.manager = GlobalHotKeyManager::new().ok();
        p.shortcut = quick_shortcut_path(app)
            .ok()
            .and_then(|path| fs::read_to_string(path).ok())
            .unwrap_or_else(|| "Ctrl+Alt+Space".into())
            .trim()
            .to_owned();
        p.registered = p
            .shortcut
            .parse()
            .ok()
            .filter(|key| p.manager.as_ref().is_some_and(|m| m.register(*key).is_ok()));
        p
    }
    pub fn can_hide(&self) -> bool {
        self.tray.is_some()
    }
    pub fn set_shortcut(&mut self, app: &AppHandle, next: String) -> Result<(), String> {
        let manager = self.manager.as_ref().ok_or("Hotkey")?;
        let key = if next.is_empty() {
            None
        } else {
            Some(next.parse::<HotKey>().map_err(|e| e.to_string())?)
        };
        if self.registered == key && self.shortcut == next {
            return Ok(());
        }
        if let Some(k) = key {
            manager.register(k).map_err(|e| e.to_string())?
        }
        if let Err(e) = save_quick_shortcut(&quick_shortcut_path(app)?, &next) {
            if let Some(k) = key {
                let _ = manager.unregister(k);
            }
            return Err(e.to_string());
        }
        if let Some(k) = self.registered {
            let _ = manager.unregister(k);
        }
        self.shortcut = next;
        self.registered = key;
        Ok(())
    }
}
