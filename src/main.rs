// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 ZapDark contributors
// No console window on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

//! ZapDark: a darker desktop app for WhatsApp Web with several accounts, tray,
//! notifications, downloads, spell checking and custom CSS/JavaScript.
//!
//! zapdark                       open the main window
//! zapdark --hidden              start in the tray
//! zapdark --screenshot out.png  draw ~120 frames, save a picture, exit
//! zapdark --settings [page]     the settings and accounts window
//! zapdark --select <id>         open the main window on an account
//! zapdark --webview <id>        (other systems) one account's WhatsApp window

mod config;
mod icons;
#[cfg(target_os = "linux")]
mod shell;
mod theme;
mod tray;
mod ui;
mod web;

use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut screenshot: Option<PathBuf> = None;
    let mut webview: Option<u32> = None;
    let mut hidden = false;
    let mut settings_page: Option<String> = None;
    let mut select: Option<u32> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--screenshot" => {
                // Inside the AppImage the program starts from its own folder; relative names
                // still mean the folder the person started it from.
                screenshot = args.get(i + 1).map(|a| {
                    let p = PathBuf::from(a);
                    match std::env::var("ZAPDARK_CWD") {
                        Ok(cwd) if p.is_relative() && !cwd.is_empty() => PathBuf::from(cwd).join(p),
                        _ => p,
                    }
                });
                i += 1;
            }
            "--webview" => {
                webview = args.get(i + 1).and_then(|s| s.parse().ok());
                i += 1;
            }
            "--hidden" | "--background" => hidden = true,
            "--settings" => {
                let next = args.get(i + 1).filter(|a| !a.starts_with("--")).cloned();
                if next.is_some() {
                    i += 1;
                }
                settings_page = Some(next.unwrap_or_else(|| "appearance".into()));
            }
            "--select" => {
                select = args.get(i + 1).and_then(|s| s.parse().ok());
                i += 1;
            }
            "-h" | "--help" => {
                println!("{} {}\n\nUsage: zapdark [--hidden] [--screenshot FILE.png]", config::APP_NAME, env!("CARGO_PKG_VERSION"));
                return;
            }
            _ => {}
        }
        i += 1;
    }

    if let Some(id) = webview {
        if let Err(e) = web::run(id) {
            eprintln!("Couldn't open WhatsApp for account {id}: {e}");
            std::process::exit(1);
        }
        return;
    }

    #[allow(unused_variables)]
    let settings = if screenshot.is_some() { config::Settings::default() } else { config::Settings::load() };

    // On Linux the main window holds the account bar and the chats together.
    #[cfg(target_os = "linux")]
    if settings_page.is_none() {
        let hidden = screenshot.is_none() && (hidden || settings.start_hidden);
        if let Err(e) = shell::run(select, screenshot, hidden) {
            eprintln!("{} couldn't start: {e}", config::APP_NAME);
            std::process::exit(1);
        }
        return;
    }
    let _ = select;

    // The settings window (and, elsewhere, the main window with separate chat windows).
    if screenshot.is_none() && settings_page.is_some() && config::instance_running("settings") {
        config::send_instance("settings", &format!("show {}", settings_page.clone().unwrap_or_default()));
        return;
    }
    let start_hidden = false;
    let _ = hidden;

    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title(config::APP_NAME)
        .with_app_id(config::APP_ID)
        .with_inner_size([1180.0, 760.0])
        .with_min_inner_size([760.0, 520.0]);
    if screenshot.is_some() {
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(eframe::egui::WindowLevel::AlwaysOnBottom);
        }
    }

    let mut options = eframe::NativeOptions { viewport, ..Default::default() };
    if screenshot.is_some() {
        options.run_and_return = false;
        #[cfg(target_os = "macos")]
        {
            options.event_loop_builder = Some(Box::new(|b| {
                use winit::platform::macos::EventLoopBuilderExtMacOS;
                b.with_activate_ignoring_other_apps(false);
            }));
        }
    }

    let shot = screenshot.clone();
    if let Err(e) = eframe::run_native(
        config::APP_NAME,
        options,
        Box::new(move |cc| Ok(Box::new(ui::ZapApp::new(cc, shot, start_hidden, settings_page)))),
    ) {
        eprintln!("{} couldn't start: {e}", config::APP_NAME);
        std::process::exit(1);
    }
}
