// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 DarkHub contributors
//! Windows and macOS: the inbox. Every native WhatsApp account's chats in one list (favourites on
//! top, like Beeper) beside the open chat: the same pages as the Linux window and the phone.
//! Runs as its own process (`darkhub --inbox`), started from the main window.

use crate::config::{self, AccountStatus, Settings};
use crate::pages::{account_favorites, hex, hub_page, merge_favorites, native_html};
use crate::theme::AVATARS;
use crate::{native, web};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::{Window, WindowBuilder};
use wry::{Rect, WebContext, WebView, WebViewBuilder};

/// Width of the chat list beside the chat.
const LIST_W: f64 = 380.0;

enum Ev {
    /// A message from the inbox list.
    Hub(String),
    /// A message from an account's chat page.
    Page(u32, String),
    /// From an account's WhatsApp connection.
    Js(u32, String),
    Chats(u32, serde_json::Value),
    Unread(u32, u32),
    Login(u32, bool),
    Notify { id: u32, title: String, body: String },
}

type Response = wry::http::Response<Cow<'static, [u8]>>;

/// Where a page's private address starts: `http://<scheme>.localhost/` on Windows (WebView2 serves
/// its own schemes that way), `<scheme>://localhost/` elsewhere.
fn base(scheme: &str) -> String {
    if cfg!(windows) { format!("http://{scheme}.localhost/") } else { format!("{scheme}://localhost/") }
}

