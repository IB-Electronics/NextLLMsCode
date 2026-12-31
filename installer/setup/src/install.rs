use crate::net::parse_semver;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegOpenKeyExW,
    RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE,
    REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
use windows::Win32::UI::Shell::{
    IShellLinkW, SHGetKnownFolderPath, ShellLink, FOLDERID_Desktop, FOLDERID_Programs,
    KF_FLAG_DEFAULT,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

pub const DEFAULT_PRODUCT: &str = "NextLLMs Code";
pub const APP_EXE_NAME: &str = "nextllms-code.exe";
pub const UNINSTALLER_NAME: &str = "Uninstaller.exe";
pub const EXIT_DOWNGRADE_BLOCKED: i32 = 3;

#[derive(Debug, Clone, Default)]
pub struct CliArgs {
    pub silent: bool,
    pub update: bool,
    pub uninstall: bool,
    pub force: bool,
    pub no_launch: bool,
    pub wait_pid: Option<u32>,
    pub payload: Option<PathBuf>,
    pub version: Option<String>,
    pub product: String,
    pub screenshot_dir: Option<PathBuf>,
}

impl CliArgs {
    pub fn parse_from_iter<I, S>(iter: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut out = CliArgs {
            product: DEFAULT_PRODUCT.to_string(),
            ..Default::default()
        };
        for raw in iter {
            let arg = raw.as_ref().trim();
            let upper = arg.to_ascii_uppercase();
            if upper == "/S" || upper == "--SILENT" || upper == "-S" {
                out.silent = true;
            } else if upper == "/UPDATE" || upper == "--UPDATE" {
                out.update = true;
            } else if upper == "/UNINSTALL" || upper == "--UNINSTALL" {
                out.uninstall = true;
            } else if upper == "/FORCE" || upper == "--FORCE" {
                out.force = true;
            } else if upper == "/NOLAUNCH" || upper == "--NOLAUNCH" {
                out.no_launch = true;
            } else if let Some(val) = strip_prefix_ci(arg, "/WAITPID=") {
                out.wait_pid = val.parse().ok();
            } else if let Some(val) = strip_prefix_ci(arg, "/PAYLOAD=") {
                out.payload = Some(PathBuf::from(val.trim_matches('"')));
            } else if let Some(val) = strip_prefix_ci(arg, "/VERSION=") {
                out.version = Some(val.trim_matches('"').to_string());
            } else if let Some(val) = strip_prefix_ci(arg, "/PRODUCT=") {
                let p = val.trim_matches('"').trim();
                if !p.is_empty() {
                    out.product = p.to_string();
                }
            } else if let Some(val) = strip_prefix_ci(arg, "/SCREENSHOT=") {
                let p = val.trim_matches('"').trim();
                if !p.is_empty() {
                    out.screenshot_dir = Some(PathBuf::from(p));
                }
            }
        }
        out
    }

    pub fn from_env() -> Self {
        Self::parse_from_iter(std::env::args().skip(1))
    }
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn install_dir(product: &str) -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("Programs").join(product)
}

pub fn uninstall_key_path(product: &str) -> String {
    format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{product}")
}

fn known_folder(id: &windows::core::GUID) -> Option<PathBuf> {
    unsafe {
        let pwstr = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = pwstr.to_string().ok()?;
        windows::Win32::System::Com::CoTaskMemFree(Some(pwstr.as_ptr() as *const core::ffi::c_void));
        Some(PathBuf::from(s))
    }
}

pub fn start_menu_link(product: &str) -> Option<PathBuf> {
    Some(known_folder(&FOLDERID_Programs)?.join(format!("{product}.lnk")))
}

pub fn desktop_link(product: &str) -> Option<PathBuf> {
    Some(known_folder(&FOLDERID_Desktop)?.join(format!("{product}.lnk")))
}

#[derive(Debug, Clone)]
pub struct ExistingInstall {
    pub dir: PathBuf,
    pub exe_path: PathBuf,
    pub version: Option<String>,
}

pub fn detect_existing(product: &str) -> Option<ExistingInstall> {
    let dir = install_dir(product);
    let exe_path = dir.join(APP_EXE_NAME);
    let reg_ver = read_reg_sz(&uninstall_key_path(product), "DisplayVersion");
    if exe_path.exists() || reg_ver.is_some() {
        Some(ExistingInstall {
            dir,
            exe_path,
            version: reg_ver,
        })
    } else {
        None
    }
}

fn read_reg_sz(subkey: &str, name: &str) -> Option<String> {
    let key_w = wide_null(subkey);
    let val_w = wide_null(name);
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(key_w.as_ptr()),
            Some(0),
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return None;
        }
        let mut size: u32 = 0;
        let _ = RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            None,
            None,
            Some(&mut size),
        );
        if size < 2 {
            let _ = RegCloseKey(hkey);
            return None;
        }
        let mut buf = vec![0u16; (size as usize + 1) / 2];
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            None,
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut size),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if !ok {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let s = String::from_utf16_lossy(&buf[..end]);
        (!s.trim().is_empty()).then_some(s)
    }
}

