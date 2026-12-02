#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod command_store;
#[cfg(windows)]
mod commands;
#[cfg(windows)]
mod dialog;
#[cfg(windows)]
mod terminal;

#[cfg(windows)]
fn main() {
    app::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("The Windows client requires Windows.");
}