fn respond(status: u16, headers: Vec<(&'static str, String)>, body: Vec<u8>) -> Response {
    let mut res = wry::http::Response::builder().status(status).header("Access-Control-Allow-Origin", "*");
    for (k, v) in headers {
        res = res.header(k, v);
    }
    res.body(Cow::Owned(body)).unwrap_or_else(|_| wry::http::Response::new(Cow::Borrowed(&[][..])))
}

fn page(html: &str) -> Response {
    respond(200, vec![("Content-Type", "text/html; charset=utf-8".into()), ("Cache-Control", "no-store".into())], html.as_bytes().to_vec())
}

/// The account a profile picture of the list belongs to: `/a<account>/<file>`.
fn avatar_account(path: &str) -> Option<u32> {
    path.trim_start_matches('/').strip_prefix('a')?.split('/').next()?.parse().ok()
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect { position: LogicalPosition::new(x, y).into(), size: LogicalSize::new(w.max(1.0), h.max(1.0)).into() }
}

/// Links in chats open in the person's browser; nothing opens inside the inbox.
fn external(url: &str) {
    if ["http://", "https://", "mailto:", "tel:"].iter().any(|p| url.starts_with(p)) && !url.contains(".localhost/") {
        config::open_external(url);
    }
}

struct Account {
    name: String,
    view: WebView,
    session: Option<native::Session>,
    unread: u32,
    needs_login: bool,
    chats: Option<serde_json::Value>,
}

struct Inbox {
    settings: Settings,
    window: Window,
    hub: WebView,
    accounts: HashMap<u32, Account>,
    selected: Option<u32>,
}

pub fn run(select: Option<u32>) -> Result<(), Box<dyn std::error::Error>> {
    config::claim_instance("inbox");
    config::heartbeat("inbox");
    let settings = Settings::load();
    let pal = match settings.theme {
        config::ThemeChoice::Dark => web::theme_palette_static(config::ThemeChoice::Dark, settings.accent),
        config::ThemeChoice::Amoled => web::theme_palette_static(config::ThemeChoice::Amoled, settings.accent),
        config::ThemeChoice::AmoledGlass => web::theme_palette_static(config::ThemeChoice::AmoledGlass, settings.accent),
        config::ThemeChoice::LiquidGlass => web::theme_palette_static(config::ThemeChoice::LiquidGlass, settings.accent),
        config::ThemeChoice::Light => web::theme_palette_static(config::ThemeChoice::Light, settings.accent),
        _ => web::theme_palette_static(config::ThemeChoice::Midnight, settings.accent),
    };
    let event_loop = EventLoopBuilder::<Ev>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let window = WindowBuilder::new()
        .with_window_icon(crate::appicon::window_icon())
        .with_title(format!("Inbox — {}", config::APP_NAME))
        .with_inner_size(LogicalSize::new(1280.0, 820.0))
        .with_min_inner_size(LogicalSize::new(760.0, 520.0))
        .build(&event_loop)?;
    let size = window.inner_size().to_logical::<f64>(window.scale_factor());
    let bg = pal.window;
    // The pages keep nothing of their own; the browser engine still needs a folder it may write to.
    let web_dir = config::data_dir().join("inbox-web");
    let _ = std::fs::create_dir_all(&web_dir);
    let mut context = WebContext::new(Some(web_dir));

    // The list: every account's chats, favourites on top.
    let hub_html = hub_page(&pal, true);
    let p = proxy.clone();
    let own = base("zdi");
    let hub = WebViewBuilder::new_with_web_context(&mut context)
        .with_bounds(rect(0.0, 0.0, LIST_W, size.height))
        .with_background_color((bg.r(), bg.g(), bg.b(), 255))
        .with_custom_protocol("zdi".into(), move |_, req| {
            let path = req.uri().path().to_string();
            if path == "/" || path == "/index.html" {
                return page(&hub_html);
            }
            let Some(id) = avatar_account(&path) else { return respond(404, vec![], vec![]) };
            let (status, headers, body) = native::serve_media(&config::account_dir(id).join("native").join("media"), &path, None);
            respond(status, headers, body)
        })
        .with_url(format!("{own}index.html"))
        .with_ipc_handler(move |req| {
            if let Some(m) = req.body().strip_prefix("hub:") {
                let _ = p.send_event(Ev::Hub(m.to_string()));
            }
        })
        .with_navigation_handler(move |url| url.starts_with(&own) || url.starts_with("about:"))
        .with_new_window_req_handler(|url, _| {
            external(&url);
            wry::NewWindowResponse::Deny
        })
        .with_devtools(cfg!(debug_assertions))
        .build_as_child(&window)?;

    // Each native WhatsApp account: its own connection and chat page, shown one at a time.
    let device = Some(settings.device_name.trim()).filter(|n| !n.is_empty()).unwrap_or(config::APP_NAME).to_string();
    let mut accounts = HashMap::new();
    for acc in settings.accounts.iter().filter(|a| a.enabled && a.is_native()) {
        let id = acc.id;
        let html = native_html(&pal, acc);
        let media = config::account_dir(id).join("native").join("media");
        let p = proxy.clone();
        let own = base("zdm");
        let view = WebViewBuilder::new_with_web_context(&mut context)
            .with_bounds(rect(LIST_W, 0.0, size.width - LIST_W, size.height))
            .with_visible(false)
            .with_background_color((bg.r(), bg.g(), bg.b(), 255))
            // Pictures, videos and voice messages play from the account's own media folder.
            .with_custom_protocol("zdm".into(), move |_, req| {
                let path = req.uri().path().to_string();
                if path == "/" || path == "/index.html" {
                    return page(&html);
                }
                let range = req.headers().get("range").and_then(|v| v.to_str().ok());
                let (status, headers, body) = native::serve_media(&media, &path, range);
                respond(status, headers, body)
            })
            .with_url(format!("{own}index.html"))
            .with_ipc_handler(move |req| {
                let _ = p.send_event(Ev::Page(id, req.body().to_string()));
            })
            .with_navigation_handler(move |url| url.starts_with(&own) || url.starts_with("about:"))
            .with_new_window_req_handler(|url, _| {
                external(&url);
                wry::NewWindowResponse::Deny
            })
            .with_clipboard(true)
            .with_devtools(cfg!(debug_assertions))
            .build_as_child(&window)?;
        let p = proxy.clone();
        let sink: native::Sink = Arc::new(move |u| {
            let ev = match u {
                native::Update::Js(js) => Ev::Js(id, js),
                native::Update::Unread(count) => Ev::Unread(id, count),
                // The inbox uses the whole list (unread ones included).
                native::Update::UnreadChats(_) => return,
                native::Update::Chats(list) => Ev::Chats(id, list),
                native::Update::NeedsLogin(needed) => Ev::Login(id, needed),
                native::Update::Notify { title, body, .. } => Ev::Notify { id, title, body },
            };
            let _ = p.send_event(ev);
        });
        let session = native::Session::start(config::account_dir(id).join("native"), device.clone(), sink);
        accounts.insert(id, Account { name: acc.name.clone(), view, session: Some(session), unread: 0, needs_login: true, chats: None });
    }

    let mut inbox = Inbox { settings, window, hub, accounts, selected: None };
    let first = select.filter(|id| inbox.accounts.contains_key(id)).or_else(|| inbox.native_ids().first().copied());
    if let Some(id) = first {
        inbox.select(id);
    }
    inbox.save_status();
    let _ = config::take_instance_command("inbox");
    let mut last_check = Instant::now();

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(700));
        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                inbox.quit();
                *control_flow = ControlFlow::Exit;
            }
            Event::WindowEvent { event: WindowEvent::Resized(_), .. } | Event::WindowEvent { event: WindowEvent::ScaleFactorChanged { .. }, .. } => {
                inbox.layout();
            }
            Event::UserEvent(ev) => inbox.handle(ev),
            Event::NewEvents(_) if last_check.elapsed() > Duration::from_millis(600) => {
                last_check = Instant::now();
                inbox.commands();
            }
            _ => {}
        }
    });
}

