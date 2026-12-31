use crate::install::{
    detect_existing, install_dir, install_payload, launch_app, uninstall_app, CliArgs,
    ExistingInstall,
};
use crate::net::{download_and_verify, fetch_manifest, parse_semver, ReleaseManifest};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP,
    D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory, ID2D1GradientStopCollection,
    ID2D1HwndRenderTarget, ID2D1LinearGradientBrush, ID2D1SolidColorBrush,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES, D2D1_BRUSH_PROPERTIES,
    D2D1_CAP_STYLE_ROUND, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_LINE_JOIN_ROUND, D2D1_PRESENT_OPTIONS_NONE,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
    EndPaint, GetDC, GetDIBits, InvalidateRect, ReleaseDC, SelectObject, UpdateWindow, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, GetSystemMetrics, LoadCursorW,
    LoadIconW, PostMessageW, PostQuitMessage, RegisterClassW, SendMessageW, SetCursor, SetTimer,
    ShowWindow, TranslateMessage, CREATESTRUCTW, CW_USEDEFAULT, GWLP_USERDATA, HTCAPTION,
    IDC_ARROW, IDC_HAND, MSG, SM_CXSCREEN, SM_CYSCREEN, SW_MINIMIZE, SW_SHOW, WM_APP, WM_DESTROY,
    WM_DPICHANGED, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCCREATE, WM_PAINT, WM_TIMER,
    WNDCLASSW, WS_EX_APPWINDOW, WS_POPUP,
};
use windows_numerics::Vector2 as D2D_POINT_2F;

const WIN_W: f32 = 480.0;
const WIN_H: f32 = 356.0;
const WM_STATE_UPDATED: u32 = WM_APP + 1;
const WM_MOUSELEAVE: u32 = 0x02A3;
const TIMER_ANIM: usize = 1;
const LOGO_ALPHA: &[u8; 128 * 128] = include_bytes!("logo_alpha.bin");

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn rgba(hex: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a,
    }
}

fn pt(x: f32, y: f32) -> D2D_POINT_2F {
    D2D_POINT_2F { X: x, Y: y }
}

