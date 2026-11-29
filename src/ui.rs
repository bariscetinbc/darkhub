// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 ZapDark contributors
//! The main window: accounts, the account page and every settings page.

use crate::config::{self, Account, AccountStatus, CloseBehavior, DownloadBehavior, Settings, ThemeChoice};
use crate::theme::{self, Palette, ACCENTS, AVATARS};
use crate::icons::{self, Icon};
use crate::tray::{SharedTray, Tray, TrayAction};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Id, Key, Layout, Margin, Pos2, Rect, RichText,
    Sense, Stroke, StrokeKind, Vec2,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Child;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Accounts,
    Appearance,
    Notifications,
    Network,
    Downloads,
    Permissions,
    Startup,
    Performance,
    Custom,
    Shortcuts,
    About,
}

const PAGES: &[(Page, Icon, &str, &str)] = &[
    (Page::Accounts, Icon::Users, "Accounts", "Add, rename and remove accounts"),
    (Page::Appearance, Icon::Palette, "Appearance", "Theme, accent colour, scale, tray"),
    (Page::Notifications, Icon::Bell, "Notifications", "What notifications may show"),
    (Page::Network, Icon::Lock, "Privacy and network", "Proxy and WebRTC protection"),
    (Page::Downloads, Icon::Download, "Language and downloads", "Download folder, spell checker"),
    (Page::Permissions, Icon::Mic, "Permissions", "Microphone, camera, screen sharing"),
    (Page::Startup, Icon::Power, "System and startup", "Start with the system, closing"),
    (Page::Performance, Icon::Bolt, "Performance", "Hardware acceleration and cache"),
    (Page::Custom, Icon::Code, "Advanced customizations", "Your own CSS and JavaScript"),
    (Page::Shortcuts, Icon::Keyboard, "Keyboard shortcuts", "Every shortcut in one list"),
    (Page::About, Icon::Info, "About", "Version and credits"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Account,
    Settings(Page),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Unread,
    Open,
}

struct EditDialog {
    id: Option<u32>,
    name: String,
    color: usize,
    notifications: bool,
    enabled: bool,
    user_agent: String,
    custom_mode: String,
}

struct FileEditor {
    path: PathBuf,
    text: String,
    original: String,
}

pub struct ZapApp {
    settings: Settings,
    saved: Settings,
    demo: bool,
    view: View,
    search: String,
    filter: Filter,
    status: HashMap<u32, AccountStatus>,
    last_poll: f64,
    children: HashMap<u32, Child>,
    relaunch: Vec<(u32, f64)>,
    phone: String,
    edit: Option<EditDialog>,
    confirm_remove: Option<u32>,
    confirm_quit: bool,
    quitting: bool,
    tray: Option<Tray>,
    tray_shared: SharedTray,
    tray_sig: (Vec<(u32, String)>, u32, bool),
    toast: Option<(String, f64)>,
    needs_reopen: bool,
    hidden: bool,
    screenshot: Option<PathBuf>,
    frames: u32,
    shot_requested: bool,
    custom_scope: Option<u32>,
    custom_kind: &'static str,
    new_file_name: String,
    editor: Option<FileEditor>,
    dictionaries: Vec<String>,
    started: bool,
    pal: Palette,
}

impl ZapApp {
    pub fn new(cc: &eframe::CreationContext<'_>, screenshot: Option<PathBuf>, start_hidden: bool, page: Option<String>) -> Self {
        let demo = screenshot.is_some();
        let mut settings = if demo { Settings::default() } else { Settings::load() };
        let mut status = HashMap::new();
        if demo {
            settings.accounts = vec![
                Account { id: 1, name: "Personal".into(), color: 0, ..Default::default() },
                Account { id: 2, name: "Work".into(), color: 2, ..Default::default() },
                Account { id: 3, name: "Family".into(), color: 1, notifications: false, ..Default::default() },
                Account { id: 4, name: "Side project".into(), color: 3, ..Default::default() },
            ];
            status.insert(1, AccountStatus { unread: 3, title: "(3) WhatsApp".into(), pid: 1, updated: 0, needs_login: false });
            status.insert(2, AccountStatus { unread: 0, title: "WhatsApp".into(), pid: 1, updated: 0, needs_login: false });
        }
        if settings.accounts.is_empty() {
            settings.accounts.push(Account::default());
        }
        if settings.account(settings.selected).is_none() {
            settings.selected = settings.accounts[0].id;
        }
        let pal = theme::palette(settings.theme, settings.accent, &cc.egui_ctx);
        theme::apply(&cc.egui_ctx, &pal, settings.scale);
        // The tray icon belongs to the main window; this is the settings window.
        let tray_shared = SharedTray::default();
        let tray: Option<Tray> = None;
        let hidden = start_hidden && tray.is_some();
        if !demo {
            config::claim_instance("settings");
            let _ = std::fs::remove_file(config::instance_command_path("settings"));
        }
        if hidden {
            cc.egui_ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
        Self {
            saved: settings.clone(),
            settings,
            demo,
            view: match page.as_deref().or(std::env::var("ZAPDARK_PAGE").ok().filter(|_| demo).as_deref()).and_then(page_from_name) {
                Some(p) => View::Settings(p),
                None => View::Account,
            },
            search: String::new(),
            filter: Filter::All,
            status,
            last_poll: -10.0,
            children: HashMap::new(),
            relaunch: Vec::new(),
            phone: String::new(),
            edit: None,
            confirm_remove: None,
            confirm_quit: false,
            quitting: false,
            tray,
            tray_shared,
            tray_sig: (Vec::new(), 0, false),
            toast: None,
            needs_reopen: false,
            hidden,
            screenshot,
            frames: 0,
            shot_requested: false,
            custom_scope: None,
            custom_kind: "css",
            new_file_name: String::new(),
            editor: None,
            dictionaries: find_dictionaries(),
            started: false,
            pal,
        }
    }

    // ---------- accounts and their windows ----------

    fn is_open(&self, id: u32) -> bool {
        if self.demo {
            return self.status.get(&id).map(|s| s.pid != 0).unwrap_or(false);
        }
        self.status.get(&id).map(|s| s.pid != 0 && pid_alive(s.pid)).unwrap_or(false)
    }

    fn unread(&self, id: u32) -> u32 {
        if self.is_open(id) { self.status.get(&id).map(|s| s.unread).unwrap_or(0) } else { 0 }
    }

    fn total_unread(&self) -> u32 {
        self.settings.accounts.iter().map(|a| self.unread(a.id)).sum()
    }

    fn open_account(&mut self, id: u32) {
        if self.demo {
            return;
        }
        if self.is_open(id) {
            config::send_command(id, "show");
            return;
        }
        let Some(acc) = self.settings.account(id) else { return };
        if acc.is_native() {
            // Native WhatsApp runs in ZapFast's own window.
            if let Err(e) = config::launch_native() {
                self.toast(e);
            }
            return;
        }
        if !acc.enabled {
            let msg = format!("{} is turned off. Turn it on in its settings first.", acc.name);
            self.toast(msg);
            return;
        }
        self.settings.save();
        self.saved = self.settings.clone();
        #[cfg(target_os = "linux")]
        {
            config::show_in_main(Some(id));
            return;
        }
        #[allow(unreachable_code)]
        match std::env::current_exe()
            .and_then(|exe| std::process::Command::new(exe).arg("--webview").arg(id.to_string()).spawn())
        {
            Ok(child) => {
                self.children.insert(id, child);
            }
            Err(e) => self.toast(format!("Couldn't open WhatsApp: {e}")),
        }
    }

    fn close_account(&mut self, id: u32) {
        if self.demo {
            return;
        }
        config::send_command(id, "quit");
    }

    fn open_phone(&mut self) {
        let digits: String = self.phone.chars().filter(|c| c.is_ascii_digit()).collect();
        if digits.len() < 6 {
            self.toast("Type a phone number with its country code, e.g. +49 151 2345678".into());
            return;
        }
        let id = self.settings.selected;
        let url = format!("https://web.whatsapp.com/send?phone={digits}");
        if self.is_open(id) {
            config::send_command(id, &format!("open {url}"));
        } else {
            self.open_account(id);
            let _ = std::fs::create_dir_all(config::account_dir(id));
            let _ = std::fs::write(config::account_dir(id).join("pending"), url);
        }
        self.phone.clear();
    }

    fn reopen_all(&mut self) {
        let now = self.last_poll.max(0.0);
        let ids: Vec<u32> = self.settings.accounts.iter().map(|a| a.id).filter(|id| self.is_open(*id)).collect();
        for id in ids {
            self.close_account(id);
            self.relaunch.push((id, now + 1.5));
        }
        self.needs_reopen = false;
    }

    fn quit_all(&mut self, ctx: &egui::Context) {
        let ids: Vec<u32> = self.settings.accounts.iter().map(|a| a.id).collect();
        for id in ids {
            if self.is_open(id) {
                self.close_account(id);
            }
        }
        if !self.demo {
            self.settings.save();
        }
        if let Some(t) = &self.tray {
            t.stop();
        }
        if !self.demo {
            config::send_instance("main", "quit");
        }
        self.quitting = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn toast(&mut self, text: String) {
        self.toast = Some((text, -1.0));
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let t = ctx.input(|i| i.time);
        if t - self.last_poll < 0.8 {
            return;
        }
        self.last_poll = t;
        if self.demo {
            return;
        }
        let mut done = Vec::new();
        for (id, child) in self.children.iter_mut() {
            if let Ok(Some(_)) = child.try_wait() {
                done.push(*id);
            }
        }
        for id in done {
            self.children.remove(&id);
            if let Some(s) = self.status.get_mut(&id) {
                s.pid = 0;
            }
        }
        for a in &self.settings.accounts {
            if let Some(s) = AccountStatus::load(a.id) {
                let keep_closed = s.pid != 0 && !pid_alive(s.pid);
                let mut s = s;
                if keep_closed {
                    s.pid = 0;
                }
                self.status.insert(a.id, s);
            }
        }
        // Pending "open chat" requests once a freshly started window is up.
        for a in self.settings.accounts.clone() {
            let pending = config::account_dir(a.id).join("pending");
            if pending.exists()
                && self.is_open(a.id)
                && self.status.get(&a.id).map(|s| !s.title.is_empty()).unwrap_or(false)
            {
                if let Ok(url) = std::fs::read_to_string(&pending) {
                    config::send_command(a.id, &format!("open {url}"));
                }
                let _ = std::fs::remove_file(pending);
            }
        }
        // Windows waiting to be reopened after a settings change.
        let due: Vec<u32> = self.relaunch.iter().filter(|(_, at)| t >= *at).map(|(id, _)| *id).collect();
        for id in due {
            if !self.is_open(id) {
                self.relaunch.retain(|(i, _)| *i != id);
                self.open_account(id);
            }
        }
        // Asked to show a page by the main window.
        if let Some(cmd) = config::take_instance_command("settings") {
            if let Some(p) = cmd.strip_prefix("show ").and_then(page_from_name) {
                self.view = View::Settings(p);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if !self.settings.tray_icon {
            if let Some(tr) = self.tray.take() {
                tr.stop();
            }
        }
        let sig = (account_names(&self.settings), self.total_unread(), self.settings.tray_unread_badge);
        if sig != self.tray_sig {
            if let Some(tr) = &self.tray {
                tr.update(sig.0.clone(), sig.1, sig.2);
            }
            self.tray_sig = sig;
        }
        // Save settings when they changed.
        if self.settings != self.saved {
            let reopen = needs_reopen(&self.saved, &self.settings);
            if self.saved.autostart != self.settings.autostart || self.saved.start_hidden != self.settings.start_hidden {
                config::apply_autostart(self.settings.autostart, self.settings.start_hidden);
            }
            self.settings.save();
            self.saved = self.settings.clone();
            if reopen && self.settings.accounts.iter().any(|a| self.is_open(a.id)) {
                self.needs_reopen = true;
            }
        }
    }

    fn handle_tray(&mut self, ctx: &egui::Context) {
        let actions: Vec<TrayAction> = match self.tray_shared.lock() {
            Ok(mut s) => std::mem::take(&mut s.actions),
            Err(_) => Vec::new(),
        };
        for a in actions {
            match a {
                TrayAction::Show => {
                    self.hidden = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                TrayAction::OpenAccount(id) => {
                    self.settings.selected = id;
                    self.open_account(id);
                }
                TrayAction::Quit => self.quit_all(ctx),
            }
        }
    }

    fn handle_close(&mut self, ctx: &egui::Context) {
        // This is the settings window: closing it just closes it.
        if ctx.input(|i| i.viewport().close_requested()) && !self.demo {
            config::release_instance("settings");
        }
        if !self.quitting {
            return;
        }
        if self.quitting || !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        if self.demo {
            return;
        }
        match self.settings.close_behavior {
            CloseBehavior::Background => {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                if self.tray.is_some() {
                    self.hidden = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                } else {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
            }
            CloseBehavior::Quit => {
                if self.settings.confirm_quit {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    self.confirm_quit = true;
                } else {
                    self.quit_all(ctx);
                }
            }
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let typing = ctx.egui_wants_keyboard_input();
        let (cmd, keys): (bool, Vec<Key>) = ctx.input(|i| {
            (
                i.modifiers.command,
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::Key { key, pressed: true, .. } => Some(*key),
                        _ => None,
                    })
                    .collect(),
            )
        });
        if !cmd {
            if keys.contains(&Key::Escape) && !typing {
                self.view = View::Account;
            }
            return;
        }
        let nums = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
        for k in keys {
            if let Some(n) = nums.iter().position(|x| *x == k) {
                if let Some(a) = self.settings.accounts.get(n) {
                    self.settings.selected = a.id;
                    self.view = View::Account;
                }
            }
            match k {
                Key::Comma => self.view = View::Settings(Page::Appearance),
                Key::O => {
                    let id = self.settings.selected;
                    self.open_account(id);
                }
                Key::R => {
                    let id = self.settings.selected;
                    if self.is_open(id) {
                        config::send_command(id, "reload");
                    }
                }
                Key::N => self.new_account_dialog(),
                Key::Q => self.quit_all(ctx),
                _ => {}
            }
        }
    }

    fn new_account_dialog(&mut self) {
        if self.settings.accounts.len() >= config::MAX_ACCOUNTS {
            self.toast(format!("Account limit of {} reached.", config::MAX_ACCOUNTS));
            return;
        }
        let n = self.settings.accounts.len();
        self.edit = Some(EditDialog {
            id: None,
            name: format!("Account {}", n + 1),
            color: n % AVATARS.len(),
            notifications: true,
            enabled: true,
            user_agent: "Default".into(),
            custom_mode: "inherit".into(),
        });
    }

    fn edit_account_dialog(&mut self, id: u32) {
        if let Some(a) = self.settings.account(id) {
            self.edit = Some(EditDialog {
                id: Some(id),
                name: a.name.clone(),
                color: a.color,
                notifications: a.notifications,
                enabled: a.enabled,
                user_agent: a.user_agent.clone(),
                custom_mode: a.custom_mode.clone(),
            });
        }
    }
}

fn account_names(s: &Settings) -> Vec<(u32, String)> {
    s.accounts.iter().map(|a| (a.id, a.name.clone())).collect()
}

fn needs_reopen(a: &Settings, b: &Settings) -> bool {
    a.theme != b.theme
        || a.accent != b.accent
        || a.darken_whatsapp != b.darken_whatsapp
        || a.proxy_enabled != b.proxy_enabled
        || a.proxy_host != b.proxy_host
        || a.proxy_port != b.proxy_port
        || a.proxy_type != b.proxy_type
        || a.webrtc_protection != b.webrtc_protection
        || a.spellcheck != b.spellcheck
        || a.spell_languages != b.spell_languages
        || a.hardware_acceleration != b.hardware_acceleration
        || a.custom_css != b.custom_css
        || a.custom_js != b.custom_js
        || a.allow_camera != b.allow_camera
        || a.allow_microphone != b.allow_microphone
        || a.allow_screen != b.allow_screen
        || a.allow_location != b.allow_location
        || a.allow_clipboard != b.allow_clipboard
}

fn pid_alive(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        std::path::Path::new(&format!("/proc/{pid}")).exists()
    }
    #[cfg(not(target_os = "linux"))]
    {
        pid != 0
    }
}

fn find_dictionaries() -> Vec<String> {
    let mut out = Vec::new();
    for dir in ["/usr/share/hunspell", "/usr/share/myspell", "/usr/share/myspell/dicts"] {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().and_then(|e| e.to_str()) == Some("dic") {
                    if let Some(s) = p.file_stem().and_then(|s| s.to_str()) {
                        if !out.contains(&s.to_string()) {
                            out.push(s.to_string());
                        }
                    }
                }
            }
        }
    }
    out.sort();
    out
}

// ---------- drawing helpers ----------

fn avatar(ui: &mut egui::Ui, name: &str, color: usize, size: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    paint_avatar(ui.painter(), rect.center(), name, color, size);
    resp
}

fn paint_avatar(p: &egui::Painter, c: Pos2, name: &str, color: usize, size: f32) {
    let (bg, fg) = AVATARS[color % AVATARS.len()];
    let r = size / 2.0;
    p.circle_filled(c, r, bg);
    p.circle_filled(c + Vec2::new(-r * 0.22, -r * 0.28), r * 0.55, bg.lerp_to_gamma(fg, 0.10));
    let initial: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into());
    p.text(c, Align2::CENTER_CENTER, initial, FontId::proportional(size * 0.44), fg);
}

fn icon_button(ui: &mut egui::Ui, pal: &Palette, icon: Icon, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
    if resp.hovered() {
        ui.painter().circle_filled(rect.center(), 18.0, pal.surface_hover);
    }
    icons::paint(ui.painter(), rect.center(), icon, pal.secondary, 20.0);
    resp.on_hover_text(tip)
}

fn pill_button(ui: &mut egui::Ui, pal: &Palette, text: &str, primary: bool) -> egui::Response {
    let (fill, fg, stroke) = if primary {
        (pal.accent, pal.on_accent, Stroke::NONE)
    } else {
        (Color32::TRANSPARENT, pal.accent, Stroke::new(1.0, pal.surface_active))
    };
    ui.add(
        egui::Button::new(RichText::new(text).color(fg).strong())
            .fill(fill)
            .stroke(stroke)
            .corner_radius(CornerRadius::same(20))
            .min_size(Vec2::new(0.0, 38.0)),
    )
}

fn chip(ui: &mut egui::Ui, pal: &Palette, text: &str, count: u32, active: bool) -> egui::Response {
    let label = if count > 0 { format!("{text}  {count}") } else { text.to_string() };
    let color = if active { pal.accent } else { pal.secondary };
    let galley = ui.painter().layout_no_wrap(label, FontId::proportional(14.0), color);
    let size = Vec2::new(galley.size().x + 26.0, 32.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let fill = if active {
        pal.accent.gamma_multiply(0.16)
    } else if resp.hovered() {
        pal.surface_hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, CornerRadius::same(16), fill);
    if !active {
        ui.painter().rect_stroke(rect, CornerRadius::same(16), Stroke::new(1.0, pal.surface_active), StrokeKind::Inside);
    }
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
    resp
}

fn toggle(ui: &mut egui::Ui, pal: &Palette, on: &mut bool) -> egui::Response {
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(42.0, 24.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let enabled = ui.is_enabled();
    let mut bg = pal.surface_active.lerp_to_gamma(pal.accent, t);
    if !enabled {
        bg = bg.gamma_multiply(0.5);
    }
    ui.painter().rect_filled(rect, CornerRadius::same(12), bg);
    let x = egui::lerp(rect.left() + 12.0..=rect.right() - 12.0, t);
    let knob = if *on { pal.on_accent } else { pal.secondary };
    ui.painter().circle_filled(Pos2::new(x, rect.center().y), 9.0, knob);
    resp
}

/// Subtle doodle wallpaper behind the account page, drawn from simple shapes.
fn paint_wallpaper(p: &egui::Painter, rect: Rect, pal: &Palette) {
    p.rect_filled(rect, 0.0, pal.chat);
    let c = pal.doodle;
    let s = Stroke::new(1.6, c);
    let step = 78.0;
    let mut seed: u32 = 7;
    let mut rnd = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed % 1000) as f32 / 1000.0
    };
    let mut y = rect.top() - 20.0;
    let mut row = 0;
    while y < rect.bottom() + step {
        let mut x = rect.left() - 20.0 + if row % 2 == 0 { 0.0 } else { step / 2.0 };
        while x < rect.right() + step {
            let at = Pos2::new(x, y) + Vec2::new(rnd() * 30.0, rnd() * 30.0);
            match (rnd() * 7.0) as u32 {
                0 => {
                    p.circle_stroke(at, 9.0, s);
                }
                1 => {
                    p.line_segment([at + Vec2::new(-7.0, 0.0), at + Vec2::new(7.0, 0.0)], s);
                    p.line_segment([at + Vec2::new(0.0, -7.0), at + Vec2::new(0.0, 7.0)], s);
                }
                2 => {
                    p.rect_stroke(Rect::from_center_size(at, Vec2::splat(15.0)), CornerRadius::same(4), s, StrokeKind::Middle);
                }
                3 => {
                    p.circle_filled(at, 3.0, c);
                }
                4 => {
                    p.rect_stroke(Rect::from_center_size(at, Vec2::new(22.0, 15.0)), CornerRadius::same(6), s, StrokeKind::Middle);
                    p.line_segment([at + Vec2::new(-6.0, 7.5), at + Vec2::new(-10.0, 12.0)], s);
                }
                5 => {
                    for k in 0..4 {
                        let d = Vec2::angled(k as f32 * std::f32::consts::FRAC_PI_4) * 7.0;
                        p.line_segment([at - d, at + d], s);
                    }
                }
                _ => {
                    p.circle_stroke(at + Vec2::new(-4.0, 0.0), 4.5, s);
                    p.circle_stroke(at + Vec2::new(4.0, 0.0), 4.5, s);
                }
            }
            x += step;
        }
        y += step * 0.72;
        row += 1;
    }
}

fn card<R>(ui: &mut egui::Ui, pal: &Palette, title: &str, subtitle: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.add_space(6.0);
    ui.label(RichText::new(title).size(15.5).strong().color(pal.text));
    if !subtitle.is_empty() {
        ui.label(RichText::new(subtitle).size(13.0).color(pal.dim));
    }
    ui.add_space(2.0);
    let r = egui::Frame::new()
        .fill(pal.panel)
        .stroke(Stroke::new(1.0, pal.outline))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::symmetric(16, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner;
    ui.add_space(10.0);
    r
}

/// One settings line: label and help on the left, the control on the right.
fn row(ui: &mut egui::Ui, pal: &Palette, label: &str, help: &str, control: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(46.0);
        ui.vertical(|ui| {
            ui.add_space(4.0);
            ui.label(RichText::new(label).color(pal.text));
            if !help.is_empty() {
                ui.label(RichText::new(help).size(12.5).color(pal.dim));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control);
    });
}

fn switch_row(ui: &mut egui::Ui, pal: &Palette, label: &str, help: &str, value: &mut bool) {
    row(ui, pal, label, help, |ui| {
        toggle(ui, pal, value);
    });
}

fn divider(ui: &mut egui::Ui, pal: &Palette) {
    let r = ui.available_rect_before_wrap();
    ui.painter()
        .line_segment([Pos2::new(r.left(), r.top()), Pos2::new(r.right(), r.top())], Stroke::new(1.0, pal.outline));
    ui.add_space(1.0);
}

fn text_field(ui: &mut egui::Ui, pal: &Palette, value: &mut String, hint: &str, width: f32, password: bool) -> egui::Response {
    ui.add(
        egui::TextEdit::singleline(value)
            .hint_text(RichText::new(hint).color(pal.dim))
            .password(password)
            .desired_width(width)
            .margin(Margin::symmetric(10, 7))
            .background_color(pal.surface),
    )
}

fn segmented<T: PartialEq + Copy>(ui: &mut egui::Ui, pal: &Palette, value: &mut T, options: &[(T, &str)]) {
    egui::Frame::new()
        .fill(pal.surface)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.horizontal(|ui| {
                for (v, label) in options.iter() {
                    let on = *value == *v;
                    let b = egui::Button::new(RichText::new(*label).color(if on { pal.on_accent } else { pal.secondary }))
                        .fill(if on { pal.accent } else { Color32::TRANSPARENT })
                        .corner_radius(CornerRadius::same(8));
                    if ui.add(b).clicked() {
                        *value = *v;
                    }
                }
            });
        });
}

fn short_path(p: &std::path::Path) -> String {
    if let Some(home) = directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf()) {
        if let Ok(rest) = p.strip_prefix(&home) {
            return format!("~/{}", rest.display());
        }
    }
    p.display().to_string()
}

