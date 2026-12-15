#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    #[cfg(not(target_os = "android"))]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("backup")) {
        if let Err(error) = cordn_backup::desktop::cli(
            &std::env::args().skip(2).collect::<Vec<_>>(),
            env!("CARGO_PKG_VERSION"),
        ) {
            eprintln!("Backup failed: {error:#}");
            std::process::exit(1);
        }
        return;
    }
    cordn_coordinator_app::run();
}
