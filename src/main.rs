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
        Some("--quit") => platform::quit_engine(),
        _ => {
            let Some(_lock) = platform::InstanceLock::take(w!(r"Local\UMTDeskUi")) else {
                platform::focus_window(w!("UMTDesk"));
                return;
            };
            take_over();
            if platform::engine_window().is_none() {
                let _ = platform::spawn_self(Some("--engine"));
            }
            if let Err(e) = ui::run() {
                // SAFETY: strings outlive the modal call.
                unsafe {
                    MessageBoxW(None, &HSTRING::from(e.to_string()), w!("UMTDesk"), MB_ICONERROR);
                }
            }
        }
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