impl Inbox {
    fn native_ids(&self) -> Vec<u32> {
        self.settings.accounts.iter().filter(|a| self.accounts.contains_key(&a.id)).map(|a| a.id).collect()
    }

    fn layout(&self) {
        let size = self.window.inner_size().to_logical::<f64>(self.window.scale_factor());
        let _ = self.hub.set_bounds(rect(0.0, 0.0, LIST_W, size.height));
        for a in self.accounts.values() {
            let _ = a.view.set_bounds(rect(LIST_W, 0.0, size.width - LIST_W, size.height));
        }
    }

    fn select(&mut self, id: u32) {
        if !self.accounts.contains_key(&id) {
            return;
        }
        self.selected = Some(id);
        for (aid, a) in &self.accounts {
            let _ = a.view.set_visible(*aid == id);
        }
        if let Some(a) = self.accounts.get(&id) {
            let _ = a.view.focus();
        }
    }

    fn hub_eval(&self, js: &str) {
        let _ = self.hub.evaluate_script(js);
    }

    /// The accounts, with their unread counts, for the list.
    fn hub_accounts(&self) {
        let list: Vec<serde_json::Value> = self
            .settings
            .accounts
            .iter()
            .filter(|a| a.enabled)
            .map(|a| {
                let (bg, _) = AVATARS[a.color % AVATARS.len()];
                let label = a.service_label();
                let mark: String = label.split_whitespace().filter_map(|w| w.chars().next().filter(|c| c.is_alphanumeric())).take(2).collect();
                let unread = self.accounts.get(&a.id).map(|x| x.unread).unwrap_or_else(|| AccountStatus::load(a.id).map(|s| s.unread).unwrap_or(0));
                serde_json::json!({ "id": a.id, "name": a.name, "service": a.service, "label": label, "mark": mark,
                    "color": hex(bg), "native": a.is_native(), "unread": unread })
            })
            .collect();
        let info = serde_json::json!({ "battery": true, "desktop": true, "favorites": self.settings.favorites });
        self.hub_eval(&format!("window.hub && hub.accounts({}, [], {info})", serde_json::Value::Array(list)));
    }

    fn hub_chats(&self, id: u32) {
        let Some(list) = self.accounts.get(&id).and_then(|a| a.chats.as_ref()) else { return };
        // Profile pictures come from the account's own media folder, through the list's address.
        let list = list.to_string().replace("zdm://media/", &format!("{}a{id}/", base("zdi")));
        self.hub_eval(&format!("window.hub && hub.chats({id}, {list})"));
    }

    fn session(&self, id: u32) -> Option<&native::Session> {
        self.accounts.get(&id).and_then(|a| a.session.as_ref())
    }

    fn send(&self, id: u32, msg: serde_json::Value) {
        if let (Some(s), Some(cmd)) = (self.session(id), native::command(&msg)) {
            s.send(cmd);
        }
    }