fn d2d_rect(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

fn contains(rc: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= rc.left && x <= rc.right && y >= rc.top && y <= rc.bottom
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HitId {
    None,
    Minimize,
    Close,
    Primary,
    Secondary,
    Uninstall,
    ConfirmUninstall,
    CancelUninstall,
    Retry,
    ToggleStartMenu,
    ToggleDesktop,
    ToggleLaunch,
    ToggleKeepData,
}

#[derive(Clone, PartialEq, Eq)]
enum Screen {
    Loading,
    Ready,
    ConfirmUninstall,
    Working,
    DoneInstall,
    DoneUninstall,
    Error,
}

struct SharedWorker {
    manifest: Option<ReleaseManifest>,
    progress: f32,
    downloaded_mb: f32,
    total_mb: f32,
    speed_mbps: f32,
    stage: String,
    error: String,
    screen: Option<Screen>,
    installed_exe: Option<PathBuf>,
}

struct Fonts {
    hero_title: IDWriteTextFormat,
    center_sub: IDWriteTextFormat,
    pill: IDWriteTextFormat,
    row_label: IDWriteTextFormat,
    card_notes: IDWriteTextFormat,
    meta_left: IDWriteTextFormat,
    meta_right: IDWriteTextFormat,
    pct_right: IDWriteTextFormat,
    button: IDWriteTextFormat,
}

struct AppState {
    hwnd: HWND,
    args: CliArgs,
    dpi: u32,
    existing: Option<ExistingInstall>,
    screen: Screen,
    opt_start_menu: bool,
    opt_desktop: bool,
    opt_launch: bool,
    opt_keep_data: bool,
    hover: HitId,
    mouse_tracked: bool,
    started_at: Instant,
    shared: Arc<Mutex<SharedWorker>>,
    cancel: Arc<AtomicBool>,
    d2d_factory: ID2D1Factory,
    target: Option<ID2D1HwndRenderTarget>,
    logo_bitmap: Option<ID2D1Bitmap>,
    fonts: Fonts,
}

fn make_format(
    dw: &IDWriteFactory,
    size: f32,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
    align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT,
    valign: windows::Win32::Graphics::DirectWrite::DWRITE_PARAGRAPH_ALIGNMENT,
    wrap: bool,
) -> IDWriteTextFormat {
    let family = wide_null("Segoe UI");
    let locale = wide_null("de-DE");
    unsafe {
        let fmt = dw
            .CreateTextFormat(
                PCWSTR(family.as_ptr()),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                PCWSTR(locale.as_ptr()),
            )
            .expect("DirectWrite text format");
        let _ = fmt.SetTextAlignment(align);
        let _ = fmt.SetParagraphAlignment(valign);
        let _ = fmt.SetWordWrapping(if wrap {
            DWRITE_WORD_WRAPPING_WRAP
        } else {
            DWRITE_WORD_WRAPPING_NO_WRAP
        });
        if !wrap {
            let trim = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            let sign = dw.CreateEllipsisTrimmingSign(&fmt).ok();
            let _ = fmt.SetTrimming(&trim, sign.as_ref());
        }
        fmt
    }
}

impl AppState {
    fn new(hwnd: HWND, args: CliArgs) -> Self {
        let d2d_factory: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).unwrap() };
        let dw: IDWriteFactory =
            unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap() };
        let fonts = Fonts {
            hero_title: make_format(
                &dw,
                20.0,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
            ),
            center_sub: make_format(
                &dw,
                13.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
                true,
            ),
            pill: make_format(
                &dw,
                11.5,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
            ),
            row_label: make_format(
                &dw,
                13.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
            ),
            card_notes: make_format(
                &dw,
                12.5,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
                true,
            ),
            meta_left: make_format(
                &dw,
                11.5,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
            ),
            meta_right: make_format(
                &dw,
                11.5,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
            ),
            pct_right: make_format(
                &dw,
                13.5,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
            ),
            button: make_format(
                &dw,
                13.0,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
            ),
        };
        let existing = detect_existing(&args.product);
        let screen = if args.uninstall && existing.is_some() {
            Screen::ConfirmUninstall
        } else {
            Screen::Loading
        };
        let dpi = unsafe { GetDpiForWindow(hwnd).max(96) };
        let shared = Arc::new(Mutex::new(SharedWorker {
            manifest: None,
            progress: 0.0,
            downloaded_mb: 0.0,
            total_mb: 0.0,
            speed_mbps: 0.0,
            stage: "Version wird geprüft…".into(),
            error: String::new(),
            screen: None,
            installed_exe: None,
        }));
        Self {
            hwnd,
            args,
            dpi,
            existing,
            screen,
            opt_start_menu: true,
            opt_desktop: false,
            opt_launch: true,
            opt_keep_data: true,
            hover: HitId::None,
            mouse_tracked: false,
            started_at: Instant::now(),
            shared,
            cancel: Arc::new(AtomicBool::new(false)),
            d2d_factory,
            target: None,
            logo_bitmap: None,
            fonts,
        }
    }

    fn scale(&self) -> f32 {
        self.dpi as f32 / 96.0
    }

    fn notify(&self) {
        unsafe {
            let _ = PostMessageW(Some(self.hwnd), WM_STATE_UPDATED, WPARAM(0), LPARAM(0));
        }
    }

    fn start_fetch(&mut self) {
        self.screen = Screen::Loading;
        self.existing = detect_existing(&self.args.product);
        {
            let mut s = self.shared.lock().unwrap();
            s.error.clear();
            s.stage = "Version wird geprüft…".into();
            s.screen = None;
        }
        let shared = Arc::clone(&self.shared);
        let hwnd_val = self.hwnd.0 as isize;
        std::thread::spawn(move || {
            let result = fetch_manifest();
            {
                let mut s = shared.lock().unwrap();
                match result {
                    Ok(m) => {
                        s.manifest = Some(m);
                        s.screen = Some(Screen::Ready);
                    }
                    Err(e) => {
                        s.error = e;
                        s.screen = Some(Screen::Error);
                    }
                }
            }
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd_val as *mut core::ffi::c_void)),
                    WM_STATE_UPDATED,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
    }

    fn start_install(&mut self) {
        let manifest = {
            let s = self.shared.lock().unwrap();
            s.manifest.clone()
        };
        let Some(manifest) = manifest else {
            self.start_fetch();
            return;
        };
        self.cancel.store(false, Ordering::Relaxed);
        self.screen = Screen::Working;
        {
            let mut s = self.shared.lock().unwrap();
            s.progress = 0.0;
            s.downloaded_mb = 0.0;
            s.total_mb = manifest.size as f32 / (1024.0 * 1024.0);
            s.speed_mbps = 0.0;
            s.stage = format!("Lade v{} herunter…", manifest.version);
            s.error.clear();
            s.screen = None;
        }
        let shared = Arc::clone(&self.shared);
        let cancel = Arc::clone(&self.cancel);
        let hwnd_val = self.hwnd.0 as isize;
        let product = self.args.product.clone();
        let create_sm = self.opt_start_menu;
        let create_desk = self.opt_desktop;
        let notify = move || unsafe {
            let _ = PostMessageW(
                Some(HWND(hwnd_val as *mut core::ffi::c_void)),
                WM_STATE_UPDATED,
                WPARAM(0),
                LPARAM(0),
            );
        };

        std::thread::spawn(move || {
            let temp =
                std::env::temp_dir().join(format!("nlc-download-{}.exe", manifest.version));
            let shared_prog = Arc::clone(&shared);
            let dl = download_and_verify(&manifest, &temp, &cancel, |p| {
                let mut s = shared_prog.lock().unwrap();
                s.downloaded_mb = p.downloaded as f32 / (1024.0 * 1024.0);
                s.total_mb = p.total as f32 / (1024.0 * 1024.0);
                s.progress = if p.total > 0 {
                    (p.downloaded as f32 / p.total as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                s.speed_mbps = p.speed_mbps as f32;
                notify();
            });
            if let Err(e) = dl {
                let mut s = shared.lock().unwrap();
                s.error = e;
                s.screen = Some(Screen::Error);
                notify();
                return;
            }
            {
                let mut s = shared.lock().unwrap();
                s.progress = 1.0;
                s.stage = "Wird installiert…".into();
                notify();
            }
            let res = install_payload(
                &temp,
                &manifest.version,
                &product,
                create_sm,
                create_desk,
                true,
            );
            let _ = std::fs::remove_file(&temp);
            {
                let mut s = shared.lock().unwrap();
                match res {
                    Ok(exe) => {
                        s.installed_exe = Some(exe);
                        s.stage = format!("Version v{} ist jetzt einsatzbereit.", manifest.version);
                        s.screen = Some(Screen::DoneInstall);
                    }
                    Err(code) => {
                        s.error = format!(
                            "Installation fehlgeschlagen (Code {code}). Bitte schließe laufende Instanzen."
                        );
                        s.screen = Some(Screen::Error);
                    }
                }
            }
            notify();
        });
    }

    fn start_uninstall(&mut self) {
        self.screen = Screen::Working;
        {
            let mut s = self.shared.lock().unwrap();
            s.progress = 0.65;
            s.total_mb = 0.0;
            s.stage = "Wird entfernt…".into();
            s.error.clear();
            s.screen = None;
        }
        let shared = Arc::clone(&self.shared);
        let hwnd_val = self.hwnd.0 as isize;
        let product = self.args.product.clone();
        let remove_data = !self.opt_keep_data;
        std::thread::spawn(move || {
            let res = uninstall_app(&product, remove_data);
            {
                let mut s = shared.lock().unwrap();
                match res {
                    Ok(()) => {
                        s.progress = 1.0;
                        s.stage =
                            "Alle Programmdateien wurden von diesem Gerät entfernt.".into();
                        s.screen = Some(Screen::DoneUninstall);
                    }
                    Err(e) => {
                        s.error = e;
                        s.screen = Some(Screen::Error);
                    }
                }
            }
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd_val as *mut core::ffi::c_void)),
                    WM_STATE_UPDATED,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
    }

    fn hit_rects(&self) -> Vec<(HitId, D2D_RECT_F)> {
        let mut out = vec![
            (HitId::Minimize, d2d_rect(WIN_W - 72.0, 10.0, 28.0, 26.0)),
            (HitId::Close, d2d_rect(WIN_W - 40.0, 10.0, 28.0, 26.0)),
        ];
        match self.screen {
            Screen::Ready => {
                if self.existing.is_some() {
                    out.push((HitId::Uninstall, d2d_rect(32.0, 292.0, 120.0, 40.0)));
                    out.push((HitId::Secondary, d2d_rect(206.0, 292.0, 96.0, 40.0)));
                    out.push((HitId::Primary, d2d_rect(310.0, 292.0, 138.0, 40.0)));
                } else {
                    out.push((HitId::ToggleStartMenu, d2d_rect(32.0, 148.0, 416.0, 42.0)));
                    out.push((HitId::ToggleDesktop, d2d_rect(32.0, 190.0, 416.0, 42.0)));
                    out.push((HitId::ToggleLaunch, d2d_rect(32.0, 232.0, 416.0, 42.0)));
                    out.push((HitId::Primary, d2d_rect(32.0, 292.0, 416.0, 40.0)));
                }
            }
            Screen::ConfirmUninstall => {
                out.push((HitId::ToggleKeepData, d2d_rect(32.0, 174.0, 416.0, 48.0)));
                out.push((HitId::CancelUninstall, d2d_rect(32.0, 292.0, 202.0, 40.0)));
                out.push((HitId::ConfirmUninstall, d2d_rect(246.0, 292.0, 202.0, 40.0)));
            }
            Screen::DoneInstall => {
                out.push((HitId::Close, d2d_rect(32.0, 292.0, 132.0, 40.0)));
                out.push((HitId::Primary, d2d_rect(174.0, 292.0, 274.0, 40.0)));
            }
            Screen::DoneUninstall => {
                out.push((HitId::Close, d2d_rect(160.0, 292.0, 160.0, 40.0)));
            }
            Screen::Error => {
                out.push((HitId::Close, d2d_rect(32.0, 292.0, 136.0, 40.0)));
                out.push((HitId::Retry, d2d_rect(178.0, 292.0, 270.0, 40.0)));
            }
            _ => {}
        }
        out
    }

    fn hit_test(&self, dip_x: f32, dip_y: f32) -> HitId {
        for (id, rc) in self.hit_rects() {
            if contains(rc, dip_x, dip_y) {
                return id;
            }
        }
        HitId::None
    }

    fn on_click(&mut self, dip_x: f32, dip_y: f32) {
        match self.hit_test(dip_x, dip_y) {
            HitId::Minimize => unsafe {
                let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
            },
            HitId::Close => {
                self.cancel.store(true, Ordering::Relaxed);
                unsafe { PostQuitMessage(0) };
            }
            HitId::Primary => match self.screen {
                Screen::Ready => self.start_install(),
                Screen::DoneInstall => {
                    let exe = self
                        .shared
                        .lock()
                        .unwrap()
                        .installed_exe
                        .clone()
                        .unwrap_or_else(|| {
                            install_dir(&self.args.product).join("nextllms-code.exe")
                        });
                    let _ = launch_app(&exe);
                    unsafe { PostQuitMessage(0) };
                }
                _ => {}
            },
            HitId::Secondary => {
                if let Some(ex) = &self.existing {
                    let _ = launch_app(&ex.exe_path);
                    unsafe { PostQuitMessage(0) };
                }
            }
            HitId::Uninstall => {
                self.screen = Screen::ConfirmUninstall;
                self.notify();
            }
            HitId::CancelUninstall => {
                self.screen = if self.shared.lock().unwrap().manifest.is_some() {
                    Screen::Ready
                } else {
                    Screen::Loading
                };
                if self.screen == Screen::Loading {
                    self.start_fetch();
                }
                self.notify();
            }
            HitId::ConfirmUninstall => self.start_uninstall(),
            HitId::Retry => self.start_fetch(),
            HitId::ToggleStartMenu => {
                self.opt_start_menu = !self.opt_start_menu;
                self.notify();
            }
            HitId::ToggleDesktop => {
                self.opt_desktop = !self.opt_desktop;
                self.notify();
            }
            HitId::ToggleLaunch => {
                self.opt_launch = !self.opt_launch;
                self.notify();
            }
            HitId::ToggleKeepData => {
                self.opt_keep_data = !self.opt_keep_data;
                self.notify();
            }
            HitId::None => {}
        }
    }

    fn ensure_target(&mut self) -> Option<(ID2D1HwndRenderTarget, ID2D1Bitmap)> {
        if let (Some(t), Some(b)) = (&self.target, &self.logo_bitmap) {
            return Some((t.clone(), b.clone()));
        }
        let s = self.scale();
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            },
            dpiX: self.dpi as f32,
            dpiY: self.dpi as f32,
            ..Default::default()
        };
        let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd: self.hwnd,
            pixelSize: D2D_SIZE_U {
                width: (WIN_W * s).round() as u32,
                height: (WIN_H * s).round() as u32,
            },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };
        let rt = unsafe {
            self.d2d_factory
                .CreateHwndRenderTarget(&props, &hwnd_props)
                .ok()?
        };

        // Premultiplied white BGRA bitmap from supersampled 128x128 NextLLMs split-N alpha mask
        let mut bgra = vec![0u8; 128 * 128 * 4];
        for (i, &a) in LOGO_ALPHA.iter().enumerate() {
            let v = ((a as u32 * 245) / 255) as u8;
            bgra[i * 4] = v;
            bgra[i * 4 + 1] = v;
            bgra[i * 4 + 2] = v;
            bgra[i * 4 + 3] = a;
        }
        let bmp_props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let logo = unsafe {
            rt.CreateBitmap(
                D2D_SIZE_U {
                    width: 128,
                    height: 128,
                },
                Some(bgra.as_ptr() as *const core::ffi::c_void),
                128 * 4,
                &bmp_props,
            )
            .ok()?
        };
        self.target = Some(rt.clone());
        self.logo_bitmap = Some(logo.clone());
        Some((rt, logo))
    }

    fn brush(
        &self,
        rt: &ID2D1HwndRenderTarget,
        hex: u32,
        alpha: f32,
    ) -> Option<ID2D1SolidColorBrush> {
        unsafe { rt.CreateSolidColorBrush(&rgba(hex, alpha), None).ok() }
    }

    fn draw_text(
        &self,
        rt: &ID2D1HwndRenderTarget,
        text: &str,
        fmt: &IDWriteTextFormat,
        rc: D2D_RECT_F,
        hex: u32,
        alpha: f32,
    ) {
        if let Some(b) = self.brush(rt, hex, alpha) {
            let w: Vec<u16> = text.encode_utf16().collect();
            unsafe {
                rt.DrawText(
                    &w,
                    fmt,
                    &rc,
                    &b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    Default::default(),
                );
            }
        }
    }

    fn draw_round_rect(
        &self,
        rt: &ID2D1HwndRenderTarget,
        rc: D2D_RECT_F,
        radius: f32,
        fill_hex: Option<(u32, f32)>,
        border_hex: Option<(u32, f32, f32)>,
    ) {
        let rr = D2D1_ROUNDED_RECT {
            rect: rc,
            radiusX: radius,
            radiusY: radius,
        };
        if let Some((hex, a)) = fill_hex {
            if let Some(b) = self.brush(rt, hex, a) {
                unsafe { rt.FillRoundedRectangle(&rr, &b) };
            }
        }
        if let Some((hex, a, w)) = border_hex {
            if let Some(b) = self.brush(rt, hex, a) {
                unsafe { rt.DrawRoundedRectangle(&rr, &b, w, None) };
            }
        }
    }

    fn draw_logo(
        &self,
        rt: &ID2D1HwndRenderTarget,
        logo: &ID2D1Bitmap,
        center_x: f32,
        y: f32,
        size: f32,
    ) {
        let rc = d2d_rect(center_x - size * 0.5, y, size, size);
        unsafe {
            rt.DrawBitmap(
                logo,
                Some(&rc),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
    }

    fn draw_pill(
        &self,
        rt: &ID2D1HwndRenderTarget,
        y: f32,
        label: &str,
        fill_hex: u32,
        fill_a: f32,
        border_hex: u32,
        border_a: f32,
        text_hex: u32,
    ) {
        let w = (label.chars().count() as f32 * 6.8 + 26.0).clamp(84.0, 380.0);
        let rc = d2d_rect((WIN_W - w) * 0.5, y, w, 23.0);
        self.draw_round_rect(
            rt,
            rc,
            11.5,
            Some((fill_hex, fill_a)),
            Some((border_hex, border_a, 1.0)),
        );
        self.draw_text(rt, label, &self.fonts.pill, rc, text_hex, 1.0);
    }

    fn draw_toggle_row(
        &self,
        rt: &ID2D1HwndRenderTarget,
        rc: D2D_RECT_F,
        label: &str,
        on: bool,
        hovered: bool,
        divider_below: bool,
    ) {
        if hovered {
            self.draw_round_rect(
                rt,
                d2d_rect(
                    rc.left + 4.0,
                    rc.top + 3.0,
                    rc.right - rc.left - 8.0,
                    rc.bottom - rc.top - 6.0,
                ),
                8.0,
                Some((0x2a2d33, 0.7)),
                None,
            );
        }
        self.draw_text(
            rt,
            label,
            &self.fonts.row_label,
            d2d_rect(
                rc.left + 16.0,
                rc.top,
                rc.right - rc.left - 76.0,
                rc.bottom - rc.top,
            ),
            if on { 0xf0f2f5 } else { 0xa8adb7 },
            1.0,
        );
        let sw_w = 34.0;
        let sw_h = 19.0;
        let sw_rc = d2d_rect(
            rc.right - 16.0 - sw_w,
            rc.top + (rc.bottom - rc.top - sw_h) * 0.5,
            sw_w,
            sw_h,
        );
        self.draw_round_rect(
            rt,
            sw_rc,
            9.5,
            Some(if on { (0xfa5d19, 1.0) } else { (0x363942, 1.0) }),
            None,
        );
        let knob_x = if on {
            sw_rc.right - 9.5
        } else {
            sw_rc.left + 9.5
        };
        if let Some(wb) = self.brush(rt, 0xffffff, 1.0) {
            unsafe {
                rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: pt(knob_x, sw_rc.top + sw_h * 0.5),
                        radiusX: 6.8,
                        radiusY: 6.8,
                    },
                    &wb,
                );
            }
        }
        if divider_below {
            if let Some(lb) = self.brush(rt, 0x2b2e35, 1.0) {
                unsafe {
                    rt.DrawLine(
                        pt(rc.left + 14.0, rc.bottom),
                        pt(rc.right - 14.0, rc.bottom),
                        &lb,
                        1.0,
                        None,
                    );
                }
            }
        }
    }

    fn draw_button(
        &self,
        rt: &ID2D1HwndRenderTarget,
        rc: D2D_RECT_F,
        label: &str,
        kind: u8, // 0=primary, 1=secondary, 2=danger-ghost, 3=danger-solid
        hovered: bool,
    ) {
        let (fill, border, fg) = match kind {
            0 => (
                if hovered { 0xff6d2e } else { 0xfa5d19 },
                None,
                0xffffff,
            ),
            2 => (
                if hovered { 0x312022 } else { 0x231b1c },
                Some((0x6b3235, if hovered { 0.95 } else { 0.65 }, 1.0)),
                0xf28080,
            ),
            3 => (
                if hovered { 0xe64545 } else { 0xd63636 },
                None,
                0xffffff,
            ),
            _ => (
                if hovered { 0x32353d } else { 0x272a30 },
                Some((0x3a3e47, 1.0, 1.0)),
                0xeceef2,
            ),
        };
        self.draw_round_rect(rt, rc, 9.5, Some((fill, 1.0)), border);
        self.draw_text(rt, label, &self.fonts.button, rc, fg, 1.0);
    }

    fn draw_progress_bar(&self, rt: &ID2D1HwndRenderTarget, rc: D2D_RECT_F, progress: f32) {
        let r = (rc.bottom - rc.top) * 0.5;
        self.draw_round_rect(rt, rc, r, Some((0x2c2f37, 1.0)), None);
        let fill_w = (rc.right - rc.left) * progress.clamp(0.0, 1.0);
        if fill_w > 2.0 {
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: rgba(0xfa5d19, 1.0),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: rgba(0xff8a4c, 1.0),
                },
            ];
            let grad: Option<ID2D1LinearGradientBrush> = unsafe {
                let col: windows::core::Result<ID2D1GradientStopCollection> = rt
                    .CreateGradientStopCollection(
                        &stops,
                        Default::default(),
                        D2D1_EXTEND_MODE_CLAMP,
                    );
                if let Ok(col) = col {
                    rt.CreateLinearGradientBrush(
                        &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                            startPoint: pt(rc.left, rc.top),
                            endPoint: pt(rc.right, rc.top),
                        },
                        Some(&D2D1_BRUSH_PROPERTIES {
                            opacity: 1.0,
                            transform: Default::default(),
                        }),
                        &col,
                    )
                    .ok()
                } else {
                    None
                }
            };
            let rr = D2D1_ROUNDED_RECT {
                rect: d2d_rect(rc.left, rc.top, fill_w, rc.bottom - rc.top),
                radiusX: r,
                radiusY: r,
            };
            if let Some(g) = grad {
                unsafe { rt.FillRoundedRectangle(&rr, &g) };
            } else if let Some(b) = self.brush(rt, 0xfa5d19, 1.0) {
                unsafe { rt.FillRoundedRectangle(&rr, &b) };
            }
        }
    }

    fn render(&mut self) {
        let Some((rt, logo)) = self.ensure_target() else {
            return;
        };
        let snap = {
            let s = self.shared.lock().unwrap();
            (
                s.manifest.clone(),
                s.progress,
                s.downloaded_mb,
                s.total_mb,
                s.speed_mbps,
                s.stage.clone(),
                s.error.clone(),
            )
        };
        let (manifest, progress, dl_mb, tot_mb, speed, stage, err) = snap;
        let t = self.started_at.elapsed().as_secs_f32();

        unsafe {
            rt.BeginDraw();
            // Refined NextLLMs Code dark neutral canvas
            rt.Clear(Some(&rgba(0x18191c, 1.0)));

            // Outer 1px frame border
            self.draw_round_rect(
                &rt,
                d2d_rect(0.5, 0.5, WIN_W - 1.0, WIN_H - 1.0),
                12.0,
                None,
                Some((0x2d3037, 1.0, 1.0)),
            );

            // Minimal top-right window controls
            let min_rc = d2d_rect(WIN_W - 72.0, 10.0, 28.0, 26.0);
            if self.hover == HitId::Minimize {
                self.draw_round_rect(&rt, min_rc, 6.0, Some((0x292c33, 1.0)), None);
            }
            if let Some(b) = self.brush(
                &rt,
                if self.hover == HitId::Minimize {
                    0xf2f3f5
                } else {
                    0x8b909a
                },
                1.0,
            ) {
                rt.DrawLine(
                    pt(min_rc.left + 8.5, min_rc.top + 13.0),
                    pt(min_rc.right - 8.5, min_rc.top + 13.0),
                    &b,
                    1.4,
                    None,
                );
            }
            let cls_rc = d2d_rect(WIN_W - 40.0, 10.0, 28.0, 26.0);
            if self.hover == HitId::Close {
                self.draw_round_rect(&rt, cls_rc, 6.0, Some((0xc93838, 1.0)), None);
            }
            if let Some(b) = self.brush(
                &rt,
                if self.hover == HitId::Close {
                    0xffffff
                } else {
                    0x8b909a
                },
                1.0,
            ) {
                rt.DrawLine(
                    pt(cls_rc.left + 9.5, cls_rc.top + 8.5),
                    pt(cls_rc.right - 9.5, cls_rc.bottom - 8.5),
                    &b,
                    1.4,
                    None,
                );
                rt.DrawLine(
                    pt(cls_rc.right - 9.5, cls_rc.top + 8.5),
                    pt(cls_rc.left + 9.5, cls_rc.bottom - 8.5),
                    &b,
                    1.4,
                    None,
                );
            }

            let round_stroke = self
                .d2d_factory
                .CreateStrokeStyle(
                    &D2D1_STROKE_STYLE_PROPERTIES {
                        startCap: D2D1_CAP_STYLE_ROUND,
                        endCap: D2D1_CAP_STYLE_ROUND,
                        lineJoin: D2D1_LINE_JOIN_ROUND,
                        ..Default::default()
                    },
                    None,
                )
                .ok();

            match self.screen {
                Screen::Loading => {
                    self.draw_logo(&rt, &logo, WIN_W * 0.5, 96.0, 44.0);
                    self.draw_text(
                        &rt,
                        "NextLLMs Code",
                        &self.fonts.hero_title,
                        d2d_rect(32.0, 150.0, WIN_W - 64.0, 28.0),
                        0xf2f3f5,
                        1.0,
                    );
                    let track = d2d_rect((WIN_W - 168.0) * 0.5, 198.0, 168.0, 4.0);
                    self.draw_round_rect(&rt, track, 2.0, Some((0x2b2e35, 1.0)), None);
                    let pos = (t * 0.85).fract();
                    let w = 56.0;
                    let x = track.left
                        + (track.right - track.left - w)
                            * (0.5 - 0.5 * (pos * std::f32::consts::TAU).cos());
                    self.draw_round_rect(
                        &rt,
                        d2d_rect(x, track.top, w, 4.0),
                        2.0,
                        Some((0xfa5d19, 1.0)),
                        None,
                    );
                    self.draw_text(
                        &rt,
                        "Version wird geprüft…",
                        &self.fonts.center_sub,
                        d2d_rect(32.0, 214.0, WIN_W - 64.0, 24.0),
                        0x8e939e,
                        1.0,
                    );
                }

                Screen::Ready => {
                    let latest = manifest.as_ref().map(|m| m.version.as_str()).unwrap_or("—");
                    let size_mb = manifest
                        .as_ref()
                        .map(|m| m.size as f64 / (1024.0 * 1024.0))
                        .unwrap_or(0.0);
                    let notes = manifest
                        .as_ref()
                        .map(|m| m.notes.as_str())
                        .filter(|n| !n.is_empty())
                        .unwrap_or("Aktuelle Version bereit zur Installation.");

                    self.draw_logo(&rt, &logo, WIN_W * 0.5, 32.0, 38.0);
                    self.draw_text(
                        &rt,
                        "NextLLMs Code",
                        &self.fonts.hero_title,
                        d2d_rect(32.0, 78.0, WIN_W - 64.0, 26.0),
                        0xf2f3f5,
                        1.0,
                    );

                    if let Some(ex) = &self.existing {
                        let latest_sem = parse_semver(latest);
                        let (pill_txt, fill_hex, fill_a, brd_hex, brd_a, txt_hex, primary_txt) =
                            match ex.version.as_deref() {
                                Some(cur) => {
                                    let cur_sem = parse_semver(cur);
                                    if latest_sem > cur_sem {
                                        (
                                            format!("Update verfügbar · v{cur} → v{latest}"),
                                            0xfa5d19,
                                            0.16,
                                            0xfa5d19,
                                            0.45,
                                            0xff9563,
                                            "Aktualisieren",
                                        )
                                    } else if latest_sem < cur_sem {
                                        (
                                            format!("Installiert · v{cur}  (Online v{latest})"),
                                            0x262930,
                                            1.0,
                                            0x373b44,
                                            1.0,
                                            0xc7ccd6,
                                            "Online-Version",
                                        )
                                    } else {
                                        (
                                            format!("Installiert · v{cur}"),
                                            0x1e8e5a,
                                            0.16,
                                            0x1e8e5a,
                                            0.45,
                                            0x5ee0a0,
                                            "Neu installieren",
                                        )
                                    }
                                }
                                None => (
                                    format!("Installiert · Online v{latest}"),
                                    0x262930,
                                    1.0,
                                    0x373b44,
                                    1.0,
                                    0xc7ccd6,
                                    "Neu installieren",
                                ),
                            };
                        self.draw_pill(
                            &rt,
                            112.0,
                            &pill_txt,
                            fill_hex,
                            fill_a,
                            brd_hex,
                            brd_a,
                            txt_hex,
                        );

                        // Clean compact summary card
                        self.draw_round_rect(
                            &rt,
                            d2d_rect(32.0, 152.0, 416.0, 118.0),
                            12.0,
                            Some((0x202226, 1.0)),
                            Some((0x2f3239, 1.0, 1.0)),
                        );
                        self.draw_text(
                            &rt,
                            notes,
                            &self.fonts.card_notes,
                            d2d_rect(48.0, 166.0, 384.0, 52.0),
                            0xd5d8e0,
                            1.0,
                        );
                        if let Some(lb) = self.brush(&rt, 0x2b2e35, 1.0) {
                            rt.DrawLine(
                                pt(48.0, 228.0),
                                pt(432.0, 228.0),
                                &lb,
                                1.0,
                                None,
                            );
                        }
                        self.draw_text(
                            &rt,
                            &ex.dir.to_string_lossy(),
                            &self.fonts.meta_left,
                            d2d_rect(48.0, 232.0, 312.0, 32.0),
                            0x888d97,
                            1.0,
                        );
                        self.draw_text(
                            &rt,
                            &format!("{size_mb:.1} MB"),
                            &self.fonts.meta_right,
                            d2d_rect(364.0, 232.0, 68.0, 32.0),
                            0x888d97,
                            1.0,
                        );

                        self.draw_button(
                            &rt,
                            d2d_rect(32.0, 292.0, 120.0, 40.0),
                            "Deinstallieren",
                            2,
                            self.hover == HitId::Uninstall,
                        );
                        self.draw_button(
                            &rt,
                            d2d_rect(206.0, 292.0, 96.0, 40.0),
                            "Öffnen",
                            1,
                            self.hover == HitId::Secondary,
                        );
                        self.draw_button(
                            &rt,
                            d2d_rect(310.0, 292.0, 138.0, 40.0),
                            primary_txt,
                            0,
                            self.hover == HitId::Primary,
                        );
                    } else {
                        self.draw_pill(
                            &rt,
                            112.0,
                            &format!("v{latest}  ·  {size_mb:.1} MB"),
                            0x24262c,
                            1.0,
                            0x343841,
                            1.0,
                            0xbec3cd,
                        );

                        // Grouped options card
                        self.draw_round_rect(
                            &rt,
                            d2d_rect(32.0, 148.0, 416.0, 126.0),
                            12.0,
                            Some((0x202226, 1.0)),
                            Some((0x2f3239, 1.0, 1.0)),
                        );
                        self.draw_toggle_row(
                            &rt,
                            d2d_rect(32.0, 148.0, 416.0, 42.0),
                            "Startmenü-Verknüpfung",
                            self.opt_start_menu,
                            self.hover == HitId::ToggleStartMenu,
                            true,
                        );
                        self.draw_toggle_row(
                            &rt,
                            d2d_rect(32.0, 190.0, 416.0, 42.0),
                            "Desktop-Verknüpfung",
                            self.opt_desktop,
                            self.hover == HitId::ToggleDesktop,
                            true,
                        );
                        self.draw_toggle_row(
                            &rt,
                            d2d_rect(32.0, 232.0, 416.0, 42.0),
                            "Nach der Installation starten",
                            self.opt_launch,
                            self.hover == HitId::ToggleLaunch,
                            false,
                        );

                        self.draw_button(
                            &rt,
                            d2d_rect(32.0, 292.0, 416.0, 40.0),
                            "Installieren",
                            0,
                            self.hover == HitId::Primary,
                        );
                    }
                }

                Screen::ConfirmUninstall => {
                    self.draw_logo(&rt, &logo, WIN_W * 0.5, 40.0, 38.0);
                    self.draw_text(
                        &rt,
                        "NextLLMs Code entfernen?",
                        &self.fonts.hero_title,
                        d2d_rect(32.0, 90.0, WIN_W - 64.0, 28.0),
                        0xf2f3f5,
                        1.0,
                    );
                    self.draw_text(
                        &rt,
                        "Programmdateien und Verknüpfungen werden von diesem Gerät entfernt.",
                        &self.fonts.center_sub,
                        d2d_rect(44.0, 124.0, WIN_W - 88.0, 36.0),
                        0x9499a3,
                        1.0,
                    );

                    self.draw_round_rect(
                        &rt,
                        d2d_rect(32.0, 174.0, 416.0, 48.0),
                        12.0,
                        Some((0x202226, 1.0)),
                        Some((0x2f3239, 1.0, 1.0)),
                    );
                    self.draw_toggle_row(
                        &rt,
                        d2d_rect(32.0, 174.0, 416.0, 48.0),
                        "Chats & Einstellungen behalten",
                        self.opt_keep_data,
                        self.hover == HitId::ToggleKeepData,
                        false,
                    );

                    self.draw_button(
                        &rt,
                        d2d_rect(32.0, 292.0, 202.0, 40.0),
                        "Abbrechen",
                        1,
                        self.hover == HitId::CancelUninstall,
                    );
                    self.draw_button(
                        &rt,
                        d2d_rect(246.0, 292.0, 202.0, 40.0),
                        "Deinstallieren",
                        3,
                        self.hover == HitId::ConfirmUninstall,
                    );
                }

                Screen::Working => {
                    self.draw_logo(&rt, &logo, WIN_W * 0.5, 48.0, 40.0);
                    self.draw_text(
                        &rt,
                        "NextLLMs Code",
                        &self.fonts.hero_title,
                        d2d_rect(32.0, 98.0, WIN_W - 64.0, 28.0),
                        0xf2f3f5,
                        1.0,
                    );

                    self.draw_round_rect(
                        &rt,
                        d2d_rect(32.0, 152.0, 416.0, 108.0),
                        12.0,
                        Some((0x202226, 1.0)),
                        Some((0x2f3239, 1.0, 1.0)),
                    );
                    let pct = (progress * 100.0).round() as i32;
                    self.draw_text(
                        &rt,
                        &stage,
                        &self.fonts.row_label,
                        d2d_rect(50.0, 168.0, 300.0, 24.0),
                        0xedeff2,
                        1.0,
                    );
                    self.draw_text(
                        &rt,
                        &format!("{pct}%"),
                        &self.fonts.pct_right,
                        d2d_rect(354.0, 168.0, 76.0, 24.0),
                        0xff854a,
                        1.0,
                    );
                    self.draw_progress_bar(&rt, d2d_rect(50.0, 204.0, 380.0, 7.0), progress);
                    if tot_mb > 0.0 {
                        self.draw_text(
                            &rt,
                            &format!("{dl_mb:.1} von {tot_mb:.1} MB"),
                            &self.fonts.meta_left,
                            d2d_rect(50.0, 222.0, 220.0, 22.0),
                            0x8a8f99,
                            1.0,
                        );
                        self.draw_text(
                            &rt,
                            &format!("{speed:.1} MB/s"),
                            &self.fonts.meta_right,
                            d2d_rect(280.0, 222.0, 150.0, 22.0),
                            0x8a8f99,
                            1.0,
                        );
                    } else {
                        self.draw_text(
                            &rt,
                            "Einen Moment bitte…",
                            &self.fonts.meta_left,
                            d2d_rect(50.0, 222.0, 300.0, 22.0),
                            0x8a8f99,
                            1.0,
                        );
                    }
                }

                Screen::DoneInstall | Screen::DoneUninstall => {
                    let cx = WIN_W * 0.5;
                    let cy = 96.0;
                    if let Some(bg) = self.brush(&rt, 0x1e8e5a, 0.16) {
                        rt.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: pt(cx, cy),
                                radiusX: 27.0,
                                radiusY: 27.0,
                            },
                            &bg,
                        );
                    }
                    if let Some(ring) = self.brush(&rt, 0x2ebd78, 0.45) {
                        rt.DrawEllipse(
                            &D2D1_ELLIPSE {
                                point: pt(cx, cy),
                                radiusX: 27.0,
                                radiusY: 27.0,
                            },
                            &ring,
                            1.2,
                            None,
                        );
                    }
                    if let Some(fg) = self.brush(&rt, 0x4ade80, 1.0) {
                        rt.DrawLine(
                            pt(cx - 10.0, cy + 0.5),
                            pt(cx - 2.5, cy + 8.0),
                            &fg,
                            2.6,
                            round_stroke.as_ref(),
                        );
                        rt.DrawLine(
                            pt(cx - 2.5, cy + 8.0),
                            pt(cx + 11.0, cy - 6.5),
                            &fg,
                            2.6,
                            round_stroke.as_ref(),
                        );
                    }
                    let title = if self.screen == Screen::DoneInstall {
                        "Installation abgeschlossen"
                    } else {
                        "NextLLMs Code entfernt"
                    };
                    self.draw_text(
                        &rt,
                        title,
                        &self.fonts.hero_title,
                        d2d_rect(32.0, 142.0, WIN_W - 64.0, 28.0),
                        0xf2f3f5,
                        1.0,
                    );
                    self.draw_text(
                        &rt,
                        &stage,
                        &self.fonts.center_sub,
                        d2d_rect(48.0, 176.0, WIN_W - 96.0, 44.0),
                        0x9499a3,
                        1.0,
                    );

                    if self.screen == Screen::DoneInstall {
                        self.draw_button(
                            &rt,
                            d2d_rect(32.0, 292.0, 132.0, 40.0),
                            "Schließen",
                            1,
                            self.hover == HitId::Close,
                        );
                        self.draw_button(
                            &rt,
                            d2d_rect(174.0, 292.0, 274.0, 40.0),
                            "NextLLMs Code öffnen",
                            0,
                            self.hover == HitId::Primary,
                        );
                    } else {
                        self.draw_button(
                            &rt,
                            d2d_rect(160.0, 292.0, 160.0, 40.0),
                            "Fertig",
                            1,
                            self.hover == HitId::Close,
                        );
                    }
                }

                Screen::Error => {
                    let cx = WIN_W * 0.5;
                    let cy = 84.0;
                    if let Some(bg) = self.brush(&rt, 0xd93838, 0.16) {
                        rt.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: pt(cx, cy),
                                radiusX: 25.0,
                                radiusY: 25.0,
                            },
                            &bg,
                        );
                    }
                    if let Some(ring) = self.brush(&rt, 0xe64d4d, 0.45) {
                        rt.DrawEllipse(
                            &D2D1_ELLIPSE {
                                point: pt(cx, cy),
                                radiusX: 25.0,
                                radiusY: 25.0,
                            },
                            &ring,
                            1.2,
                            None,
                        );
                    }
                    if let Some(fg) = self.brush(&rt, 0xf87171, 1.0) {
                        rt.DrawLine(
                            pt(cx, cy - 9.0),
                            pt(cx, cy + 2.5),
                            &fg,
                            2.6,
                            round_stroke.as_ref(),
                        );
                        rt.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: pt(cx, cy + 9.0),
                                radiusX: 1.7,
                                radiusY: 1.7,
                            },
                            &fg,
                        );
                    }
                    self.draw_text(
                        &rt,
                        "Vorgang fehlgeschlagen",
                        &self.fonts.hero_title,
                        d2d_rect(32.0, 126.0, WIN_W - 64.0, 28.0),
                        0xf2f3f5,
                        1.0,
                    );
                    self.draw_text(
                        &rt,
                        &err,
                        &self.fonts.center_sub,
                        d2d_rect(44.0, 160.0, WIN_W - 88.0, 96.0),
                        0xbec3cd,
                        1.0,
                    );
                    self.draw_button(
                        &rt,
                        d2d_rect(32.0, 292.0, 136.0, 40.0),
                        "Schließen",
                        1,
                        self.hover == HitId::Close,
                    );
                    self.draw_button(
                        &rt,
                        d2d_rect(178.0, 292.0, 270.0, 40.0),
                        "Erneut versuchen",
                        0,
                        self.hover == HitId::Retry,
                    );
                }
            }

            if rt.EndDraw(None, None).is_err() {
                self.target = None;
                self.logo_bitmap = None;
            }
        }
    }

    fn save_bmp(&self, out_path: &Path) {
        unsafe {
            let s = self.scale();
            let w = (WIN_W * s).round() as i32;
            let h = (WIN_H * s).round() as i32;
            let hdc_win = GetDC(Some(self.hwnd));
            let hdc_mem = CreateCompatibleDC(Some(hdc_win));
            let hbmp = CreateCompatibleBitmap(hdc_win, w, h);
            let old = SelectObject(hdc_mem, hbmp.into());
            let _ = BitBlt(hdc_mem, 0, 0, w, h, Some(hdc_win), 0, 0, SRCCOPY);

            let mut bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut pixels = vec![0u8; (w * h * 4) as usize];
            GetDIBits(
                hdc_mem,
                hbmp,
                0,
                h as u32,
                Some(pixels.as_mut_ptr() as *mut core::ffi::c_void),
                &mut bmi,
                DIB_RGB_COLORS,
            );

            SelectObject(hdc_mem, old);
            let _ = DeleteObject(hbmp.into());
            let _ = DeleteDC(hdc_mem);
            ReleaseDC(Some(self.hwnd), hdc_win);

            let file_size = 54 + pixels.len() as u32;
            let mut bmp = Vec::with_capacity(file_size as usize);
            bmp.extend_from_slice(b"BM");
            bmp.extend_from_slice(&file_size.to_le_bytes());
            bmp.extend_from_slice(&0u32.to_le_bytes());
            bmp.extend_from_slice(&54u32.to_le_bytes());
            bmp.extend_from_slice(&40u32.to_le_bytes());
            bmp.extend_from_slice(&w.to_le_bytes());
            bmp.extend_from_slice(&h.to_le_bytes());
            bmp.extend_from_slice(&1u16.to_le_bytes());
            bmp.extend_from_slice(&32u16.to_le_bytes());
            bmp.extend_from_slice(&0u32.to_le_bytes());
            bmp.extend_from_slice(&(pixels.len() as u32).to_le_bytes());
            bmp.extend_from_slice(&2835i32.to_le_bytes());
            bmp.extend_from_slice(&2835i32.to_le_bytes());
            bmp.extend_from_slice(&0u32.to_le_bytes());
            bmp.extend_from_slice(&0u32.to_le_bytes());
            bmp.extend_from_slice(&pixels);
            let _ = std::fs::write(out_path, bmp);
        }
    }

    fn dump_screenshots(&mut self, dir: &Path) {
        let _ = std::fs::create_dir_all(dir);
        let dummy_manifest = ReleaseManifest {
            version: "0.5.0".into(),
            notes: "Natives Rust-Design, schneller lokaler Ollama-Support und integrierter Skill-Updater.".into(),
            pub_date: "2026-12-31T12:00:00Z".into(),
            download_url: "https://nextllms.de/downloads/NextLLMs-Code-0.5.0.exe".into(),
            sha256: "00".repeat(32),
            size: 19_622_912,
            critical: false,
            signature: String::new(),
        };
        let capture = |st: &mut Self, name: &str| unsafe {
            let _ = InvalidateRect(Some(st.hwnd), None, false);
            let _ = UpdateWindow(st.hwnd);
            st.render();
            st.save_bmp(&dir.join(name));
        };

        // 1. Fresh install
        self.existing = None;
        self.shared.lock().unwrap().manifest = Some(dummy_manifest.clone());
        self.screen = Screen::Ready;
        capture(self, "1-fresh.bmp");

        // 2. Existing install (update available)
        self.existing = Some(ExistingInstall {
            dir: PathBuf::from(r"C:\Users\Ali\AppData\Local\Programs\NextLLMs Code"),
            exe_path: PathBuf::from(
                r"C:\Users\Ali\AppData\Local\Programs\NextLLMs Code\nextllms-code.exe",
            ),
            version: Some("0.4.30".into()),
        });
        self.screen = Screen::Ready;
        capture(self, "2-installed.bmp");

        // 3. Confirm uninstall
        self.screen = Screen::ConfirmUninstall;
        capture(self, "3-confirm-uninstall.bmp");

        // 4. Downloading
        {
            let mut s = self.shared.lock().unwrap();
            s.progress = 0.64;
            s.downloaded_mb = 12.0;
            s.total_mb = 18.7;
            s.speed_mbps = 24.5;
            s.stage = "Lade v0.5.0 herunter…".into();
        }
        self.screen = Screen::Working;
        capture(self, "4-downloading.bmp");

        // 5. Done install
        self.shared.lock().unwrap().stage = "Version v0.5.0 ist jetzt einsatzbereit.".into();
        self.screen = Screen::DoneInstall;
        capture(self, "5-done-install.bmp");

        // 6. Done uninstall
        self.shared.lock().unwrap().stage =
            "Alle Programmdateien wurden von diesem Gerät entfernt.".into();
        self.screen = Screen::DoneUninstall;
        capture(self, "6-done-uninstall.bmp");
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        windows::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(
            hwnd,
            GWLP_USERDATA,
            cs.lpCreateParams as isize,
        );
        return LRESULT(1);
    }
    let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd, GWLP_USERDATA)
        as *mut AppState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *ptr;

    match msg {
        WM_STATE_UPDATED => {
            let next_screen = state.shared.lock().unwrap().screen.take();
            if let Some(sc) = next_screen {
                if sc == Screen::DoneInstall && state.opt_launch && state.args.update {
                    if let Some(exe) = state.shared.lock().unwrap().installed_exe.clone() {
                        let _ = launch_app(&exe);
                        PostQuitMessage(0);
                        return LRESULT(0);
                    }
                }
                state.screen = sc;
            }
            let _ = InvalidateRect(Some(hwnd), None, false);
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_ANIM && state.screen == Screen::Loading {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            state.render();
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if !state.mouse_tracked {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
                state.mouse_tracked = true;
            }
            let x = (lparam.0 & 0xffff) as i16 as f32 / state.scale();
            let y = ((lparam.0 >> 16) & 0xffff) as i16 as f32 / state.scale();
            let next = state.hit_test(x, y);
            if next != state.hover {
                state.hover = next;
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            let cur = LoadCursorW(
                None,
                if state.hover == HitId::None {
                    IDC_ARROW
                } else {
                    IDC_HAND
                },
            );
            if let Ok(c) = cur {
                SetCursor(Some(c));
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            state.mouse_tracked = false;
            if state.hover != HitId::None {
                state.hover = HitId::None;
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xffff) as i16 as f32 / state.scale();
            let y = ((lparam.0 >> 16) & 0xffff) as i16 as f32 / state.scale();
            if state.hit_test(x, y) == HitId::None && y < 88.0 {
                let _ = ReleaseCapture();
                SendMessageW(
                    hwnd,
                    0x00A1, /* WM_NCLBUTTONDOWN */
                    Some(WPARAM(HTCAPTION as usize)),
                    None,
                );
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xffff) as i16 as f32 / state.scale();
            let y = ((lparam.0 >> 16) & 0xffff) as i16 as f32 / state.scale();
            state.on_click(x, y);
            LRESULT(0)
        }
        WM_DPICHANGED => {
            state.dpi = (wparam.0 & 0xffff) as u32;
            state.target = None;
            state.logo_bitmap = None;
            let _ = InvalidateRect(Some(hwnd), None, false);
            LRESULT(0)
        }
        WM_DESTROY => {
            state.cancel.store(true, Ordering::Relaxed);
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn run_gui(args: CliArgs) -> i32 {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let class_name = wide_null("NextLLMsCodeInstallerWnd");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: LoadIconW(Some(hinst.into()), PCWSTR(1 as *const u16)).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&wc);

        let dpi = GetDpiForSystem().max(96) as f32;
        let w = (WIN_W * dpi / 96.0).round() as i32;
        let h = (WIN_H * dpi / 96.0).round() as i32;
        let sx = GetSystemMetrics(SM_CXSCREEN);
        let sy = GetSystemMetrics(SM_CYSCREEN);
        let x = ((sx - w) / 2).max(0);
        let y = ((sy - h) / 2).max(0);

        let screenshot_dir = args.screenshot_dir.clone();
        let title = wide_null("NextLLMs Code");
        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_POPUP,
            if x > 0 { x } else { CW_USEDEFAULT },
            if y > 0 { y } else { CW_USEDEFAULT },
            w,
            h,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .unwrap();

        let corner_pref: u32 = 2; // DWMWCP_ROUND
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner_pref as *const u32 as *const core::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );

        let state = Box::into_raw(Box::new(AppState::new(hwnd, args)));
        windows::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(
            hwnd,
            GWLP_USERDATA,
            state as isize,
        );

        let _ = ShowWindow(hwnd, SW_SHOW);
        if let Some(dir) = screenshot_dir {
            (*state).dump_screenshots(&dir);
            let _ = Box::from_raw(state);
            return 0;
        }

        if (*state).screen == Screen::Loading {
            (*state).start_fetch();
        }
        let _ = SetTimer(Some(hwnd), TIMER_ANIM, 16, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = Box::from_raw(state);
        msg.wParam.0 as i32
    }
}
