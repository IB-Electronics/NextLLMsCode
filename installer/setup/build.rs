fn main() {
    println!("cargo:rerun-if-env-changed=NEXTLLMS_UPDATE_PUBLIC_KEY");
    println!("cargo:rerun-if-changed=../../src-tauri/icons/icon.ico");

    if std::env::var("NEXTLLMS_UPDATE_PUBLIC_KEY").is_err() {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let key_path = std::path::PathBuf::from(local)
                .join("NextLLMsRelease")
                .join("desktop-update-key.pub");
            if let Ok(key) = std::fs::read_to_string(&key_path) {
                let trimmed = key.trim();
                if !trimmed.is_empty() {
                    println!("cargo:rustc-env=NEXTLLMS_UPDATE_PUBLIC_KEY={trimmed}");
                }
            }
        }
    }

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let manifest = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="0.5.1.0" processorArchitecture="*" name="NextLLMs.Code.Installer" type="win32"/>
  <description>NextLLMs Code Installer</description>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
</assembly>"#;
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../src-tauri/icons/icon.ico")
            .set_manifest(manifest)
            .set("ProductName", "NextLLMs Code Setup")
            .set("FileDescription", "NextLLMs Code Web-Installer")
            .set("CompanyName", "NextLLMs")
            .set("FileVersion", env!("CARGO_PKG_VERSION"))
            .set("ProductVersion", env!("CARGO_PKG_VERSION"));
        res.compile().unwrap();
    }
}