impl eframe::App for ZapApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_tray(ctx);
        self.handle_close(ctx);
        if self.hidden {
            self.poll(ctx);
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
    }

    fn clear_color(&self, _v: &egui::Visuals) -> [f32; 4] {
        self.pal.window.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let pal = theme::palette(self.settings.theme, self.settings.accent, &ctx);
        theme::apply(&ctx, &pal, self.settings.scale);
        self.pal = pal;

        if !self.started {
            self.started = true;
            if self.settings.open_on_start && !self.demo && cfg!(not(target_os = "linux")) {
                let sel = self.settings.selected;
                if self.settings.account(sel).map(|a| a.enabled).unwrap_or(false) {
                    self.open_account(sel);
                }
            }
        }

        self.poll(&ctx);
        self.shortcuts(&ctx);

        if self.settings.account_sidebar {
            self.rail(ui, &pal);
        }
        self.side_list(ui, &pal);
        egui::CentralPanel::no_frame()
            .frame(egui::Frame::new().fill(pal.window))
            .show(ui, |ui| match self.view {
                View::Account => self.account_page(ui, &pal),
                View::Settings(p) => self.settings_page(ui, &pal, p),
            });

        self.dialogs(&ctx, &pal);
        self.toast_overlay(&ctx, &pal);

        ctx.request_repaint_after(std::time::Duration::from_secs(1));

        if let Some(path) = self.screenshot.clone() {
            self.frames += 1;
            ctx.request_repaint();
            if self.frames >= 120 && !self.shot_requested {
                self.shot_requested = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                    let [w, h] = img.size;
                    let mut buf = Vec::with_capacity(w * h * 4);
                    for p in &img.pixels {
                        buf.extend_from_slice(&p.to_array());
                    }
                    if let Some(parent) = path.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    match image::save_buffer(&path, &buf, w as u32, h as u32, image::ColorType::Rgba8) {
                        Ok(()) => {
                            eprintln!("saved {}", path.display());
                            std::process::exit(0);
                        }
                        Err(e) => {
                            eprintln!("couldn't save screenshot: {e}");
                            std::process::exit(1);
                        }
                    }
                })));
            }
        }
    }
}

