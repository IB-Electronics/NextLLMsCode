fn main() {
    println!("cargo:rerun-if-env-changed=NEXTLLMS_UPDATE_PUBLIC_KEY");
    tauri_build::build()
}
