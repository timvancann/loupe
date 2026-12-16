// Prevents an extra console window on Windows in release
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--mcp")) {
        if let Err(message) = loupe_lib::mcp::run() {
            eprintln!("{message}");
            std::process::exit(1);
        }
        return;
    }
    loupe_lib::run();
}
