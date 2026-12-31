//! Native runtime shared by the UI and background workers.
use crate::*;
use serde_json::Value;
use std::sync::{mpsc, Arc};
pub type State<'a, T> = &'a T;
pub type Event = (&'static str, Value);
#[derive(Clone)]
pub struct AppHandle(Arc<Inner>);
pub trait Managed {
    fn get(app: &AppHandle) -> &Self;
}
macro_rules! states {
    ($($name:ident:$ty:ty),+) => {
        struct Inner {
            #[cfg(test)] sandbox:tempfile::TempDir,
            tx:mpsc::Sender<Event>,ctx:eframe::egui::Context,
            window:std::sync::atomic::AtomicIsize,
            $($name:$ty),+
        }
        $(impl Managed for $ty {fn get(app:&AppHandle)->&Self {&app.0.$name}})+
        impl AppHandle {
            pub fn new(ctx:eframe::egui::Context)->(Self,mpsc::Receiver<Event>){
                let(tx,rx)=mpsc::channel();
                let app=Self(Arc::new(Inner{#[cfg(test)] sandbox:tempfile::tempdir().unwrap(),tx,ctx,window:Default::default(),$($name:Default::default()),+}));
                *app.state::<ProjectRegistry>().0.lock().unwrap()=load_projects(&app);
                (app,rx)
            }
        }
    }
}
states!(access:AccountAccess,workspace:Workspace,active:ActiveProject,pending:PendingWorkspace,projects:ProjectRegistry,
    chats:local_chats::LocalChats,gateway:gateway::Gateway,files:Attachments,commands:RunningCommand,history:ChangeHistory,
    workers:subagents::SubagentRuns,awake:KeepAwakeState);
impl AppHandle {
    pub fn state<T: Managed>(&self) -> &T {
        T::get(self)
    }
    pub fn path(&self) -> &Self {
        self
    }
    #[cfg(test)]
    pub fn app_data_dir(&self) -> Result<PathBuf, ()> {
        Ok(self.0.sandbox.path().join("roaming"))
    }
    #[cfg(not(test))]
    pub fn app_data_dir(&self) -> Result<PathBuf, ()> {
        dirs::data_dir()
            .map(|p| p.join("de.nextllms.code"))
            .ok_or(())
    }
    #[cfg(test)]
    pub fn app_local_data_dir(&self) -> Result<PathBuf, ()> {
        Ok(self.0.sandbox.path().join("local"))
    }
    #[cfg(not(test))]
    pub fn app_local_data_dir(&self) -> Result<PathBuf, ()> {
        dirs::data_local_dir()
            .map(|p| p.join("de.nextllms.code"))
            .ok_or(())
    }
    pub fn app_config_dir(&self) -> Result<PathBuf, ()> {
        self.app_data_dir()
    }
    pub fn attach_window(&self, context: &eframe::CreationContext<'_>) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(handle) = context.window_handle() {
            if let RawWindowHandle::Win32(handle) = handle.as_raw() {
                self.0.window.store(handle.hwnd.get(), Ordering::Release);
            }
        }
    }
    pub fn detach_window(&self) {
        self.0.window.store(0, Ordering::Release);
    }
    fn wake_hidden_window(&self) {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let window = self.0.window.load(Ordering::Acquire) as windows_sys::Win32::Foundation::HWND;
        if !window.is_null() {
            // A hidden viewport may not process egui commands until Windows
            // presents it again. Ask the owning UI thread to show it first.
            unsafe {
                if IsWindowVisible(window) == 0 {
                    ShowWindowAsync(window, SW_SHOWNA);
                    PostMessageW(window, WM_PAINT, 0, 0);
                }
            }
        }
    }
    #[cfg(all(not(feature = "ui-check"), not(test)))]
    pub fn window_visible(&self) -> bool {
        let window = self.0.window.load(Ordering::Acquire) as windows_sys::Win32::Foundation::HWND;
        !window.is_null()
            && unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(window) != 0 }
    }
    pub fn emit(&self, kind: &'static str, data: impl Serialize) -> Result<(), ()> {
        self.0
            .tx
            .send((kind, serde_json::to_value(data).map_err(|_| ())?))
            .map_err(|_| ())?;
        if matches!(kind, "quick" | "show" | "approval" | "exit") {
            self.wake_hidden_window();
        }
        self.0.ctx.request_repaint();
        Ok(())
    }
    pub fn exit(&self, _: i32) {
        let _ = self.emit("exit", ());
    }
}
#[cfg(test)]
pub fn block_on<T>(f: impl std::future::Future<Output = T>) -> T {
    tokio::runtime::Runtime::new().unwrap().block_on(f)
}