fn write_reg_sz(hkey: HKEY, name: &str, value: &str) -> Result<(), String> {
    let name_w = wide_null(name);
    let val_w = wide_null(value);
    let bytes = unsafe {
        std::slice::from_raw_parts(val_w.as_ptr() as *const u8, val_w.len() * 2)
    };
    let err = unsafe { RegSetValueExW(hkey, PCWSTR(name_w.as_ptr()), Some(0), REG_SZ, Some(bytes)) };
    if err.is_ok() {
        Ok(())
    } else {
        Err(format!("Registry-Fehler ({name}): {:?}", err))
    }
}

fn write_reg_dword(hkey: HKEY, name: &str, value: u32) -> Result<(), String> {
    let name_w = wide_null(name);
    let bytes = value.to_le_bytes();
    let err = unsafe { RegSetValueExW(hkey, PCWSTR(name_w.as_ptr()), Some(0), REG_DWORD, Some(&bytes)) };
    if err.is_ok() {
        Ok(())
    } else {
        Err(format!("Registry-Fehler ({name}): {:?}", err))
    }
}

fn register_uninstall(product: &str, dir: &Path, version: &str) -> Result<(), String> {
    let key_w = wide_null(&uninstall_key_path(product));
    let exe = dir.join(APP_EXE_NAME);
    let uninst = dir.join(UNINSTALLER_NAME);
    unsafe {
        let mut hkey = HKEY::default();
        let err = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(key_w.as_ptr()),
            Some(0),
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        );
        if err.is_err() {
            return Err(format!("Uninstall-Eintrag konnte nicht erstellt werden: {:?}", err));
        }
        let res = (|| {
            write_reg_sz(hkey, "DisplayName", product)?;
            write_reg_sz(hkey, "DisplayVersion", version)?;
            write_reg_sz(hkey, "Publisher", "NextLLMs")?;
            write_reg_sz(hkey, "InstallLocation", &dir.to_string_lossy())?;
            write_reg_sz(hkey, "DisplayIcon", &format!("{},0", exe.to_string_lossy()))?;
            write_reg_sz(
                hkey,
                "UninstallString",
                &format!("\"{}\" /UNINSTALL /PRODUCT=\"{product}\"", uninst.to_string_lossy()),
            )?;
            write_reg_sz(
                hkey,
                "QuietUninstallString",
                &format!(
                    "\"{}\" /UNINSTALL /S /PRODUCT=\"{product}\"",
                    uninst.to_string_lossy()
                ),
            )?;
            write_reg_sz(hkey, "URLInfoAbout", "https://nextllms.de")?;
            write_reg_dword(hkey, "NoModify", 1)?;
            write_reg_dword(hkey, "NoRepair", 1)?;
            Ok(())
        })();
        let _ = RegCloseKey(hkey);
        res
    }
}