impl ZapApp {
    fn rail(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        egui::Panel::left("rail")
            .exact_size(68.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(pal.window).inner_margin(Margin::symmetric(0, 12)))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 10.0;
                    for a in self.settings.accounts.clone() {
                        let selected = a.id == self.settings.selected && self.view == View::Account;
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(68.0, 46.0), Sense::click());
                        let c = rect.center();
                        if selected {
                            ui.painter().rect_filled(
                                Rect::from_min_size(Pos2::new(rect.left(), c.y - 14.0), Vec2::new(4.0, 28.0)),
                                CornerRadius::same(2),
                                pal.accent,
                            );
                        }
                        if resp.hovered() || selected {
                            ui.painter().circle_filled(c, 23.0, pal.surface_active);
                        }
                        paint_avatar(ui.painter(), c, &a.name, a.color, 40.0);
                        if !a.enabled {
                            ui.painter().circle_filled(c, 20.0, pal.window.gamma_multiply(0.6));
                        }
                        let unread = self.unread(a.id);
                        if unread > 0 {
                            let b = c + Vec2::new(14.0, -14.0);
                            ui.painter().circle_filled(b, 9.5, pal.accent);
                            ui.painter().circle_stroke(b, 9.5, Stroke::new(2.0, pal.window));
                            ui.painter().text(b, Align2::CENTER_CENTER, unread.min(99).to_string(), FontId::proportional(10.5), pal.on_accent);
                        } else if self.is_open(a.id) {
                            let b = c + Vec2::new(14.0, 14.0);
                            ui.painter().circle_filled(b, 5.5, pal.accent);
                            ui.painter().circle_stroke(b, 5.5, Stroke::new(2.0, pal.window));
                        }
                        if resp.clicked() {
                            self.settings.selected = a.id;
                            self.view = View::Account;
                        }
                        if resp.double_clicked() {
                            self.open_account(a.id);
                        }
                        resp.on_hover_text(&a.name);
                    }
                    if self.settings.accounts.len() < config::MAX_ACCOUNTS {
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(68.0, 46.0), Sense::click());
                        let c = rect.center();
                        let col = if resp.hovered() { pal.accent } else { pal.surface_active };
                        ui.painter().circle_stroke(c, 19.0, Stroke::new(1.5, col));
                        ui.painter().text(c, Align2::CENTER_CENTER, "+", FontId::proportional(22.0), pal.secondary);
                        if resp.on_hover_text("Add account").clicked() {
                            self.new_account_dialog();
                        }
                    }
                });
                ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                    let on = matches!(self.view, View::Settings(_));
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(68.0, 44.0), Sense::click());
                    if on || resp.hovered() {
                        ui.painter().circle_filled(rect.center(), 19.0, pal.surface_active);
                    }
                    icons::paint(ui.painter(), rect.center(), Icon::Gear, if on { pal.accent } else { pal.secondary }, 22.0);
                    if resp.on_hover_text("Settings").clicked() {
                        self.view = if on { View::Account } else { View::Settings(Page::Appearance) };
                    }
                });
            });
    }

    fn side_list(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        egui::Panel::left("list")
            .default_size(330.0)
            .size_range(260.0..=460.0)
            .resizable(true)
            .show_separator_line(true)
            .frame(egui::Frame::new().fill(pal.panel).inner_margin(Margin::symmetric(12, 12)))
            .show(ui, |ui| {
                let in_settings = matches!(self.view, View::Settings(_));
                ui.horizontal(|ui| {
                    ui.set_min_height(48.0);
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
                    ui.painter().circle_filled(rect.center(), 20.0, pal.surface);
                    ui.painter().circle_stroke(rect.center(), 11.0, Stroke::new(4.0, pal.accent));
                    ui.add_space(4.0);
                    ui.label(RichText::new(if in_settings { "Settings" } else { "Accounts" }).size(23.0).strong().color(pal.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if icon_button(ui, pal, Icon::Gear, "Settings (Ctrl+,)").clicked() {
                            self.view = if in_settings { View::Account } else { View::Settings(Page::Appearance) };
                        }
                        if icon_button(ui, pal, Icon::Pencil, "New account (Ctrl+N)").clicked() {
                            self.new_account_dialog();
                        }
                        if icon_button(ui, pal, Icon::Sidebar, "Show or hide the account bar").clicked() {
                            self.settings.account_sidebar = !self.settings.account_sidebar;
                        }
                    });
                });
                ui.add_space(6.0);
                egui::Frame::new()
                    .fill(pal.surface)
                    .corner_radius(CornerRadius::same(20))
                    .inner_margin(Margin::symmetric(14, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                            icons::paint(ui.painter(), r.center(), Icon::Search, pal.dim, 17.0);
                            ui.add(
                                egui::TextEdit::singleline(&mut self.search)
                                    .hint_text(RichText::new("Search").color(pal.dim))
                                    .frame(egui::Frame::NONE)
                                    .desired_width(f32::INFINITY),
                            );
                        });
                    });
                ui.add_space(8.0);
                if in_settings {
                    self.settings_list(ui, pal);
                } else {
                    self.account_list(ui, pal);
                }
            });
    }

    fn account_list(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        let unread_n = self.settings.accounts.iter().filter(|a| self.unread(a.id) > 0).count() as u32;
        let open_n = self.settings.accounts.iter().filter(|a| self.is_open(a.id)).count() as u32;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (f, label, n) in [(Filter::All, "All", 0), (Filter::Unread, "Unread", unread_n), (Filter::Open, "Open", open_n)] {
                if chip(ui, pal, label, n, self.filter == f).clicked() {
                    self.filter = f;
                }
            }
        });
        ui.add_space(8.0);
        let q = self.search.to_lowercase();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for a in self.settings.accounts.clone() {
                if !q.is_empty() && !a.name.to_lowercase().contains(&q) {
                    continue;
                }
                let open = self.is_open(a.id);
                let unread = self.unread(a.id);
                match self.filter {
                    Filter::Unread if unread == 0 => continue,
                    Filter::Open if !open => continue,
                    _ => {}
                }
                let selected = a.id == self.settings.selected && self.view == View::Account;
                let w = ui.available_width();
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 76.0), Sense::click());
                let p = ui.painter();
                if selected {
                    p.rect_filled(rect, CornerRadius::same(12), pal.surface_active);
                } else if resp.hovered() {
                    p.rect_filled(rect, CornerRadius::same(12), pal.surface_hover);
                }
                paint_avatar(p, Pos2::new(rect.left() + 36.0, rect.center().y), &a.name, a.color, 50.0);
                let tx = rect.left() + 74.0;
                p.text(Pos2::new(tx, rect.top() + 26.0), Align2::LEFT_CENTER, &a.name, FontId::proportional(16.5), pal.text);
                let (line, col) = if !a.enabled {
                    ("Turned off".to_string(), pal.dim)
                } else if unread > 0 {
                    (format!("{unread} unread chat{}", if unread == 1 { "" } else { "s" }), pal.accent)
                } else if open {
                    ("Open · all caught up".to_string(), pal.secondary)
                } else {
                    ("Not open · double-click to open".to_string(), pal.dim)
                };
                let ly = rect.top() + 52.0;
                let mut lx = tx;
                if open && unread == 0 {
                    let tick = Color32::from_rgb(0x53, 0xbd, 0xeb);
                    icons::paint(p, Pos2::new(lx + 6.0, ly), Icon::Check, tick, 13.0);
                    icons::paint(p, Pos2::new(lx + 11.0, ly), Icon::Check, tick, 13.0);
                    lx += 18.0;
                }
                p.text(Pos2::new(lx, ly), Align2::LEFT_CENTER, line, FontId::proportional(14.5), col);
                let right = rect.right() - 12.0;
                if open {
                    p.text(Pos2::new(right, rect.top() + 26.0), Align2::RIGHT_CENTER, "open", FontId::proportional(12.5), if unread > 0 { pal.accent } else { pal.dim });
                }
                if unread > 0 {
                    let b = Pos2::new(right - 12.0, ly);
                    p.rect_filled(Rect::from_center_size(b, Vec2::new(26.0, 22.0)), CornerRadius::same(11), pal.accent);
                    p.text(b, Align2::CENTER_CENTER, unread.min(999).to_string(), FontId::proportional(12.5), pal.on_accent);
                } else if !a.notifications {
                    icons::paint(p, Pos2::new(right - 8.0, ly), Icon::BellOff, pal.dim, 16.0);
                }
                if resp.clicked() {
                    self.settings.selected = a.id;
                    self.view = View::Account;
                }
                if resp.double_clicked() {
                    self.open_account(a.id);
                }
                resp.context_menu(|ui| {
                    if ui.button("Open WhatsApp").clicked() {
                        self.open_account(a.id);
                    }
                    if ui.button("Edit account…").clicked() {
                        self.edit_account_dialog(a.id);
                    }
                    if open && ui.button("Close window").clicked() {
                        self.close_account(a.id);
                    }
                    if self.settings.accounts.len() > 1 && ui.button("Remove…").clicked() {
                        self.confirm_remove = Some(a.id);
                    }
                });
            }
        });
    }

    fn settings_list(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        let q = self.search.to_lowercase();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (page, icon, title, sub) in PAGES {
                if !q.is_empty() && !title.to_lowercase().contains(&q) && !sub.to_lowercase().contains(&q) {
                    continue;
                }
                let selected = self.view == View::Settings(*page);
                let w = ui.available_width();
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 60.0), Sense::click());
                let p = ui.painter();
                if selected {
                    p.rect_filled(rect, CornerRadius::same(12), pal.surface_active);
                } else if resp.hovered() {
                    p.rect_filled(rect, CornerRadius::same(12), pal.surface_hover);
                }
                let ic = Pos2::new(rect.left() + 28.0, rect.center().y);
                p.circle_filled(ic, 18.0, if selected { pal.accent.gamma_multiply(0.2) } else { pal.surface });
                icons::paint(p, ic, *icon, if selected { pal.accent } else { pal.secondary }, 18.0);
                p.text(Pos2::new(rect.left() + 58.0, rect.top() + 21.0), Align2::LEFT_CENTER, *title, FontId::proportional(15.5), pal.text);
                p.text(Pos2::new(rect.left() + 58.0, rect.top() + 41.0), Align2::LEFT_CENTER, *sub, FontId::proportional(12.5), pal.dim);
                if resp.clicked() {
                    self.view = View::Settings(*page);
                }
            }
        });
    }

    fn account_page(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        let Some(acc) = self.settings.account(self.settings.selected).cloned() else { return };
        let open = self.is_open(acc.id);
        let unread = self.unread(acc.id);
        egui::Panel::top("acc_header")
            .exact_size(72.0)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(pal.panel).inner_margin(Margin::symmetric(16, 10)))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    if avatar(ui, &acc.name, acc.color, 48.0).on_hover_text("Edit account").clicked() {
                        self.edit_account_dialog(acc.id);
                    }
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.add_space(2.0);
                        ui.label(RichText::new(&acc.name).size(17.5).strong().color(pal.text));
                        let (s, c) = if !acc.enabled {
                            ("turned off".to_string(), pal.dim)
                        } else if open && unread > 0 {
                            (format!("open · {unread} unread"), pal.accent)
                        } else if open {
                            ("open".to_string(), pal.accent)
                        } else {
                            ("not open".to_string(), pal.dim)
                        };
                        ui.label(RichText::new(s).size(14.0).color(c));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let r = icon_button(ui, pal, Icon::More, "More");
                        egui::Popup::menu(&r).show(|ui| {
                            ui.set_min_width(200.0);
                            if ui.button("Edit account…").clicked() {
                                self.edit_account_dialog(acc.id);
                            }
                            if ui.button("Open account folder").clicked() {
                                let d = config::account_dir(acc.id);
                                let _ = std::fs::create_dir_all(&d);
                                config::open_external(&d.display().to_string());
                            }
                            if ui.button("Open downloads folder").clicked() {
                                config::open_external(&self.settings.download_folder().display().to_string());
                            }
                            if open && ui.button("Close window").clicked() {
                                self.close_account(acc.id);
                            }
                            if self.settings.accounts.len() > 1
                                && ui.button(RichText::new("Remove account…").color(pal.danger)).clicked()
                            {
                                self.confirm_remove = Some(acc.id);
                            }
                        });
                        if icon_button(ui, pal, Icon::Reload, "Reload WhatsApp (Ctrl+R)").clicked() && open {
                            config::send_command(acc.id, "reload");
                        }
                        if icon_button(ui, pal, Icon::Bell, "Notification settings").clicked() {
                            self.view = View::Settings(Page::Notifications);
                        }
                    });
                });
            });

        // Body: wallpaper everywhere below the header.
        let body = ui.available_rect_before_wrap();
        paint_wallpaper(&ui.painter().with_clip_rect(body), body, pal);

        // Composer-like bar at the bottom: start a chat with any number.
        egui::Panel::bottom("acc_composer")
            .exact_size(92.0)
            .show_separator_line(false)
            .frame(egui::Frame::new().inner_margin(Margin { left: 16, right: 16, top: 10, bottom: 6 }))
            .show(ui, |ui| {
                egui::Frame::new()
                    .fill(pal.panel)
                    .stroke(Stroke::new(1.5, pal.accent.gamma_multiply(0.8)))
                    .corner_radius(CornerRadius::same(26))
                    .inner_margin(Margin::symmetric(14, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("+").size(24.0).color(pal.secondary));
                            ui.add_space(4.0);
                            let (r, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                            icons::paint(ui.painter(), r.center(), Icon::Phone, pal.secondary, 18.0);
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut self.phone)
                                    .hint_text(RichText::new("Message a phone number…").color(pal.dim))
                                    .frame(egui::Frame::NONE)
                                    .font(FontId::proportional(16.0))
                                    .desired_width(ui.available_width() - 44.0),
                            );
                            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                            let (rect, send) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
                            let empty = self.phone.is_empty();
                            ui.painter().circle_filled(rect.center(), 17.0, if empty { pal.surface } else { pal.accent });
                            icons::paint(ui.painter(), rect.center() + Vec2::new(1.0, 0.0), Icon::Send, if empty { pal.dim } else { pal.on_accent }, 16.0);
                            if (enter || send.on_hover_text("Open this chat").clicked()) && !empty {
                                self.open_phone();
                            }
                        });
                    });
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Enter opens the chat · Ctrl+O opens WhatsApp · Ctrl+1…9 switches account · Ctrl+, settings")
                        .size(12.5)
                        .color(pal.dim),
                );
            });

        let rect = ui.available_rect_before_wrap();
        let card_w = (rect.width() - 48.0).min(500.0);
        let card_rect = Rect::from_center_size(rect.center(), Vec2::new(card_w, 10.0));
        let top = (rect.center().y - 180.0).max(rect.top() + 12.0);
        let card_rect = Rect::from_min_size(Pos2::new(card_rect.left(), top), Vec2::new(card_w, rect.bottom() - top));
        ui.scope_builder(egui::UiBuilder::new().max_rect(card_rect), |ui| {
            egui::Frame::new()
                .fill(pal.panel)
                .stroke(Stroke::new(1.0, pal.outline))
                .corner_radius(CornerRadius::same(18))
                .inner_margin(Margin::same(24))
                .shadow(egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(90) })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(92.0), Sense::hover());
                        if open {
                            ui.painter().circle_stroke(r.center(), 45.0, Stroke::new(3.0, pal.accent));
                        }
                        paint_avatar(ui.painter(), r.center(), &acc.name, acc.color, 82.0);
                        ui.add_space(8.0);
                        ui.label(RichText::new(format!("WhatsApp for {}", acc.name)).size(21.0).strong().color(pal.text));
                        ui.add_space(2.0);
                        let blurb = if open {
                            "Its chats are loaded in the main window. New messages show up there, in the tray and as notifications."
                        } else {
                            "Its chats open in the main window, next to your other accounts. Each account keeps its own login."
                        };
                        ui.label(RichText::new(blurb).size(14.0).color(pal.secondary));
                        ui.add_space(14.0);
                        if open {
                            ui.horizontal(|ui| {
                                ui.add_space((ui.available_width() - 300.0).max(0.0) / 2.0);
                                if pill_button(ui, pal, "  Show chats  ", true).clicked() {
                                    config::send_command(acc.id, "show");
                                }
                                if pill_button(ui, pal, "  Unload  ", false).clicked() {
                                    self.close_account(acc.id);
                                }
                            });
                        } else if pill_button(ui, pal, "   Show chats   ", true).clicked() {
                            self.open_account(acc.id);
                        }
                        ui.add_space(16.0);
                        let theme_name = match self.settings.theme {
                            ThemeChoice::Amoled => "AMOLED black",
                            ThemeChoice::Midnight => "Midnight",
                            ThemeChoice::Dark => "Dark",
                            ThemeChoice::Light => "Light",
                            ThemeChoice::Automatic => "Automatic",
                        };
                        let notif = acc.notifications && self.settings.notifications;
                        let facts = [
                            (if notif { Icon::Bell } else { Icon::BellOff }, if notif { "Notifications on".to_string() } else { "Notifications off".to_string() }),
                            (Icon::Palette, format!("{theme_name} theme{}", if self.settings.darken_whatsapp { " · WhatsApp darkened" } else { "" })),
                            (Icon::Download, format!("Downloads to {}", short_path(&self.settings.download_folder()))),
                        ];
                        for (ic, text) in facts {
                            egui::Frame::new()
                                .fill(pal.surface)
                                .corner_radius(CornerRadius::same(14))
                                .inner_margin(Margin::symmetric(12, 5))
                                .show(ui, |ui| {
                                    icons::label(ui, ic, text, 14.0, pal.secondary);
                                });
                            ui.add_space(2.0);
                        }
                    });
                });
        });
    }

    fn settings_page(&mut self, ui: &mut egui::Ui, pal: &Palette, page: Page) {
        let (_, _, title, _) = PAGES.iter().find(|(p, ..)| *p == page).copied().unwrap_or(PAGES[0]);
        egui::Panel::top("set_header")
            .exact_size(72.0)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(pal.panel).inner_margin(Margin::symmetric(20, 10)))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    if icon_button(ui, pal, Icon::Back, "Back (Esc)").clicked() {
                        self.view = View::Account;
                    }
                    ui.label(RichText::new(title).size(20.0).strong().color(pal.text));
                });
            });
        if self.needs_reopen {
            egui::Panel::bottom("reopen_bar")
                .exact_size(56.0)
                .show_separator_line(false)
                .frame(egui::Frame::new().fill(pal.surface).inner_margin(Margin::symmetric(20, 8)))
                .show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        icons::label(ui, Icon::Warning, "Open WhatsApp windows use the old settings until they reopen.", 15.0, pal.warning);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if pill_button(ui, pal, " Reopen now ", true).clicked() {
                                self.reopen_all();
                            }
                            if ui.button("Later").clicked() {
                                self.needs_reopen = false;
                            }
                        });
                    });
                });
        }
        egui::CentralPanel::no_frame()
            .frame(egui::Frame::new().fill(pal.window))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    let w = ui.available_width();
                    let content_w = (w - 40.0).min(720.0);
                    let side = ((w - content_w) / 2.0).clamp(16.0, 120.0);
                    egui::Frame::new()
                        .inner_margin(Margin { left: side as i8, right: side as i8, top: 16, bottom: 24 })
                        .show(ui, |ui| {
                            ui.set_max_width(content_w);
                            match page {
                                Page::Accounts => self.page_accounts(ui, pal),
                                Page::Appearance => self.page_appearance(ui, pal),
                                Page::Notifications => self.page_notifications(ui, pal),
                                Page::Network => self.page_network(ui, pal),
                                Page::Downloads => self.page_downloads(ui, pal),
                                Page::Permissions => self.page_permissions(ui, pal),
                                Page::Startup => self.page_startup(ui, pal),
                                Page::Performance => self.page_performance(ui, pal),
                                Page::Custom => self.page_custom(ui, pal),
                                Page::Shortcuts => self.page_shortcuts(ui, pal),
                                Page::About => self.page_about(ui, pal),
                            }
                        });
                });
            });
    }

    fn page_accounts(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        let n = self.settings.accounts.len();
        let sub = format!("{n} of {} accounts configured. Each account has its own login and settings.", config::MAX_ACCOUNTS);
        card(ui, pal, "Account list", &sub, |ui| {
            for (i, a) in self.settings.accounts.clone().into_iter().enumerate() {
                if i > 0 {
                    divider(ui, pal);
                }
                ui.horizontal(|ui| {
                    ui.set_min_height(54.0);
                    avatar(ui, &a.name, a.color, 38.0);
                    ui.vertical(|ui| {
                        ui.add_space(6.0);
                        ui.label(RichText::new(&a.name).color(pal.text).strong());
                        let state = if !a.enabled { "Turned off" } else if self.is_open(a.id) { "Open" } else { "Closed" };
                        ui.label(RichText::new(format!("{state} · Ctrl+{}", i + 1)).size(12.5).color(pal.dim));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if n > 1 && ui.button(RichText::new("Remove").color(pal.danger)).clicked() {
                            self.confirm_remove = Some(a.id);
                        }
                        if ui.button("Edit").clicked() {
                            self.edit_account_dialog(a.id);
                        }
                        if i + 1 < n && ui.button("Down").on_hover_text("Move down").clicked() {
                            self.settings.accounts.swap(i, i + 1);
                        }
                        if i > 0 && ui.button("Up").on_hover_text("Move up").clicked() {
                            self.settings.accounts.swap(i, i - 1);
                        }
                    });
                });
            }
            ui.add_space(6.0);
            if n < config::MAX_ACCOUNTS {
                if pill_button(ui, pal, "  + Add account  ", true).clicked() {
                    self.new_account_dialog();
                }
            } else {
                ui.label(RichText::new(format!("Account limit of {} reached.", config::MAX_ACCOUNTS)).color(pal.warning));
            }
        });
    }

    fn page_appearance(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        let s = &mut self.settings;
        card(ui, pal, "Theme", "Midnight is the darkest. Automatic follows your system.", |ui| {
            row(ui, pal, "Theme", "", |ui| {
                segmented(ui, pal, &mut s.theme, &[
                    (ThemeChoice::Automatic, "Automatic"),
                    (ThemeChoice::Light, "Light"),
                    (ThemeChoice::Dark, "Dark"),
                    (ThemeChoice::Midnight, "Midnight"),
                    (ThemeChoice::Amoled, "AMOLED"),
                ]);
            });
            divider(ui, pal);
            row(ui, pal, "Accent colour", "Buttons, badges and highlights.", |ui| {
                for (i, (name, c, _)) in ACCENTS.iter().enumerate().rev() {
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
                    ui.painter().circle_filled(r.center(), 11.0, *c);
                    if s.accent == i {
                        ui.painter().circle_stroke(r.center(), 13.5, Stroke::new(2.0, pal.text));
                    }
                    if resp.on_hover_text(*name).clicked() {
                        s.accent = i;
                    }
                }
            });
            divider(ui, pal);
            switch_row(ui, pal, "Darken WhatsApp Web", "Recolour WhatsApp itself to match this theme.", &mut s.darken_whatsapp);
        });
        card(ui, pal, "Interface", "Show or hide parts of the window.", |ui| {
            switch_row(ui, pal, "Account bar", "The narrow bar of account pictures on the left.", &mut s.account_sidebar);
            divider(ui, pal);
            row(ui, pal, "Interface scale", "For high-resolution screens or easier reading.", |ui| {
                if ui.button("Reset").clicked() {
                    s.scale = 1.0;
                }
                ui.add(
                    egui::Slider::new(&mut s.scale, 0.8..=1.6)
                        .step_by(0.05)
                        .custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
                );
            });
        });
        card(ui, pal, "Tray", "The icon next to your clock.", |ui| {
            switch_row(ui, pal, "Tray icon", "Keep running in the tray and open accounts from its menu.", &mut s.tray_icon);
            divider(ui, pal);
            switch_row(ui, pal, "Unread badge", "Put a dot on the tray icon when there are unread chats.", &mut s.tray_unread_badge);
        });
    }

    fn page_notifications(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        let s = &mut self.settings;
        card(ui, pal, "Notifications", "Choose which information may appear in notifications.", |ui| {
            switch_row(ui, pal, "Desktop notifications", "Show new messages as desktop notifications.", &mut s.notifications);
            divider(ui, pal);
            ui.add_enabled_ui(s.notifications, |ui| {
                switch_row(ui, pal, "Contact photo", "Show the sender's photo when available.", &mut s.notify_photo);
                divider(ui, pal);
                switch_row(ui, pal, "Contact name", "Show the sender or group name.", &mut s.notify_name);
                divider(ui, pal);
                switch_row(ui, pal, "Message preview", "Show the content of the received message.", &mut s.notify_preview);
                divider(ui, pal);
                switch_row(ui, pal, "Notification sound", "Let the desktop play its alert sound.", &mut s.notify_sound);
            });
        });
        card(ui, pal, "Privacy presets", "Quickly choose which notification details are visible.", |ui| {
            ui.horizontal_wrapped(|ui| {
                if pill_button(ui, pal, " Show everything ", false).clicked() {
                    s.notify_photo = true;
                    s.notify_name = true;
                    s.notify_preview = true;
                }
                if pill_button(ui, pal, " Hide content ", false).clicked() {
                    s.notify_photo = true;
                    s.notify_name = true;
                    s.notify_preview = false;
                }
                if pill_button(ui, pal, " Maximum privacy ", false).clicked() {
                    s.notify_photo = false;
                    s.notify_name = false;
                    s.notify_preview = false;
                }
            });
        });
        card(ui, pal, "Per account", "Turn notifications off for a single account.", |ui| {
            for (i, a) in s.accounts.iter_mut().enumerate() {
                if i > 0 {
                    divider(ui, pal);
                }
                let name = a.name.clone();
                switch_row(ui, pal, &name, "", &mut a.notifications);
            }
        });
        card(ui, pal, "App messages", "Occasional messages from this app itself.", |ui| {
            switch_row(ui, pal, "Support reminders", "A rare reminder about supporting open-source apps.", &mut s.support_reminders);
        });
    }

    fn page_network(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        let s = &mut self.settings;
        card(ui, pal, "Proxy", "Route WhatsApp's traffic through a proxy.", |ui| {
            switch_row(ui, pal, "Use proxy", "Applies to WhatsApp windows opened afterwards.", &mut s.proxy_enabled);
            divider(ui, pal);
            ui.add_enabled_ui(s.proxy_enabled, |ui| {
                row(ui, pal, "Type", "Select the proxy mode.", |ui| {
                    egui::ComboBox::from_id_salt("ptype").selected_text(s.proxy_type.clone()).width(120.0).show_ui(ui, |ui| {
                        for t in ["HTTP", "SOCKS5"] {
                            ui.selectable_value(&mut s.proxy_type, t.to_string(), t);
                        }
                    });
                });
                divider(ui, pal);
                row(ui, pal, "Server", "Proxy host name or IP address.", |ui| {
                    text_field(ui, pal, &mut s.proxy_host, "proxy.example.com", 220.0, false);
                });
                divider(ui, pal);
                row(ui, pal, "Port", "Proxy port.", |ui| {
                    text_field(ui, pal, &mut s.proxy_port, "8080", 90.0, false);
                });
                divider(ui, pal);
                row(ui, pal, "User", "Optional proxy user.", |ui| {
                    text_field(ui, pal, &mut s.proxy_user, "", 180.0, false);
                });
                divider(ui, pal);
                row(ui, pal, "Password", "Optional proxy password.", |ui| {
                    text_field(ui, pal, &mut s.proxy_password, "", 180.0, true);
                });
            });
        });
        card(ui, pal, "Privacy", "Reduce the exposure of network information.", |ui| {
            switch_row(
                ui,
                pal,
                "WebRTC protection",
                "Send calls through relays so your address isn't shared. Calls may get worse.",
                &mut s.webrtc_protection,
            );
        });
    }

    fn page_downloads(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        let dicts = self.dictionaries.clone();
        let s = &mut self.settings;
        card(ui, pal, "Language", "Choose the interface language.", |ui| {
            row(ui, pal, "Interface language", "Only English is available in this version.", |ui| {
                egui::ComboBox::from_id_salt("lang").selected_text(s.language.clone()).width(140.0).show_ui(ui, |ui| {
                    for l in ["System", "English"] {
                        ui.selectable_value(&mut s.language, l.to_string(), l);
                    }
                });
            });
        });
        card(ui, pal, "Downloads", "Choose where downloaded files are saved.", |ui| {
            row(ui, pal, "Download behaviour", "Choose what happens when a download starts.", |ui| {
                segmented(ui, pal, &mut s.download_behavior, &[
                    (DownloadBehavior::Ask, "Let WhatsApp decide"),
                    (DownloadBehavior::SaveToFolder, "Save to folder"),
                ]);
            });
            divider(ui, pal);
            let shown = s.download_folder().display().to_string();
            row(ui, pal, "Download folder", &shown, |ui| {
                if ui.button("Restore").clicked() {
                    s.download_dir.clear();
                }
                if ui.button("Open").clicked() {
                    config::open_external(&shown);
                }
            });
            let w = ui.available_width();
            text_field(ui, pal, &mut s.download_dir, "Type a folder, or leave empty for your Downloads folder", w, false);
            ui.add_space(4.0);
            divider(ui, pal);
            switch_row(ui, pal, "Automatically open PDFs", "Open PDF files once they're downloaded.", &mut s.open_pdfs);
            divider(ui, pal);
            switch_row(ui, pal, "Automatically open images", "Open pictures once they're downloaded.", &mut s.open_images);
        });
        card(ui, pal, "Spell checker", "Underline misspelled words while you type.", |ui| {
            switch_row(ui, pal, "Enable spell checker", "Uses the dictionaries installed on this computer.", &mut s.spellcheck);
            divider(ui, pal);
            ui.add_enabled_ui(s.spellcheck, |ui| {
                ui.label(RichText::new("Spell checker languages").color(pal.text));
                if dicts.is_empty() {
                    ui.label(
                        RichText::new("No dictionary found on this computer. Install hunspell dictionaries, or type language codes:")
                            .size(12.5)
                            .color(pal.dim),
                    );
                    let mut l = s.spell_languages.join(", ");
                    if text_field(ui, pal, &mut l, "en_US, de_DE", 240.0, false).changed() {
                        s.spell_languages = l.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
                    }
                } else {
                    ui.horizontal_wrapped(|ui| {
                        for d in &dicts {
                            let mut on = s.spell_languages.contains(d);
                            if ui.checkbox(&mut on, d.as_str()).changed() {
                                if on {
                                    s.spell_languages.push(d.clone());
                                } else {
                                    s.spell_languages.retain(|x| x != d);
                                }
                            }
                        }
                    });
                }
            });
        });
    }

    fn page_permissions(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        let s = &mut self.settings;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Which permissions WhatsApp Web gets automatically.").color(pal.secondary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Remove all").clicked() {
                    s.allow_microphone = false;
                    s.allow_camera = false;
                    s.allow_location = false;
                    s.allow_screen = false;
                    s.allow_clipboard = false;
                }
                if ui.button("Allow all").clicked() {
                    s.allow_microphone = true;
                    s.allow_camera = true;
                    s.allow_location = true;
                    s.allow_screen = true;
                    s.allow_clipboard = true;
                }
            });
        });
        ui.add_space(6.0);
        card(ui, pal, "Device access", "", |ui| {
            switch_row(ui, pal, "Microphone", "For voice messages and calls.", &mut s.allow_microphone);
            divider(ui, pal);
            switch_row(ui, pal, "Camera", "For video calls and photos.", &mut s.allow_camera);
            divider(ui, pal);
            switch_row(ui, pal, "Location", "For sharing where you are.", &mut s.allow_location);
        });
        card(ui, pal, "Sharing", "", |ui| {
            switch_row(ui, pal, "Screen sharing", "Share your screen in calls.", &mut s.allow_screen);
            divider(ui, pal);
            switch_row(ui, pal, "Clipboard", "Copy and paste pictures and text.", &mut s.allow_clipboard);
        });
    }

    fn page_startup(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        let s = &mut self.settings;
        card(ui, pal, "Startup", "How the app behaves when your session starts.", |ui| {
            switch_row(ui, pal, "Start with the system", "Open automatically when you log in.", &mut s.autostart);
            divider(ui, pal);
            switch_row(ui, pal, "Start in the background", "Start in the tray without showing this window.", &mut s.start_hidden);
            divider(ui, pal);
            switch_row(ui, pal, "Open WhatsApp on start", "Load every account's chats as soon as the app starts.", &mut s.open_on_start);
        });
        card(ui, pal, "Window", "What happens when this window is closed.", |ui| {
            row(ui, pal, "Close behaviour", "", |ui| {
                segmented(ui, pal, &mut s.close_behavior, &[(CloseBehavior::Quit, "Quit"), (CloseBehavior::Background, "Keep running")]);
            });
            divider(ui, pal);
            ui.add_enabled_ui(s.close_behavior == CloseBehavior::Quit, |ui| {
                switch_row(ui, pal, "Confirm before quitting", "Ask before closing everything.", &mut s.confirm_quit);
            });
        });
        card(ui, pal, "Linux integration", "Settings related to your desktop.", |ui| {
            switch_row(ui, pal, "System file dialogs", "Use your desktop's own file picker.", &mut s.system_dialogs);
        });
    }

    fn page_performance(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        let s = &mut self.settings;
        egui::Frame::new()
            .fill(pal.warning.gamma_multiply(0.12))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                icons::label(ui, Icon::Warning, "These options apply when a WhatsApp window reopens and can affect stability.", 15.0, pal.warning);
            });
        ui.add_space(8.0);
        card(ui, pal, "Rendering", "Options for problematic graphics drivers.", |ui| {
            switch_row(ui, pal, "Hardware acceleration", "Turn off if WhatsApp shows a blank or flickering window.", &mut s.hardware_acceleration);
        });
        card(ui, pal, "Cache", "Control the web cache and cookies.", |ui| {
            switch_row(ui, pal, "Persistent cookies", "Stay logged in between restarts.", &mut s.persistent_cookies);
            divider(ui, pal);
            row(ui, pal, "Maximum cache size", "0 lets the browser engine decide.", |ui| {
                ui.add(egui::Slider::new(&mut s.cache_mib, 0..=2048).suffix(" MiB"));
            });
            divider(ui, pal);
            row(ui, pal, "Clear cache", "Removes cached files of every account (you stay logged in).", |ui| {
                if ui.button("Clear").clicked() {
                    for a in &s.accounts {
                        let base = config::account_dir(a.id).join("profile");
                        let _ = std::fs::remove_dir_all(base.join("WebKitCache"));
                        let _ = std::fs::remove_dir_all(base.join("CacheStorage"));
                    }
                }
            });
        });
    }

    fn page_custom(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        let accounts = self.settings.accounts.clone();
        card(ui, pal, "Scope", "Apply to every account, or add extra files for one account.", |ui| {
            row(ui, pal, "Apply to", "", |ui| {
                let label = match self.custom_scope {
                    None => "All accounts".to_string(),
                    Some(id) => accounts.iter().find(|a| a.id == id).map(|a| a.name.clone()).unwrap_or_default(),
                };
                egui::ComboBox::from_id_salt("scope").selected_text(label).width(180.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.custom_scope, None, "All accounts");
                    for a in &accounts {
                        ui.selectable_value(&mut self.custom_scope, Some(a.id), a.name.clone());
                    }
                });
            });
            if let Some(id) = self.custom_scope {
                divider(ui, pal);
                if let Some(a) = self.settings.accounts.iter_mut().find(|a| a.id == id) {
                    let mut extend = a.custom_mode == "extend";
                    switch_row(ui, pal, "Add this account's own files", "Off: this account only uses the files for all accounts.", &mut extend);
                    a.custom_mode = if extend { "extend".into() } else { "inherit".into() };
                }
            }
        });
        let mut open_editor: Option<PathBuf> = None;
        let mut delete: Option<PathBuf> = None;
        {
            let s = &mut self.settings;
            let kind = &mut self.custom_kind;
            let scope = self.custom_scope;
            let new_name = &mut self.new_file_name;
            card(ui, pal, "Customizations", "Your own styles and scripts for WhatsApp Web.", |ui| {
                row(ui, pal, "Kind", "", |ui| {
                    segmented(ui, pal, kind, &[("js", "JavaScript"), ("css", "CSS")]);
                });
                divider(ui, pal);
                if *kind == "css" {
                    switch_row(ui, pal, "Custom CSS", "Turns all CSS files on or off.", &mut s.custom_css);
                } else {
                    switch_row(ui, pal, "Custom JavaScript", "Turns all JavaScript files on or off.", &mut s.custom_js);
                    icons::label(ui, Icon::Warning, "Custom scripts have full access to page content. Use code only from trusted sources.", 13.5, pal.warning);
                }
                divider(ui, pal);
                let files = config::list_custom(kind, scope);
                if files.is_empty() {
                    let empty = if *kind == "css" { "No CSS files. Create one to get started." } else { "No JavaScript files. Create one to get started." };
                    ui.label(RichText::new(empty).color(pal.dim));
                }
                for f in files {
                    let name = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    ui.horizontal(|ui| {
                        icons::label(ui, Icon::File, name.clone(), 15.0, pal.text);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button(RichText::new("Delete").color(pal.danger)).clicked() {
                                delete = Some(f.clone());
                            }
                            if ui.button("Open location").clicked() {
                                if let Some(p) = f.parent() {
                                    config::open_external(&p.display().to_string());
                                }
                            }
                            if ui.button("Edit").clicked() {
                                open_editor = Some(f.clone());
                            }
                        });
                    });
                }
                divider(ui, pal);
                ui.horizontal(|ui| {
                    text_field(ui, pal, new_name, "new-file-name", 220.0, false);
                    if ui.button("+ Create").clicked() {
                        let mut stem: String = new_name
                            .trim()
                            .chars()
                            .filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_')
                            .collect();
                        if stem.is_empty() {
                            stem = "custom".into();
                        }
                        let dir = config::custom_dir(kind, scope);
                        let _ = std::fs::create_dir_all(&dir);
                        let path = dir.join(format!("{stem}.{}", kind));
                        let starter = if *kind == "css" { "/* Your styles for WhatsApp Web */\n" } else { "// Your script for WhatsApp Web\n" };
                        if !path.exists() {
                            let _ = std::fs::write(&path, starter);
                        }
                        open_editor = Some(path);
                        new_name.clear();
                    }
                    if ui.button("Open folder").clicked() {
                        let dir = config::custom_dir(kind, scope);
                        let _ = std::fs::create_dir_all(&dir);
                        config::open_external(&dir.display().to_string());
                    }
                });
            });
        }
        if let Some(f) = delete {
            let _ = std::fs::remove_file(&f);
            if self.editor.as_ref().map(|e| e.path == f).unwrap_or(false) {
                self.editor = None;
            }
        }
        if let Some(path) = open_editor {
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            self.editor = Some(FileEditor { path, original: text.clone(), text });
        }
        let mut close_editor = false;
        let mut saved = false;
        if let Some(ed) = &mut self.editor {
            let name = ed.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            card(ui, pal, &format!("Editing {name}"), "", |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut ed.text)
                        .code_editor()
                        .desired_rows(12)
                        .desired_width(f32::INFINITY)
                        .background_color(pal.window),
                );
                ui.horizontal(|ui| {
                    if ed.text != ed.original {
                        ui.label(RichText::new("There are unsaved changes.").color(pal.warning));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if pill_button(ui, pal, " Save and reload ", true).clicked() {
                            let _ = std::fs::write(&ed.path, &ed.text);
                            ed.original = ed.text.clone();
                            saved = true;
                        }
                        if ui.button("Save").clicked() {
                            let _ = std::fs::write(&ed.path, &ed.text);
                            ed.original = ed.text.clone();
                        }
                        if ui.button("Close").clicked() {
                            close_editor = true;
                        }
                    });
                });
            });
        }
        if close_editor {
            self.editor = None;
        }
        if saved {
            self.reopen_all();
        }
    }

    fn page_shortcuts(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        let list = [
            ("Ctrl+1 … Ctrl+9", "Switch to account 1 … 9"),
            ("Ctrl+O", "Open the selected account's WhatsApp"),
            ("Ctrl+R", "Reload WhatsApp"),
            ("Ctrl+N", "Add an account"),
            ("Ctrl+,", "Open settings"),
            ("Esc", "Leave settings"),
            ("Ctrl+Q", "Quit everything"),
            ("Enter", "In the phone box: open a chat with that number"),
        ];
        card(ui, pal, "This window", "", |ui| {
            for (i, (k, d)) in list.iter().enumerate() {
                if i > 0 {
                    divider(ui, pal);
                }
                row(ui, pal, d, "", |ui| {
                    egui::Frame::new()
                        .fill(pal.surface)
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.label(RichText::new(*k).monospace().color(pal.secondary));
                        });
                });
            }
        });
        card(ui, pal, "Inside WhatsApp", "WhatsApp Web's own shortcuts keep working in its windows.", |ui| {
            ui.label(RichText::new("For example Ctrl+Alt+N starts a new chat and Ctrl+Alt+Shift+U marks a chat unread.").color(pal.dim));
        });
    }

    fn page_about(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        card(ui, pal, config::APP_NAME, "", |ui| {
            ui.label(RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION"))).color(pal.text));
            ui.label(
                RichText::new("An unofficial desktop app for WhatsApp Web with a darker look. Not affiliated with WhatsApp or Meta.")
                    .color(pal.secondary),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new("Features follow ZapZap (GPL-3.0) and the look follows ZapFast (MIT); this is an independent rebuild.")
                    .size(12.5)
                    .color(pal.dim),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("Open settings folder").clicked() {
                    let d = config::config_dir();
                    let _ = std::fs::create_dir_all(&d);
                    config::open_external(&d.display().to_string());
                }
                if ui.button("Open data folder").clicked() {
                    let d = config::data_dir();
                    let _ = std::fs::create_dir_all(&d);
                    config::open_external(&d.display().to_string());
                }
            });
        });
    }

    fn dialogs(&mut self, ctx: &egui::Context, pal: &Palette) {
        let mut close = false;
        let mut commit = false;
        if let Some(ed) = &mut self.edit {
            egui::Modal::new(Id::new("edit_account")).show(ctx, |ui| {
                ui.set_width(400.0);
                ui.label(RichText::new(if ed.id.is_some() { "Edit account" } else { "Add account" }).size(19.0).strong());
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    avatar(ui, &ed.name, ed.color, 56.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Name").color(pal.secondary));
                        text_field(ui, pal, &mut ed.name, "Account name", 280.0, false);
                    });
                });
                ui.add_space(6.0);
                ui.label(RichText::new("Colour").color(pal.secondary));
                ui.horizontal(|ui| {
                    for (i, (bg, _)) in AVATARS.iter().enumerate() {
                        let (r, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
                        ui.painter().circle_filled(r.center(), 12.0, *bg);
                        if ed.color == i {
                            ui.painter().circle_stroke(r.center(), 14.0, Stroke::new(2.0, pal.text));
                        }
                        if resp.clicked() {
                            ed.color = i;
                        }
                    }
                });
                ui.add_space(4.0);
                switch_row(ui, pal, "Turned on", "Off keeps the account but won't open it.", &mut ed.enabled);
                switch_row(ui, pal, "Notifications", "Desktop notifications for this account.", &mut ed.notifications);
                row(ui, pal, "Browser identity", "Change only if WhatsApp refuses to load.", |ui| {
                    egui::ComboBox::from_id_salt("ua").selected_text(ed.user_agent.clone()).width(150.0).show_ui(ui, |ui| {
                        for (n, _) in config::USER_AGENTS {
                            ui.selectable_value(&mut ed.user_agent, n.to_string(), *n);
                        }
                    });
                });
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let ok = !ed.name.trim().is_empty();
                    let label = if ed.id.is_some() { "  Save  " } else { "  Add  " };
                    let b = egui::Button::new(RichText::new(label).color(pal.on_accent).strong())
                        .fill(pal.accent)
                        .corner_radius(CornerRadius::same(16));
                    if ui.add_enabled(ok, b).clicked() {
                        commit = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
        }
        if commit {
            if let Some(ed) = self.edit.take() {
                match ed.id {
                    Some(id) => {
                        if let Some(a) = self.settings.accounts.iter_mut().find(|a| a.id == id) {
                            a.name = ed.name.trim().to_string();
                            a.color = ed.color;
                            a.notifications = ed.notifications;
                            a.enabled = ed.enabled;
                            a.user_agent = ed.user_agent;
                        }
                    }
                    None => {
                        let id = self.settings.next_account_id();
                        self.settings.accounts.push(Account {
                            id,
                            name: ed.name.trim().to_string(),
                            color: ed.color,
                            enabled: ed.enabled,
                            notifications: ed.notifications,
                            user_agent: ed.user_agent,
                            custom_mode: ed.custom_mode,
                            service: "whatsapp".into(),
                        });
                        self.settings.selected = id;
                        self.view = View::Account;
                    }
                }
            }
        }
        if close {
            self.edit = None;
        }

        if let Some(id) = self.confirm_remove {
            let name = self.settings.account(id).map(|a| a.name.clone()).unwrap_or_default();
            let mut done = false;
            let mut remove = false;
            egui::Modal::new(Id::new("remove_account")).show(ctx, |ui| {
                ui.set_width(360.0);
                ui.label(RichText::new(format!("Remove {name}?")).size(18.0).strong());
                ui.label(
                    RichText::new("Its login and stored WhatsApp data on this computer are deleted. Your chats stay on your phone.")
                        .color(pal.secondary),
                );
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let b = egui::Button::new(RichText::new("  Remove  ").color(Color32::WHITE).strong())
                        .fill(pal.danger)
                        .corner_radius(CornerRadius::same(16));
                    if ui.add(b).clicked() {
                        remove = true;
                    }
                    if ui.button("Cancel").clicked() {
                        done = true;
                    }
                });
            });
            if remove {
                if !self.demo {
                    config::send_command(id, "quit");
                    let dir = config::account_dir(id);
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_secs(2));
                        let _ = std::fs::remove_dir_all(dir);
                    });
                }
                self.settings.accounts.retain(|a| a.id != id);
                if self.settings.selected == id {
                    self.settings.selected = self.settings.accounts.first().map(|a| a.id).unwrap_or(1);
                }
                done = true;
            }
            if done {
                self.confirm_remove = None;
            }
        }

        if self.confirm_quit {
            let mut cancel = false;
            let mut quit = false;
            egui::Modal::new(Id::new("confirm_quit")).show(ctx, |ui| {
                ui.set_width(340.0);
                ui.label(RichText::new("Quit everything?").size(18.0).strong());
                ui.label(RichText::new("All WhatsApp windows close and you won't get notifications.").color(pal.secondary));
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let b = egui::Button::new(RichText::new("  Quit  ").color(pal.on_accent).strong())
                        .fill(pal.accent)
                        .corner_radius(CornerRadius::same(16));
                    if ui.add(b).clicked() {
                        quit = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
            if quit {
                self.confirm_quit = false;
                self.quit_all(ctx);
            } else if cancel {
                self.confirm_quit = false;
            }
        }
    }

    fn toast_overlay(&mut self, ctx: &egui::Context, pal: &Palette) {
        let now = ctx.input(|i| i.time);
        let Some((text, at)) = self.toast.clone() else { return };
        let at = if at < 0.0 {
            self.toast = Some((text.clone(), now));
            now
        } else {
            at
        };
        if now - at > 4.0 {
            self.toast = None;
            return;
        }
        egui::Area::new(Id::new("toast"))
            .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -110.0))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(pal.surface_active)
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(16, 10))
                    .show(ui, |ui| {
                        ui.label(RichText::new(text).color(pal.text));
                    });
            });
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
    }
}

fn page_from_name(n: &str) -> Option<Page> {
    Some(match n {
        "accounts" => Page::Accounts,
        "appearance" => Page::Appearance,
        "notifications" => Page::Notifications,
        "network" | "privacy" => Page::Network,
        "downloads" | "language" => Page::Downloads,
        "permissions" => Page::Permissions,
        "startup" | "system" => Page::Startup,
        "performance" => Page::Performance,
        "custom" | "customizations" => Page::Custom,
        "shortcuts" => Page::Shortcuts,
        "about" => Page::About,
        _ => return None,
    })
}