    fn handle(&mut self, ev: Ev) {
        match ev {
            Ev::Hub(m) => self.hub_msg(&m),
            Ev::Page(id, body) => self.page_msg(id, &body),
            Ev::Js(id, js) => {
                if let Some(a) = self.accounts.get(&id) {
                    let js = if js.contains("zdm://media/") { js.replace("zdm://media/", &format!("{}media/", base("zdm"))) } else { js };
                    let _ = a.view.evaluate_script(&js);
                }
            }
            Ev::Chats(id, list) => {
                if let Some(a) = self.accounts.get_mut(&id) {
                    a.chats = Some(list);
                }
                self.hub_chats(id);
            }
            Ev::Unread(id, n) => {
                if let Some(a) = self.accounts.get_mut(&id) {
                    if a.unread == n {
                        return;
                    }
                    a.unread = n;
                }
                let total: u32 = self.accounts.values().map(|a| a.unread).sum();
                self.window.set_title(&if total > 0 { format!("({total}) Inbox — {}", config::APP_NAME) } else { format!("Inbox — {}", config::APP_NAME) });
                self.hub_accounts();
                self.save_status();
            }
            Ev::Login(id, needed) => {
                if let Some(a) = self.accounts.get_mut(&id) {
                    a.needs_login = needed;
                }
                self.hub_eval(&format!("window.hub && hub.login({id}, {needed})"));
                self.save_status();
            }
            Ev::Notify { id, title, body } => {
                let Some(acc) = self.settings.account(id) else { return };
                if acc.notifications {
                    let name = self.accounts.get(&id).map(|a| a.name.clone()).unwrap_or_default();
                    let _ = web::notify(&self.settings, &name, &title, &body, &acc.sound, &[]);
                }
            }
        }
    }