pub fn create_shortcut(target: &Path, link_path: &Path, desc: &str) -> Result<(), String> {
    let target_w = wide_null(&target.to_string_lossy());
    let work_w = wide_null(
        &target
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_string_lossy(),
    );
    let desc_w = wide_null(desc);
    let link_w = wide_null(&link_path.to_string_lossy());
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = (|| -> Result<(), String> {
            let shell_link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("Verknüpfung fehlgeschlagen: {e}"))?;
            shell_link
                .SetPath(PCWSTR(target_w.as_ptr()))
                .map_err(|e| e.to_string())?;
            shell_link
                .SetWorkingDirectory(PCWSTR(work_w.as_ptr()))
                .map_err(|e| e.to_string())?;
            shell_link
                .SetDescription(PCWSTR(desc_w.as_ptr()))
                .map_err(|e| e.to_string())?;
            shell_link
                .SetIconLocation(PCWSTR(target_w.as_ptr()), 0)
                .map_err(|e| e.to_string())?;
            shell_link
                .SetShowCmd(SW_SHOWNORMAL)
                .map_err(|e| e.to_string())?;
            let persist: IPersistFile = shell_link.cast().map_err(|e| e.to_string())?;
            persist
                .Save(PCWSTR(link_w.as_ptr()), true)
                .map_err(|e| format!("Verknüpfung konnte nicht gespeichert werden: {e}"))?;
            Ok(())
        })();
        CoUninitialize();
        result
    }
}

