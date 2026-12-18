// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 DarkHub contributors
// No console window on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

//! DarkHub: a darker desktop app for WhatsApp Web and other messengers, with several accounts,
//! tray, notifications, downloads, spell checking and custom CSS/JavaScript.
//!
//! darkhub                       open the main window
//! darkhub --hidden              start in the tray
//! darkhub --select <id>         open the main window on an account (Linux)
//! darkhub --screenshot out.png  save a picture of the window and exit
//! darkhub --settings [page]     the settings window (Windows and macOS)
//! darkhub --webview <id>        one account's window (Windows and macOS)
//! darkhub --inbox [--select <id>]  the inbox with every account's chats (Windows and macOS)

mod appicon;
mod config;
#[cfg(not(target_os = "linux"))]
mod icons;
#[cfg(target_os = "linux")]
mod chromium;
mod host;
#[cfg(any(not(target_os = "linux"), inbox_check))]
mod inbox;
mod native;
mod pages;
#[cfg(target_os = "linux")]
mod shell;
mod theme;
#[cfg(target_os = "linux")]
mod tray;
#[cfg(target_os = "linux")]
mod vault;
#[cfg(target_os = "linux")]
mod voice;
#[cfg(not(target_os = "linux"))]
mod ui;
mod web;

use std::path::PathBuf;

#[derive(Default)]
struct Args {
    screenshot: Option<PathBuf>,
    hidden: bool,
    select: Option<u32>,
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    settings_page: Option<String>,
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    webview: Option<u32>,
    /// The inbox window (Windows and macOS): every account's chats in one list.
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    inbox: bool,
}

fn parse_args() -> Args {
    let args: Vec<String> = std::env::args().collect();
    let mut a = Args::default();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--screenshot" => {
                // Inside the AppImage the program starts from its own folder; relative names
                // still mean the folder the person started it from.
                a.screenshot = args.get(i + 1).map(|s| {
                    let p = PathBuf::from(s);
                    match std::env::var("DARKHUB_CWD") {
                        Ok(cwd) if p.is_relative() && !cwd.is_empty() => PathBuf::from(cwd).join(p),
                        _ => p,
                    }
                });
                i += 1;
            }
            "--webview" => {
                a.webview = args.get(i + 1).and_then(|s| s.parse().ok());
                i += 1;
            }
            "--hidden" | "--background" => a.hidden = true,
            "--inbox" => a.inbox = true,
            "--settings" => {
                let next = args.get(i + 1).filter(|s| !s.starts_with("--")).cloned();
                if next.is_some() {
                    i += 1;
                }
                a.settings_page = Some(next.unwrap_or_else(|| "appearance".into()));
            }
            "--select" => {
                a.select = args.get(i + 1).and_then(|s| s.parse().ok());
                i += 1;
            }
            "-h" | "--help" => {
                println!("{} {}\n\nUsage: darkhub [--hidden] [--screenshot FILE.png]", config::APP_NAME, env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            _ => {}
        }
        i += 1;
    }
    a
}

fn fail(e: impl std::fmt::Display) -> ! {
    eprintln!("{} couldn't start: {e}", config::APP_NAME);
    std::process::exit(1);
}

/// Linux: one window with the account bar, the chats and the settings.
#[cfg(target_os = "linux")]
fn main() {
    // Chromium's helper processes run this program again: they stop here.
    if let Some(code) = chromium::run_helper_process() {
        std::process::exit(code);
    }
    config::migrate_from_old_name();
    config::finish_removals(&config::Settings::load());
    let a = parse_args();
    let start_hidden = a.screenshot.is_none() && (a.hidden || config::Settings::load().start_hidden);
    if let Err(e) = shell::run(a.select, a.screenshot, start_hidden) {
        fail(e);
    }
}

/// Windows and macOS: an egui main/settings window and a window per account.
#[cfg(not(target_os = "linux"))]
fn main() {
    let a = parse_args();
    if a.webview.is_none() {
        config::migrate_from_old_name();
    }
    if a.webview.is_none() && !a.inbox {
        config::finish_removals(&config::Settings::load());
    }
    if a.inbox {
        if config::heartbeat_fresh("inbox") {
            config::send_instance("inbox", &format!("show {}", a.select.unwrap_or(0)));
            return;
        }
        if let Err(e) = inbox::run(a.select) {
            fail(format!("couldn't open the inbox: {e}"));
        }
        return;
    }
    if let Some(id) = a.webview {
        if let Err(e) = web::run(id) {
            fail(format!("couldn't open account {id}: {e}"));
        }
        return;
    }
    if a.screenshot.is_none() && a.settings_page.is_some() && config::instance_running("settings") {
        config::send_instance("settings", &format!("show {}", a.settings_page.clone().unwrap_or_default()));
        return;
    }
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title(config::APP_NAME)
        .with_app_id(config::APP_ID)
        .with_inner_size([1180.0, 760.0])
        .with_min_inner_size([760.0, 520.0]);
    if let Some(rgba) = appicon::rgba(256) {
        viewport = viewport.with_icon(eframe::egui::IconData { rgba, width: 256, height: 256 });
    }
    if a.screenshot.is_some() {
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(eframe::egui::WindowLevel::AlwaysOnBottom);
        }
    }
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions { viewport, ..Default::default() };
    #[cfg(target_os = "macos")]
    if a.screenshot.is_some() {
        options.event_loop_builder = Some(Box::new(|b| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            b.with_activate_ignoring_other_apps(false);
        }));
    }
    let (shot, page) = (a.screenshot.clone(), a.settings_page.clone());
    if let Err(e) = eframe::run_native(config::APP_NAME, options, Box::new(move |cc| Ok(Box::new(ui::ZapApp::new(cc, shot, page))))) {
        fail(e);
    }
}
