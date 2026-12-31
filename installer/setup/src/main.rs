#![cfg_attr(not(test), windows_subsystem = "windows")]

mod install;
mod net;
mod ui;

use install::{install_payload, launch_app, uninstall_app, wait_for_pid, CliArgs};
use net::{download_and_verify, fetch_manifest};
use std::sync::atomic::AtomicBool;

fn run_silent(args: CliArgs) -> i32 {
    if let Some(pid) = args.wait_pid {
        wait_for_pid(pid, 30_000);
    }
    if args.uninstall {
        let remove_data = false; // Silent uninstall preserves user data by default.
        return if uninstall_app(&args.product, remove_data).is_ok() {
            0
        } else {
            1
        };
    }

    if let Some(payload) = args.payload.as_ref() {
        let version = args.version.as_deref().unwrap_or(env!("CARGO_PKG_VERSION"));
        match install_payload(payload, version, &args.product, true, false, args.force) {
            Ok(exe) => {
                if !args.no_launch && args.update {
                    let _ = launch_app(&exe);
                }
                0
            }
            Err(code) => code,
        }
    } else {
        let Ok(manifest) = fetch_manifest() else {
            return 1;
        };
        let temp = std::env::temp_dir().join(format!("nlc-silent-{}.exe", manifest.version));
        let cancel = AtomicBool::new(false);
        if download_and_verify(&manifest, &temp, &cancel, |_| {}).is_err() {
            return 1;
        }
        let res = install_payload(
            &temp,
            &manifest.version,
            &args.product,
            true,
            false,
            args.force,
        );
        let _ = std::fs::remove_file(&temp);
        match res {
            Ok(exe) => {
                if !args.no_launch && args.update {
                    let _ = launch_app(&exe);
                }
                0
            }
            Err(code) => code,
        }
    }
}

fn main() {
    let args = CliArgs::from_env();
    let code = if args.silent {
        run_silent(args)
    } else {
        ui::run_gui(args)
    };
    std::process::exit(code);
}
