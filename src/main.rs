#![windows_subsystem = "windows"]

mod config;
mod cursor;
mod desktop;
mod engine;
mod gallery;
mod geometry;
mod gfx;
mod i18n;
mod media;
mod monitors;
mod net;
mod platform;
mod player;
mod snow;
mod ui;

use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
use windows::core::{HSTRING, w};

fn main() {
    platform::harden_dll_search();
    match std::env::args().nth(1).as_deref() {
        Some("--engine") => {
            take_over();
            if engine::run().is_err() {
                std::process::exit(1);
            }
        }
        Some("--quit") => platform::quit(),
        Some("--uninstall") => uninstall(),
        _ => {
            let Some(_lock) = platform::InstanceLock::take(w!(r"Local\UMTDeskUi")) else {
                platform::focus_window();
                return;
            };
            take_over();
            if platform::engine_window().is_none() {
                let _ = platform::spawn_self(Some("--engine"));
            }
            if let Err(e) = ui::run() {
                let text = format!("{}\n\n{e}", i18n::strings().no_window);
                // SAFETY: strings outlive the modal call.
                unsafe {
                    MessageBoxW(None, &HSTRING::from(text), w!("UMTDesk"), MB_ICONERROR);
                }
            }
        }
    }
}

/// Leaves Windows as it was: the installer removes the files after this.
fn uninstall() {
    platform::quit();
    let _ = platform::set_autostart(false);
    let dir = config::data_dir();
    let mut config = config::Config::load(&dir);
    if cursor::is_ours()
        && let Some(saved) = config.cursor_backup.take()
        && cursor::restore(&saved).is_ok()
    {
        let _ = config.save(&dir);
    }
}

/// UMTDesk replaces UMTwallpaper: the old engine stops, and the first start imports its settings.
fn take_over() {
    let Some(legacy) = config::legacy_dir() else { return };
    platform::quit_legacy_engine();
    let dir = config::data_dir();
    if !dir.join("config.json").exists() && legacy.join("config.json").exists() {
        config::Config::load_or_import(&dir, Some(&legacy));
        platform::take_over_autostart();
    }
}