fn stop_running_app(product: &str) {
    if product != DEFAULT_PRODUCT {
        return;
    }
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // Try graceful close first.
    let _ = std::process::Command::new("taskkill.exe")
        .args(["/IM", APP_EXE_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    std::thread::sleep(Duration::from_millis(800));
    // Force close any remaining process (e.g. minimized in tray).
    let _ = std::process::Command::new("taskkill.exe")
        .args(["/F", "/T", "/IM", APP_EXE_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    std::thread::sleep(Duration::from_millis(500));
}

pub fn wait_for_pid(pid: u32, timeout_ms: u32) {
    unsafe {
        if let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            let _ = WaitForSingleObject(handle, timeout_ms);
            let _ = CloseHandle(handle);
        }
    }
}

fn copy_with_retry(src: &Path, dst: &Path, max_wait: Duration) -> Result<(), String> {
    let deadline = Instant::now() + max_wait;
    let tmp = dst.with_extension("exe.new");
    let _ = fs::remove_file(&tmp);
    fs::copy(src, &tmp).map_err(|e| format!("Datei konnte nicht kopiert werden: {e}"))?;

    loop {
        match fs::rename(&tmp, dst) {
            Ok(()) => return Ok(()),
            Err(_) => {
                if fs::copy(&tmp, dst).is_ok() {
                    let _ = fs::remove_file(&tmp);
                    return Ok(());
                }
                if Instant::now() >= deadline {
                    let _ = fs::remove_file(&tmp);
                    return Err(
                        "Datei ist noch in Verwendung. Bitte schließe NextLLMs Code und versuche es erneut."
                            .into(),
                    );
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        }
    }
}

pub fn install_payload(
    payload: &Path,
    version: &str,
    product: &str,
    create_start_menu: bool,
    create_desktop: bool,
    allow_downgrade: bool,
) -> Result<PathBuf, i32> {
    if !allow_downgrade {
        if let Some(existing) = detect_existing(product) {
            if let Some(cur) = existing.version {
                if parse_semver(&cur) > parse_semver(version) {
                    return Err(EXIT_DOWNGRADE_BLOCKED);
                }
            }
        }
    }

    let dir = install_dir(product);
    if fs::create_dir_all(&dir).is_err() {
        return Err(1);
    }
    let target_exe = dir.join(APP_EXE_NAME);
    if target_exe.exists() {
        stop_running_app(product);
    }
    if copy_with_retry(payload, &target_exe, Duration::from_secs(20)).is_err() {
        return Err(2);
    }

    // Copy self as Uninstaller.exe (skip if already running from that exact path).
    if let Ok(self_exe) = std::env::current_exe() {
        let uninst = dir.join(UNINSTALLER_NAME);
        let same = self_exe
            .to_string_lossy()
            .eq_ignore_ascii_case(&uninst.to_string_lossy())
            || fs::canonicalize(&self_exe)
                .ok()
                .zip(fs::canonicalize(&uninst).ok())
                .is_some_and(|(a, b)| a == b);
        if !same {
            let _ = copy_with_retry(&self_exe, &uninst, Duration::from_secs(5));
        }
    }

    if create_start_menu {
        if let Some(link) = start_menu_link(product) {
            let _ = create_shortcut(&target_exe, &link, product);
        }
    }
    if create_desktop {
        if let Some(link) = desktop_link(product) {
            let _ = create_shortcut(&target_exe, &link, product);
        }
    }

    if register_uninstall(product, &dir, version).is_err() {
        return Err(4);
    }
    Ok(target_exe)
}

pub fn uninstall_app(product: &str, remove_user_data: bool) -> Result<(), String> {
    let dir = install_dir(product);
    // Stop running app automatically before removing files.
    let exe = dir.join(APP_EXE_NAME);
    if exe.exists() {
        stop_running_app(product);
        let deadline = Instant::now() + Duration::from_secs(5);
        while exe.exists() && fs::remove_file(&exe).is_err() {
            if Instant::now() >= deadline {
                return Err(
                    "NextLLMs Code konnte nicht automatisch beendet werden. Bitte schließe die App im Task-Manager und versuche es erneut."
                        .into(),
                );
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    if let Some(link) = start_menu_link(product) {
        let _ = fs::remove_file(link);
    }
    if let Some(link) = desktop_link(product) {
        let _ = fs::remove_file(link);
    }

    // Remove autostart Run entry (only for default product).
    if product == DEFAULT_PRODUCT {
        let run_w = wide_null(r"Software\Microsoft\Windows\CurrentVersion\Run");
        let name_w = wide_null(DEFAULT_PRODUCT);
        unsafe {
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(run_w.as_ptr()),
                Some(0),
                KEY_WRITE,
                &mut hkey,
            )
            .is_ok()
            {
                let _ = RegDeleteValueW(hkey, PCWSTR(name_w.as_ptr()));
                let _ = RegCloseKey(hkey);
            }
        }
    }

    // Remove Uninstall registry key.
    let key_w = wide_null(&uninstall_key_path(product));
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(key_w.as_ptr()));
    }

    if remove_user_data && product == DEFAULT_PRODUCT {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let _ = fs::remove_dir_all(PathBuf::from(local).join("de.nextllms.code"));
        }
        if let Some(roaming) = std::env::var_os("APPDATA") {
            let _ = fs::remove_dir_all(PathBuf::from(roaming).join("de.nextllms.code"));
        }
    }

    // Schedule delayed removal of install directory so running Uninstaller.exe can exit cleanly.
    let self_exe = std::env::current_exe().ok();
    let running_from_dir = self_exe.as_ref().is_some_and(|p| {
        p.parent().is_some_and(|par| {
            par.to_string_lossy()
                .eq_ignore_ascii_case(&dir.to_string_lossy())
        })
    });
    if running_from_dir {
        let script = format!(
            "Start-Sleep -Milliseconds 600; for ($i=0; $i -lt 20; $i++) {{ \
             if (Test-Path -LiteralPath '{0}') {{ Remove-Item -LiteralPath '{0}' -Recurse -Force -ErrorAction SilentlyContinue }}; \
             if (-not (Test-Path -LiteralPath '{0}')) {{ break }}; Start-Sleep -Milliseconds 250 }}",
            dir.to_string_lossy().replace('\'', "''")
        );
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    } else if dir.exists() {
        let _ = fs::remove_dir_all(&dir);
    }
    Ok(())
}

pub fn launch_app(exe: &Path) -> Result<(), String> {
    std::process::Command::new(exe)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Start fehlgeschlagen: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cli_flags() {
        let args = CliArgs::parse_from_iter([
            "/S",
            "/UPDATE",
            "/WAITPID=4242",
            "/PAYLOAD=C:\\Temp\\app.exe",
            "/VERSION=0.5.0",
            "/PRODUCT=NLC-Test",
            "/NOLAUNCH",
        ]);
        assert!(args.silent);
        assert!(args.update);
        assert!(args.no_launch);
        assert!(!args.uninstall);
        assert_eq!(args.wait_pid, Some(4242));
        assert_eq!(args.payload, Some(PathBuf::from(r"C:\Temp\app.exe")));
        assert_eq!(args.version.as_deref(), Some("0.5.0"));
        assert_eq!(args.product, "NLC-Test");
    }

    #[test]
    fn parses_uninstall_flag() {
        let args = CliArgs::parse_from_iter(["/UNINSTALL", "/s"]);
        assert!(args.uninstall);
        assert!(args.silent);
        assert_eq!(args.product, DEFAULT_PRODUCT);
    }
}