    /// Messages from the list.
    fn hub_msg(&mut self, body: &str) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else { return };
        let acc = v["account"].as_u64().map(|x| x as u32).unwrap_or(0);
        let chat = v["chat"].as_str().unwrap_or("").to_string();
        match v["t"].as_str().unwrap_or("") {
            "ready" => {
                self.hub_accounts();
                for (id, a) in &self.accounts {
                    self.hub_eval(&format!("window.hub && hub.login({id}, {})", a.needs_login));
                }
                for id in self.native_ids() {
                    self.hub_chats(id);
                }
                if let Some(id) = self.selected {
                    self.hub_eval(&format!("window.hub && hub.selected({id}, '')"));
                }
            }
            "open" => {
                if !self.accounts.contains_key(&acc) {
                    open_web_account(acc);
                    return;
                }
                self.select(acc);
                if !chat.is_empty()
                    && let Some(a) = self.accounts.get(&acc)
                {
                    let _ = a.view.evaluate_script(&format!("window.zdNative && zdNative.openChat({})", serde_json::json!(chat)));
                }
                self.hub_eval(&format!("window.hub && hub.selected({acc}, {})", serde_json::json!(chat)));
            }
            // Right-click a chat: pin, mute, archive, mark read or unread — synced with the phone.
            "chat" => self.send(acc, serde_json::json!({ "t": "native", "a": "chat", "chat": chat, "action": v["action"], "hours": v["hours"] })),
            "avatars" => self.send(acc, serde_json::json!({ "t": "native", "a": "avatars", "ids": v["ids"] })),
            "readAll" => {
                for id in self.native_ids() {
                    self.send(id, serde_json::json!({ "t": "native", "a": "readall" }));
                }
            }
            "add" | "settings" => open_settings(),
            // Favourites: kept with the settings (the same list as the Linux window's).
            "favorites" => {
                let list: Vec<String> = v["list"].as_array().map(|l| l.iter().filter_map(|x| x.as_str().map(str::to_string)).take(200).collect()).unwrap_or_default();
                self.set_favorites(list);
            }
            _ => {}
        }
    }

    /// Keeps the favourites with the settings (the main window may have changed others meanwhile:
    /// only these change) and shows them everywhere.
    fn set_favorites(&mut self, list: Vec<String>) {
        if list == self.settings.favorites {
            return;
        }
        let mut fresh = Settings::load_saved().unwrap_or_else(|| self.settings.clone());
        fresh.favorites = list;
        fresh.save();
        self.settings = fresh;
        self.hub_accounts();
        for (id, a) in &self.accounts {
            let favs = serde_json::json!(account_favorites(&self.settings.favorites, *id));
            let _ = a.view.evaluate_script(&format!("window.zdNative && zdNative.favorites && zdNative.favorites({favs})"));
        }
    }

    /// A message from an account's chat page.
    fn page_msg(&mut self, id: u32, body: &str) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else { return };
        if v["t"] == "key" {
            return;
        }
        if v["t"] == "favorites" {
            let chats: Vec<String> = v["chats"].as_array().map(|l| l.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
            let list = merge_favorites(&self.settings.favorites, id, &chats);
            self.set_favorites(list);
            return;
        }
        if v["t"] == "ready"
            && let Some(a) = self.accounts.get(&id)
        {
            // The list beside it is the inbox's: the page shows just the chat.
            let _ = a.view.evaluate_script(&format!(
                "window.zdNative && (zdNative.density({}), zdNative.chatOnly && zdNative.chatOnly(true), zdNative.sounds && zdNative.sounds({}), zdNative.favorites && zdNative.favorites({}))",
                serde_json::json!(self.settings.density),
                self.settings.chat_sounds,
                serde_json::json!(account_favorites(&self.settings.favorites, id))
            ));
        }
        if let (Some(s), Some(cmd)) = (self.session(id), native::command(&v)) {
            s.send(cmd);
        }
    }

    /// Requests from the main window: show the inbox (on an account), from `darkhub --inbox` or a
    /// click on a native account there.
    fn commands(&mut self) {
        config::heartbeat("inbox");
        if let Some(cmd) = config::take_instance_command("inbox") {
            let id = cmd.strip_prefix("show").map(|r| r.trim().parse::<u32>().unwrap_or(0)).unwrap_or(0);
            self.show(id);
        }
        for id in self.native_ids() {
            let path = config::command_path(id);
            let Ok(cmd) = std::fs::read_to_string(&path) else { continue };
            let _ = std::fs::remove_file(&path);
            match cmd.trim() {
                "quit" => {}
                "reload" => {
                    if let Some(a) = self.accounts.get(&id) {
                        let _ = a.view.reload();
                    }
                }
                _ => self.show(id),
            }
        }
    }

    fn show(&mut self, id: u32) {
        if id != 0 {
            self.select(id);
            self.hub_eval(&format!("window.hub && hub.selected({id}, '')"));
        }
        self.window.set_visible(true);
        self.window.set_minimized(false);
        self.window.set_focus();
    }

    /// The main window's account bar shows the native accounts as open here, with their unread counts.
    fn save_status(&self) {
        for (id, a) in &self.accounts {
            AccountStatus { needs_login: a.needs_login, unread: a.unread, title: String::new(), pid: std::process::id(), updated: config::now_secs() }.save(*id);
        }
    }

    fn quit(&mut self) {
        for (id, a) in self.accounts.iter_mut() {
            // Each connection saves its chats as it stops.
            a.session.take();
            AccountStatus { needs_login: a.needs_login, unread: a.unread, ..Default::default() }.save(*id);
        }
        std::thread::sleep(Duration::from_millis(1200));
        config::release_instance("inbox");
        config::heartbeat_stop("inbox");
    }
}

/// A WhatsApp Web (or other) account: its own window, started or brought to the front.
fn open_web_account(id: u32) {
    let running = AccountStatus::load(id).map(|s| s.pid != 0 && s.pid != std::process::id()).unwrap_or(false);
    if running {
        config::send_command(id, "show");
    } else if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).arg("--webview").arg(id.to_string()).spawn();
    }
}

fn open_settings() {
    if config::instance_running("settings") {
        config::send_instance("settings", "show accounts");
    } else if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).arg("--settings").arg("accounts").spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_pictures_name_their_account() {
        assert_eq!(avatar_account("/a12/ABC.jpg"), Some(12));
        assert_eq!(avatar_account("/x/ABC.jpg"), None);
        assert!(base("zdm").ends_with('/'));
    }
}
