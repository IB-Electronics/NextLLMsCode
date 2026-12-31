fn main() {
    println!("cargo:rerun-if-env-changed=NEXTLLMS_UPDATE_PUBLIC_KEY");
    println!("cargo:rerun-if-changed=icons/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("icons/icon.ico")
            .set("ProductName", "NextLLMs Code")
            .set("FileDescription", "NextLLMs Code")
            .set("CompanyName", "NextLLMs")
            .compile()
            .unwrap();
    }
}
