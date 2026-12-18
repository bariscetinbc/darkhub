// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 DarkHub contributors
//! A Chromium page inside DarkHub's window, for accounts that need calls (Teams by default).
//!
//! The browser engine built into Linux (WebKitGTK) is compiled without WebRTC, so Teams can't
//! call through it. Chromium comes from the Chromium Embedded Framework (CEF, BSD licence) via the
//! `cef` crate (MIT/Apache-2.0). It draws each page off-screen and this module paints the frames
//! into a GTK widget in the account's place, and hands it the mouse, keyboard and text input.
//! Each account has its own profile (cookies, storage) under its folder.
//!
//! Everything here runs on GTK's main thread: CEF is set up with an "external message pump", so
//! its browser-side work and callbacks happen there too.

use cef::{args::Args, *};
use gtk::gdk;
use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc as StdRc;
use std::time::Duration;

/// What a page tells the main window.
pub enum PageEvent {
    Title(String),
    Notify { nid: u64, title: String, body: String },
    Download(Option<PathBuf>, bool),
    /// A shortcut meant for DarkHub (Ctrl+1…9, Ctrl+, Ctrl+Q, Ctrl+R).
    Key(String),
}

pub type Sink = StdRc<dyn Fn(PageEvent)>;

/// Permissions the page may get (read when it asks).
pub type Allow = std::sync::Arc<std::sync::RwLock<crate::config::Settings>>;

// ---------- process start ----------

/// Chromium starts helper processes (renderer, GPU, network...) by running this program again
/// with `--type=...`. Call first thing in `main`: returns the exit code when this is one of them.
pub fn run_helper_process() -> Option<i32> {
    let is_helper = std::env::args().any(|a| a.starts_with("--type="));
    if !is_helper {
        return None;
    }
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let args = Args::new();
    let mut app = ZdApp::new(ZdAppState { dark: false });
    Some(execute_process(Some(args.as_main_args()), Some(&mut app), std::ptr::null_mut()))
}

#[derive(Clone)]
struct ZdAppState {
    dark: bool,
}

wrap_app! {
    struct ZdApp {
        state: ZdAppState,
    }

    impl App {
        fn on_before_command_line_processing(&self, _process_type: Option<&CefStringUtf16>, command_line: Option<&mut CommandLine>) {
            let Some(cl) = command_line else { return };
            // Screen sharing on Wayland goes through the desktop portal (PipeWire).
            cl.append_switch_with_value(Some(&"enable-features".into()), Some(&"WebRTCPipeWireCapturer".into()));
            cl.append_switch(Some(&"hide-crash-restore-bubble".into()));
            cl.append_switch(Some(&"noerrdialogs".into()));
            if self.state.dark {
                cl.append_switch(Some(&"force-dark-mode".into()));
            }
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(ZdProcess::new(0))
        }
    }
}

wrap_browser_process_handler! {
    struct ZdProcess {
        _unused: u8,
    }

    impl BrowserProcessHandler {
        fn on_schedule_message_pump_work(&self, delay_ms: i64) {
            // May be called from any thread: hand it to the main loop.
            let delay = delay_ms.clamp(0, 1000) as u64;
            glib::MainContext::default().invoke(move || {
                glib::timeout_add_local_once(Duration::from_millis(delay), pump);
            });
        }
    }
}

thread_local! {
    static STARTED: Cell<Option<bool>> = const { Cell::new(None) };
    static PUMPING: Cell<bool> = const { Cell::new(false) };
    static OPEN_VIEWS: Cell<usize> = const { Cell::new(0) };
}

fn pump() {
    if STARTED.with(|s| s.get()) != Some(true) || PUMPING.with(|p| p.replace(true)) {
        return;
    }
    do_message_loop_work();
    PUMPING.with(|p| p.set(false));
}

/// Where Chromium's own files are: next to DarkHub's program (copied there when it's built).
fn runtime_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.to_path_buf();
    dir.join("libcef.so").is_file().then_some(dir)
}

/// Chromium's data: each account's profile must be a folder directly inside it.
fn root_dir() -> PathBuf {
    crate::config::data_dir().join("chromium")
}

/// The profile (sign-in, cookies, storage) of an account's Chromium page.
pub fn profile_dir(account: u32) -> PathBuf {
    root_dir().join(format!("account-{account}"))
}

/// Whether Chromium can be used on this computer (its files are there).
pub fn available() -> bool {
    runtime_dir().is_some()
}

/// Starts Chromium the first time a page needs it. False when it can't be started.
fn ensure_started(dark: bool) -> bool {
    if let Some(ok) = STARTED.with(|s| s.get()) {
        return ok;
    }
    let ok = (|| {
        let dir = runtime_dir()?;
        let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
        let args = Args::new();
        let root = root_dir();
        let _ = std::fs::create_dir_all(&root);
        let exe = std::env::current_exe().ok()?;
        let settings = Settings {
            windowless_rendering_enabled: 1,
            external_message_pump: 1,
            no_sandbox: 0,
            persist_session_cookies: 1,
            root_cache_path: CefString::from(root.to_string_lossy().as_ref()),
            cache_path: CefString::from(root.to_string_lossy().as_ref()),
            resources_dir_path: CefString::from(dir.to_string_lossy().as_ref()),
            locales_dir_path: CefString::from(dir.join("locales").to_string_lossy().as_ref()),
            browser_subprocess_path: CefString::from(exe.to_string_lossy().as_ref()),
            log_severity: if cfg!(debug_assertions) { LogSeverity::WARNING } else { LogSeverity::DISABLE },
            ..Default::default()
        };
        let mut app = ZdApp::new(ZdAppState { dark });
        (initialize(Some(args.as_main_args()), Some(&settings), Some(&mut app), std::ptr::null_mut()) == 1).then_some(())
    })()
    .is_some();
    STARTED.with(|s| s.set(Some(ok)));
    if ok {
        // A steady beat besides the times Chromium asks for one.
        glib::timeout_add_local(Duration::from_millis(33), || {
            pump();
            glib::ControlFlow::Continue
        });
    }
    ok
}

/// Closes Chromium before DarkHub exits (pages save their cookies and storage first).
pub fn shutdown() {
    if STARTED.with(|s| s.get()) != Some(true) {
        return;
    }
    let until = std::time::Instant::now() + Duration::from_secs(3);
    while OPEN_VIEWS.with(|n| n.get()) > 0 && std::time::Instant::now() < until {
        do_message_loop_work();
        std::thread::sleep(Duration::from_millis(10));
    }
    for _ in 0..20 {
        do_message_loop_work();
    }
    STARTED.with(|s| s.set(Some(false)));
    cef::shutdown();
}

// ---------- one page ----------

/// What the GTK side and the Chromium callbacks share for one page.
struct Shared {
    area: gtk::DrawingArea,
    /// Size in logical pixels and the screen's scale.
    size: Cell<(i32, i32)>,
    scale: Cell<f32>,
    frame: RefCell<Option<gtk::cairo::ImageSurface>>,
    popup: RefCell<Option<gtk::cairo::ImageSurface>>,
    popup_rect: Cell<Option<(i32, i32, i32, i32)>>,
    browser: RefCell<Option<Browser>>,
    sink: Sink,
    allow: Allow,
    service_sign_in: &'static [&'static str],
    next_nid: Cell<u64>,
    closed: Cell<bool>,
    last_title: RefCell<String>,
}

#[derive(Clone)]
struct Handle(StdRc<Shared>);

pub struct View {
    shared: StdRc<Shared>,
    pub widget: gtk::DrawingArea,
}

/// The page script: notifications go to DarkHub's own desktop notifications (with click-to-open).
const BRIDGE: &str = r#"(() => {
  if (window.__zdBridge) return; window.__zdBridge = true;
  let nid = 0; const shown = {};
  class ZdNotification extends EventTarget {
    constructor(title, options = {}) {
      super(); this.title = String(title || ""); this.body = String(options.body || ""); this.tag = options.tag || ""; this.data = options.data;
      this.onclick = null; this.onclose = null; this.onshow = null; this.onerror = null;
      const id = ++nid; shown[id] = this;
      console.log("__zd:" + JSON.stringify({ t: "notify", nid: id, title: this.title, body: this.body }));
    }
    close() {}
    static get permission() { return "granted"; }
    static requestPermission(cb) { if (cb) cb("granted"); return Promise.resolve("granted"); }
  }
  try { Object.defineProperty(window, "Notification", { value: ZdNotification, configurable: true, writable: true }); } catch (e) {}
  window.__zdNotifyClick = (id) => {
    const n = shown[id]; window.focus();
    if (!n) return;
    const ev = new Event("click");
    try { if (typeof n.onclick === "function") n.onclick(ev); n.dispatchEvent(ev); } catch (e) {}
  };
  try {
    if (window.ServiceWorkerRegistration)
      ServiceWorkerRegistration.prototype.showNotification = function (title, options) { new ZdNotification(title, options); return Promise.resolve(); };
  } catch (e) {}
  try {
    const q = navigator.permissions && navigator.permissions.query.bind(navigator.permissions);
    if (q) navigator.permissions.query = (d) => (d && d.name === "notifications") ? Promise.resolve({ state: "granted", onchange: null }) : q(d);
  } catch (e) {}
})();"#;

impl View {
    /// Opens `url` in a new page with the profile in `profile`. None when Chromium can't start.
    pub fn new(url: &str, profile: &Path, dark: bool, sink: Sink, allow: Allow, sign_in: &'static [&'static str]) -> Option<View> {
        if !ensure_started(dark) {
            return None;
        }
        let area = gtk::DrawingArea::new();
        area.set_hexpand(true);
        area.set_vexpand(true);
        area.set_can_focus(true);
        area.add_events(
            gdk::EventMask::BUTTON_PRESS_MASK
                | gdk::EventMask::BUTTON_RELEASE_MASK
                | gdk::EventMask::POINTER_MOTION_MASK
                | gdk::EventMask::SCROLL_MASK
                | gdk::EventMask::SMOOTH_SCROLL_MASK
                | gdk::EventMask::KEY_PRESS_MASK
                | gdk::EventMask::KEY_RELEASE_MASK
                | gdk::EventMask::LEAVE_NOTIFY_MASK
                | gdk::EventMask::FOCUS_CHANGE_MASK,
        );
        let shared = StdRc::new(Shared {
            area: area.clone(),
            size: Cell::new((800, 600)),
            scale: Cell::new(area.scale_factor().max(1) as f32),
            frame: RefCell::new(None),
            popup: RefCell::new(None),
            popup_rect: Cell::new(None),
            browser: RefCell::new(None),
            sink,
            allow,
            service_sign_in: sign_in,
            next_nid: Cell::new(0),
            closed: Cell::new(false),
            last_title: RefCell::new(String::new()),
        });
        connect_widget(&shared);

        let _ = std::fs::create_dir_all(profile);
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(profile, std::fs::Permissions::from_mode(0o700));
        }
        let mut context = request_context_create_context(
            Some(&RequestContextSettings {
                cache_path: CefString::from(profile.to_string_lossy().as_ref()),
                persist_session_cookies: 1,
                ..Default::default()
            }),
            None,
        );
        let window_info = WindowInfo { windowless_rendering_enabled: 1, ..Default::default() };
        // Without these, pages asking for a sans-serif font get Times: use the desktop's fonts.
        let browser_settings = BrowserSettings {
            windowless_frame_rate: 30,
            standard_font_family: CefString::from("Sans"),
            sans_serif_font_family: CefString::from("Sans"),
            serif_font_family: CefString::from("Serif"),
            fixed_font_family: CefString::from("Monospace"),
            ..Default::default()
        };
        let h = Handle(shared.clone());
        let mut client = ZdClient::new(
            ZdRender::new(h.clone()),
            ZdDisplay::new(h.clone()),
            ZdLife::new(h.clone()),
            ZdLoad::new(h.clone()),
            ZdPermission::new(h.clone()),
            ZdDownload::new(h.clone()),
            ZdDialog::new(h.clone()),
            ZdMenu::new(h.clone()),
        );
        let ok = browser_host_create_browser(
            Some(&window_info),
            Some(&mut client),
            Some(&CefString::from(url)),
            Some(&browser_settings),
            None,
            context.as_mut(),
        );
        if ok != 1 {
            return None;
        }
        OPEN_VIEWS.with(|n| n.set(n.get() + 1));
        Some(View { shared, widget: area })
    }

    fn browser(&self) -> Option<Browser> {
        self.shared.browser.borrow().clone()
    }

    pub fn reload(&self) {
        if let Some(b) = self.browser() {
            b.reload();
        }
    }

    pub fn load_url(&self, url: &str) {
        if let Some(f) = self.browser().and_then(|b| b.main_frame()) {
            f.load_url(Some(&CefString::from(url)));
        }
    }

    pub fn run_script(&self, js: &str) {
        if let Some(f) = self.browser().and_then(|b| b.main_frame()) {
            f.execute_java_script(Some(&CefString::from(js)), Some(&CefString::from("darkhub://script")), 0);
        }
    }

    /// Page zoom: 1.0 is 100 %.
    pub fn zoom(&self, factor: f64) {
        if let Some(h) = self.browser().and_then(|b| b.host()) {
            h.set_zoom_level(factor.max(0.25).ln() / 1.2f64.ln());
        }
    }

    /// Closes the page and waits (up to 3 s) until Chromium has let go of its profile.
    pub fn close_and_wait(self) {
        let shared = self.shared.clone();
        drop(self);
        let until = std::time::Instant::now() + Duration::from_secs(3);
        while !shared.closed.get() && std::time::Instant::now() < until {
            pump();
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl View {
    /// Development check: run an editing command as the shortcut would.
    pub fn debug_edit(&self, what: &str) {
        if cfg!(debug_assertions) {
            if let Some(h) = self.browser().and_then(|b| b.host()) {
                h.set_focus(1);
            }
            edit(&self.shared, what);
        }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        if let Some(h) = self.browser().and_then(|b| b.host()) {
            h.close_browser(1);
        }
    }
}

// ---------- GTK side: drawing and input ----------

fn connect_widget(s: &StdRc<Shared>) {
    let area = &s.area;
    let w = StdRc::downgrade(s);
    area.connect_draw(move |widget, cr| {
        let Some(s) = w.upgrade() else { return glib::Propagation::Proceed };
        let alloc = widget.allocation();
        cr.set_source_rgb(0.04, 0.05, 0.06);
        let _ = cr.paint();
        if let Some(img) = s.frame.borrow().as_ref() {
            let _ = cr.set_source_surface(img, 0.0, 0.0);
            let _ = cr.paint();
        }
        if let (Some(img), Some((x, y, _, _))) = (s.popup.borrow().as_ref(), s.popup_rect.get()) {
            let _ = cr.set_source_surface(img, x as f64, y as f64);
            let _ = cr.paint();
        }
        let _ = alloc;
        glib::Propagation::Stop
    });

    let w = StdRc::downgrade(s);
    area.connect_size_allocate(move |widget, alloc| {
        let Some(s) = w.upgrade() else { return };
        let scale = widget.scale_factor().max(1) as f32;
        let size = (alloc.width().max(1), alloc.height().max(1));
        let scale_changed = (scale - s.scale.get()).abs() > f32::EPSILON;
        if size != s.size.get() || scale_changed {
            s.size.set(size);
            s.scale.set(scale);
            if let Some(h) = s.browser.borrow().as_ref().and_then(|b| b.host()) {
                if scale_changed {
                    h.notify_screen_info_changed();
                }
                h.was_resized();
            }
        }
    });

    let w = StdRc::downgrade(s);
    area.connect_map(move |_| {
        if let Some(h) = w.upgrade().and_then(|s| s.browser.borrow().as_ref().and_then(|b| b.host())) {
            h.was_hidden(0);
        }
    });
    let w = StdRc::downgrade(s);
    area.connect_unmap(move |_| {
        if let Some(h) = w.upgrade().and_then(|s| s.browser.borrow().as_ref().and_then(|b| b.host())) {
            h.was_hidden(1);
        }
    });

    let host = {
        let w = StdRc::downgrade(s);
        move || w.upgrade().and_then(|s| s.browser.borrow().as_ref().and_then(|b| b.host()))
    };

    let h = host.clone();
    area.connect_motion_notify_event(move |_, e| {
        if let Some(h) = h() {
            let (x, y) = e.position();
            h.send_mouse_move_event(Some(&MouseEvent { x: x as i32, y: y as i32, modifiers: flags(e.state()) }), 0);
        }
        glib::Propagation::Stop
    });
    let h = host.clone();
    area.connect_leave_notify_event(move |_, e| {
        if let Some(h) = h() {
            let (x, y) = e.position();
            h.send_mouse_move_event(Some(&MouseEvent { x: x as i32, y: y as i32, modifiers: flags(e.state()) }), 1);
        }
        glib::Propagation::Proceed
    });
    let h = host.clone();
    area.connect_button_press_event(move |widget, e| {
        widget.grab_focus();
        let count = match e.event_type() {
            gdk::EventType::DoubleButtonPress => 2,
            gdk::EventType::TripleButtonPress => 3,
            _ => 1,
        };
        if let (Some(h), Some(button)) = (h(), button(e.button())) {
            let (x, y) = e.position();
            h.send_mouse_click_event(Some(&MouseEvent { x: x as i32, y: y as i32, modifiers: flags(e.state()) }), button, 0, count);
        }
        glib::Propagation::Stop
    });
    let h = host.clone();
    area.connect_button_release_event(move |_, e| {
        if let (Some(h), Some(button)) = (h(), button(e.button())) {
            let (x, y) = e.position();
            h.send_mouse_click_event(Some(&MouseEvent { x: x as i32, y: y as i32, modifiers: flags(e.state()) }), button, 1, 1);
        }
        glib::Propagation::Stop
    });
    let h = host.clone();
    area.connect_scroll_event(move |_, e| {
        if let Some(h) = h() {
            let (x, y) = e.position();
            let (dx, dy) = match e.direction() {
                gdk::ScrollDirection::Up => (0.0, 1.0),
                gdk::ScrollDirection::Down => (0.0, -1.0),
                gdk::ScrollDirection::Left => (1.0, 0.0),
                gdk::ScrollDirection::Right => (-1.0, 0.0),
                _ => {
                    let (dx, dy) = e.delta();
                    (-dx, -dy)
                }
            };
            let ev = MouseEvent { x: x as i32, y: y as i32, modifiers: flags(e.state()) };
            h.send_mouse_wheel_event(Some(&ev), (dx * 60.0) as i32, (dy * 60.0) as i32);
        }
        glib::Propagation::Stop
    });

    // Typing: an input method (accents, dead keys, CJK…) gets the first look at each key.
    let im = gtk::IMMulticontext::new();
    let h = host.clone();
    im.connect_commit(move |_, text| {
        if let Some(h) = h() {
            for ch in text.chars() {
                send_char(&h, ch, 0);
            }
        }
    });
    let im_focus = im.clone();
    area.connect_realize(move |widget| {
        im_focus.set_client_window(widget.window().as_ref());
    });
    let h = host.clone();
    let im_in = im.clone();
    area.connect_focus_in_event(move |_, _| {
        im_in.focus_in();
        if let Some(h) = h() {
            h.set_focus(1);
        }
        glib::Propagation::Proceed
    });
    let h = host.clone();
    let im_out = im.clone();
    area.connect_focus_out_event(move |_, _| {
        im_out.focus_out();
        if let Some(h) = h() {
            h.set_focus(0);
        }
        glib::Propagation::Proceed
    });
    let h = host.clone();
    let w = StdRc::downgrade(s);
    let im_press = im.clone();
    area.connect_key_press_event(move |_, e| {
        let state = e.state();
        let keyval = e.keyval();
        // DarkHub's own shortcuts.
        if state.contains(gdk::ModifierType::CONTROL_MASK) && !state.contains(gdk::ModifierType::MOD1_MASK)
            && let Some(c) = keyval.to_unicode().map(|c| c.to_ascii_lowercase())
                && (c.is_ascii_digit() && c != '0' || matches!(c, ',' | 'q' | 'r' | 'l')) {
                    if let Some(s) = w.upgrade() {
                        (s.sink)(PageEvent::Key(c.to_string()));
                    }
                    return glib::Propagation::Stop;
                }
        // Copy, cut, paste, select all, undo: through the desktop clipboard.
        let ctrl = state.contains(gdk::ModifierType::CONTROL_MASK) && !state.contains(gdk::ModifierType::MOD1_MASK);
        let shift = state.contains(gdk::ModifierType::SHIFT_MASK);
        let letter = keyval.to_lower().to_unicode().filter(|c| c.is_ascii_alphabetic())
            // Other keyboard layouts: the key's letter on the first level (Ctrl+V on a Cyrillic layout).
            .or_else(|| char::from_u32(windows_key_code(keyval, e.hardware_keycode()) as u32).filter(|c| c.is_ascii_uppercase()).map(|c| c.to_ascii_lowercase()));
        let command = match (ctrl, shift, letter, keyval) {
            (true, _, Some('v'), _) => Some("paste"),
            (true, false, Some('c'), _) => Some("copy"),
            (true, false, Some('x'), _) => Some("cut"),
            (true, false, Some('a'), _) => Some("selectall"),
            (true, false, Some('z'), _) => Some("undo"),
            (true, true, Some('z'), _) | (true, false, Some('y'), _) => Some("redo"),
            (false, true, _, gdk::keys::constants::Insert) => Some("paste"),
            (true, false, _, gdk::keys::constants::Insert) => Some("copy"),
            (false, true, _, gdk::keys::constants::Delete) => Some("cut"),
            _ => None,
        };
        if let (Some(cmd), Some(s)) = (command, w.upgrade()) {
            edit(&s, cmd);
            return glib::Propagation::Stop;
        }
        let Some(h) = h() else { return glib::Propagation::Stop };
        let mods = flags(state);
        let vk = windows_key_code(keyval, e.hardware_keycode());
        let raw = KeyEvent {
            type_: KeyEventType::RAWKEYDOWN,
            modifiers: mods,
            windows_key_code: vk,
            native_key_code: e.hardware_keycode() as i32,
            ..Default::default()
        };
        h.send_key_event(Some(&raw));
        // Text: through the input method, or the key's own character.
        let plain = !state.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::MOD1_MASK);
        if plain && im_press.filter_keypress(e) {
            return glib::Propagation::Stop;
        }
        let ch = match keyval {
            gdk::keys::constants::Return | gdk::keys::constants::KP_Enter => Some('\r'),
            gdk::keys::constants::Tab | gdk::keys::constants::ISO_Left_Tab => None,
            _ => keyval.to_unicode().filter(|c| !c.is_control()),
        };
        if let Some(ch) = ch {
            // Ctrl+letter still needs its character event for shortcuts like Ctrl+C.
            send_char(&h, ch, mods);
        }
        glib::Propagation::Stop
    });
    let h = host.clone();
    let im_release = im;
    area.connect_key_release_event(move |_, e| {
        let _ = im_release.filter_keypress(e);
        if let Some(h) = h() {
            let ev = KeyEvent {
                type_: KeyEventType::KEYUP,
                modifiers: flags(e.state()),
                windows_key_code: windows_key_code(e.keyval(), e.hardware_keycode()),
                native_key_code: e.hardware_keycode() as i32,
                ..Default::default()
            };
            h.send_key_event(Some(&ev));
        }
        glib::Propagation::Stop
    });
}

/// Clipboard and editing commands, through the desktop's clipboard: Chromium drawn off-screen
/// doesn't reach it on its own, so paste would do nothing and copies wouldn't leave the page.
fn edit(s: &Shared, what: &str) {
    let Some(browser) = s.browser.borrow().clone() else { return };
    let Some(frame) = browser.focused_frame().or_else(|| browser.main_frame()) else { return };
    match what {
        "paste" => {
            // Typed in as if the person typed it, so sign-in forms and chat boxes notice it.
            gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD).request_text(move |_, text| {
                if cfg!(debug_assertions) && std::env::var_os("DARKHUB_TRACE").is_some() {
                    eprintln!("paste: clipboard has {} characters", text.as_ref().map(|t| t.len()).unwrap_or(0));
                }
                let Some(t) = text.filter(|t| !t.is_empty()) else { return };
                let js = format!(
                    "(() => {{ const t = {}; if (!document.execCommand('insertText', false, t)) {{ const a = document.activeElement; \
                     if (a && typeof a.setRangeText === 'function') {{ a.setRangeText(t, a.selectionStart, a.selectionEnd, 'end'); a.dispatchEvent(new Event('input', {{ bubbles: true }})); }} }} }})()",
                    serde_json::json!(t)
                );
                frame.execute_java_script(Some(&CefString::from(js.as_str())), Some(&CefString::from("darkhub://paste")), 0);
            });
        }
        "copy" | "cut" => {
            // The selection goes to the desktop clipboard first, then the page copies or cuts as usual.
            let js = r#"(() => { const a = document.activeElement; let t = String(getSelection() || "");
              if (!t && a && typeof a.selectionStart === "number" && a.value !== undefined && a.type !== "password") t = a.value.substring(a.selectionStart, a.selectionEnd);
              if (t) console.log("__zd:" + JSON.stringify({ t: "copy", text: t })); })()"#;
            frame.execute_java_script(Some(&CefString::from(js)), Some(&CefString::from("darkhub://edit")), 0);
            if what == "copy" { frame.copy() } else { frame.cut() }
        }
        "selectall" => frame.select_all(),
        "undo" => frame.undo(),
        "redo" => frame.redo(),
        _ => {}
    }
}

fn send_char(h: &BrowserHost, ch: char, modifiers: u32) {
    let mut buf = [0u16; 2];
    for unit in ch.encode_utf16(&mut buf).iter() {
        let ev = KeyEvent {
            type_: KeyEventType::CHAR,
            modifiers,
            windows_key_code: *unit as i32,
            character: *unit,
            unmodified_character: *unit,
            ..Default::default()
        };
        h.send_key_event(Some(&ev));
    }
}

fn button(n: u32) -> Option<MouseButtonType> {
    match n {
        1 => Some(MouseButtonType::LEFT),
        2 => Some(MouseButtonType::MIDDLE),
        3 => Some(MouseButtonType::RIGHT),
        _ => None,
    }
}

/// GTK modifier state as CEF event flags.
fn flags(s: gdk::ModifierType) -> u32 {
    let mut f = 0;
    if s.contains(gdk::ModifierType::LOCK_MASK) {
        f |= 1;
    }
    if s.contains(gdk::ModifierType::SHIFT_MASK) {
        f |= 2;
    }
    if s.contains(gdk::ModifierType::CONTROL_MASK) {
        f |= 4;
    }
    if s.contains(gdk::ModifierType::MOD1_MASK) {
        f |= 8;
    }
    if s.contains(gdk::ModifierType::BUTTON1_MASK) {
        f |= 16;
    }
    if s.contains(gdk::ModifierType::BUTTON2_MASK) {
        f |= 32;
    }
    if s.contains(gdk::ModifierType::BUTTON3_MASK) {
        f |= 64;
    }
    if s.contains(gdk::ModifierType::MOD2_MASK) {
        f |= 256;
    }
    f
}

/// The Windows virtual-key code Chromium expects for a key.
fn windows_key_code(keyval: gdk::keys::Key, hardware: u16) -> i32 {
    use gdk::keys::constants as k;
    let code = |key: gdk::keys::Key| -> i32 {
        let v = *key;
        match key {
            k::BackSpace => 0x08,
            k::Tab | k::ISO_Left_Tab => 0x09,
            k::Return | k::KP_Enter => 0x0D,
            k::Shift_L | k::Shift_R => 0x10,
            k::Control_L | k::Control_R => 0x11,
            k::Alt_L | k::Alt_R | k::ISO_Level3_Shift => 0x12,
            k::Pause => 0x13,
            k::Caps_Lock => 0x14,
            k::Escape => 0x1B,
            k::space | k::KP_Space => 0x20,
            k::Page_Up | k::KP_Page_Up => 0x21,
            k::Page_Down | k::KP_Page_Down => 0x22,
            k::End | k::KP_End => 0x23,
            k::Home | k::KP_Home => 0x24,
            k::Left | k::KP_Left => 0x25,
            k::Up | k::KP_Up => 0x26,
            k::Right | k::KP_Right => 0x27,
            k::Down | k::KP_Down => 0x28,
            k::Print => 0x2C,
            k::Insert | k::KP_Insert => 0x2D,
            k::Delete | k::KP_Delete => 0x2E,
            k::Super_L => 0x5B,
            k::Super_R => 0x5C,
            k::Menu => 0x5D,
            k::KP_Multiply => 0x6A,
            k::KP_Add => 0x6B,
            k::KP_Subtract => 0x6D,
            k::KP_Decimal => 0x6E,
            k::KP_Divide => 0x6F,
            k::Num_Lock => 0x90,
            k::Scroll_Lock => 0x91,
            k::semicolon | k::colon => 0xBA,
            k::equal | k::plus => 0xBB,
            k::comma | k::less => 0xBC,
            k::minus | k::underscore => 0xBD,
            k::period | k::greater => 0xBE,
            k::slash | k::question => 0xBF,
            k::grave | k::asciitilde => 0xC0,
            k::bracketleft | k::braceleft => 0xDB,
            k::backslash | k::bar => 0xDC,
            k::bracketright | k::braceright => 0xDD,
            k::apostrophe | k::quotedbl => 0xDE,
            _ if (*k::a..=*k::z).contains(&v) => (v - *k::a + 0x41) as i32,
            _ if (*k::A..=*k::Z).contains(&v) => (v - *k::A + 0x41) as i32,
            _ if (*k::_0..=*k::_9).contains(&v) => (v - *k::_0 + 0x30) as i32,
            _ if (*k::KP_0..=*k::KP_9).contains(&v) => (v - *k::KP_0 + 0x60) as i32,
            _ if (*k::F1..=*k::F24).contains(&v) => (v - *k::F1 + 0x70) as i32,
            _ => 0,
        }
    };
    let c = code(keyval);
    if c != 0 {
        return c;
    }
    // Other layouts: what the same key gives on the first layout level (for shortcuts).
    let Some(keymap) = gdk::Display::default().and_then(|d| gdk::Keymap::for_display(&d)) else { return 0 };
    keymap.entries_for_keycode(hardware as u32).into_iter().find(|(entry, _)| entry.group() == 0 && entry.level() == 0).map(|(_, kv)| code(gdk::keys::Key::from(kv))).unwrap_or(0)
}

fn cursor_name(t: &CursorType) -> &'static str {
    match *t {
        CursorType::HAND => "pointer",
        CursorType::IBEAM => "text",
        CursorType::VERTICALTEXT => "vertical-text",
        CursorType::WAIT => "wait",
        CursorType::PROGRESS => "progress",
        CursorType::HELP => "help",
        CursorType::CROSS => "crosshair",
        CursorType::MOVE => "move",
        CursorType::EASTRESIZE => "e-resize",
        CursorType::WESTRESIZE => "w-resize",
        CursorType::NORTHRESIZE => "n-resize",
        CursorType::SOUTHRESIZE => "s-resize",
        CursorType::NORTHEASTRESIZE => "ne-resize",
        CursorType::NORTHWESTRESIZE => "nw-resize",
        CursorType::SOUTHEASTRESIZE => "se-resize",
        CursorType::SOUTHWESTRESIZE => "sw-resize",
        CursorType::EASTWESTRESIZE | CursorType::COLUMNRESIZE => "col-resize",
        CursorType::NORTHSOUTHRESIZE | CursorType::ROWRESIZE => "row-resize",
        CursorType::NOTALLOWED | CursorType::NODROP => "not-allowed",
        CursorType::COPY => "copy",
        CursorType::ALIAS => "alias",
        CursorType::CELL => "cell",
        CursorType::CONTEXTMENU => "context-menu",
        CursorType::ZOOMIN => "zoom-in",
        CursorType::NONE => "none",
        _ => "default",
    }
}

// ---------- Chromium side: callbacks ----------

wrap_client! {
    struct ZdClient {
        render: RenderHandler,
        display: DisplayHandler,
        life: LifeSpanHandler,
        load: LoadHandler,
        permission: PermissionHandler,
        download: DownloadHandler,
        dialog: DialogHandler,
        menu: ContextMenuHandler,
    }

    impl Client {
        fn render_handler(&self) -> Option<RenderHandler> {
            Some(self.render.clone())
        }
        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(self.display.clone())
        }
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(self.life.clone())
        }
        fn load_handler(&self) -> Option<LoadHandler> {
            Some(self.load.clone())
        }
        fn permission_handler(&self) -> Option<PermissionHandler> {
            Some(self.permission.clone())
        }
        fn download_handler(&self) -> Option<DownloadHandler> {
            Some(self.download.clone())
        }
        fn dialog_handler(&self) -> Option<DialogHandler> {
            Some(self.dialog.clone())
        }
        fn context_menu_handler(&self) -> Option<ContextMenuHandler> {
            Some(self.menu.clone())
        }
    }
}

wrap_render_handler! {
    struct ZdRender {
        h: Handle,
    }

    impl RenderHandler {
        fn view_rect(&self, _browser: Option<&mut Browser>, rect: Option<&mut Rect>) {
            if let Some(rect) = rect {
                let (w, h) = self.h.0.size.get();
                rect.x = 0;
                rect.y = 0;
                rect.width = w.max(1);
                rect.height = h.max(1);
            }
        }

        fn screen_info(&self, _browser: Option<&mut Browser>, info: Option<&mut ScreenInfo>) -> ::std::os::raw::c_int {
            let Some(info) = info else { return 0 };
            let (w, h) = self.h.0.size.get();
            info.device_scale_factor = self.h.0.scale.get();
            info.depth = 24;
            info.depth_per_component = 8;
            info.rect = Rect { x: 0, y: 0, width: w, height: h };
            info.available_rect = info.rect.clone();
            1
        }

        fn on_popup_show(&self, _browser: Option<&mut Browser>, show: ::std::os::raw::c_int) {
            if show == 0 {
                self.h.0.popup_rect.set(None);
                *self.h.0.popup.borrow_mut() = None;
                self.h.0.area.queue_draw();
            }
        }

        fn on_popup_size(&self, _browser: Option<&mut Browser>, rect: Option<&Rect>) {
            if let Some(r) = rect {
                self.h.0.popup_rect.set(Some((r.x, r.y, r.width, r.height)));
            }
        }

        fn on_paint(
            &self,
            _browser: Option<&mut Browser>,
            type_: PaintElementType,
            _dirty_rects: Option<&[Rect]>,
            buffer: *const u8,
            width: ::std::os::raw::c_int,
            height: ::std::os::raw::c_int,
        ) {
            if buffer.is_null() || width <= 0 || height <= 0 {
                return;
            }
            let s = &self.h.0;
            let slot = if type_ == PaintElementType::POPUP { &s.popup } else { &s.frame };
            let mut slot = slot.borrow_mut();
            let fits = slot.as_ref().map(|i| i.width() == width && i.height() == height).unwrap_or(false);
            if !fits {
                *slot = gtk::cairo::ImageSurface::create(gtk::cairo::Format::ARgb32, width, height).ok();
            }
            let Some(img) = slot.as_mut() else { return };
            let scale = s.scale.get() as f64;
            img.set_device_scale(scale, scale);
            let stride = img.stride() as usize;
            let row = width as usize * 4;
            let src = unsafe { std::slice::from_raw_parts(buffer, row * height as usize) };
            if let Ok(mut data) = img.data() {
                for y in 0..height as usize {
                    data[y * stride..y * stride + row].copy_from_slice(&src[y * row..(y + 1) * row]);
                }
            }
            img.mark_dirty();
            s.area.queue_draw();
            // Development check: save what the page draws (no picture of the desktop needed).
            if cfg!(debug_assertions) && type_ != PaintElementType::POPUP {
                thread_local! { static LAST: Cell<Option<std::time::Instant>> = const { Cell::new(None) }; }
                let due = LAST.with(|l| l.get().map(|t| t.elapsed() > Duration::from_secs(2)).unwrap_or(true));
                if let (true, Some(path)) = (due, std::env::var_os("DARKHUB_CEF_SHOT")) {
                    LAST.with(|l| l.set(Some(std::time::Instant::now())));
                    let path = PathBuf::from(path);
                    let tmp = path.with_extension("tmp.png");
                    let mut rgba = src.to_vec();
                    for px in rgba.as_chunks_mut::<4>().0 {
                        px.swap(0, 2);
                    }
                    if image::save_buffer(&tmp, &rgba, width as u32, height as u32, image::ColorType::Rgba8).is_ok() {
                        let _ = std::fs::rename(&tmp, &path);
                    }
                }
            }
        }
    }
}

wrap_display_handler! {
    struct ZdDisplay {
        h: Handle,
    }

    impl DisplayHandler {
        fn on_title_change(&self, _browser: Option<&mut Browser>, title: Option<&CefString>) {
            let Some(t) = title.map(|t| t.to_string()) else { return };
            if self.h.0.last_title.replace(t.clone()) != t {
                (self.h.0.sink)(PageEvent::Title(t));
            }
        }

        fn on_console_message(
            &self,
            _browser: Option<&mut Browser>,
            _level: LogSeverity,
            message: Option<&CefString>,
            _source: Option<&CefString>,
            _line: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            let Some(msg) = message.map(|m| m.to_string()) else { return 0 };
            let Some(json) = msg.strip_prefix("__zd:") else { return 0 };
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(json)
                && v["t"] == "copy" {
                    if let Some(t) = v["text"].as_str() {
                        gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD).set_text(t);
                    }
                    return 1;
                }
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(json)
                && v["t"] == "notify" {
                    let s = &self.h.0;
                    s.next_nid.set(s.next_nid.get() + 1);
                    (s.sink)(PageEvent::Notify {
                        nid: v["nid"].as_u64().unwrap_or(0),
                        title: v["title"].as_str().unwrap_or("").to_string(),
                        body: v["body"].as_str().unwrap_or("").to_string(),
                    });
                }
            1
        }

        fn on_cursor_change(
            &self,
            _browser: Option<&mut Browser>,
            _cursor: ::std::os::raw::c_ulong,
            type_: CursorType,
            _custom_cursor_info: Option<&CursorInfo>,
        ) -> ::std::os::raw::c_int {
            let area = &self.h.0.area;
            if let Some(win) = area.window() {
                let cursor = gdk::Cursor::from_name(&area.display(), cursor_name(&type_));
                win.set_cursor(cursor.as_ref());
            }
            1
        }
    }
}

wrap_life_span_handler! {
    struct ZdLife {
        h: Handle,
    }

    impl LifeSpanHandler {
        fn on_before_popup(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: ::std::os::raw::c_int,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            _target_disposition: WindowOpenDisposition,
            _user_gesture: ::std::os::raw::c_int,
            _popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            // No separate windows: sign-in pages open in place, links in the person's browser.
            let url = target_url.map(|u| u.to_string()).unwrap_or_default();
            if self.h.0.service_sign_in.iter().any(|p| url.starts_with(p)) {
                if let Some(f) = self.h.0.browser.borrow().as_ref().and_then(|b| b.main_frame()) {
                    f.load_url(Some(&CefString::from(url.as_str())));
                }
            } else if url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:") || url.starts_with("tel:") {
                crate::config::open_external(&url);
            }
            1
        }

        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(b) = browser else { return };
            *self.h.0.browser.borrow_mut() = Some(b.clone());
            if let Some(host) = b.host() {
                host.was_resized();
                if !self.h.0.area.is_mapped() {
                    host.was_hidden(1);
                }
            }
        }

        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            let s = &self.h.0;
            if !s.closed.replace(true) {
                OPEN_VIEWS.with(|n| n.set(n.get().saturating_sub(1)));
            }
            *s.browser.borrow_mut() = None;
        }
    }
}

wrap_load_handler! {
    struct ZdLoad {
        h: Handle,
    }

    impl LoadHandler {
        fn on_load_start(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, _transition_type: TransitionType) {
            let _ = &self.h;
            if let Some(f) = frame
                && f.is_main() == 1 {
                    f.execute_java_script(Some(&CefString::from(BRIDGE)), Some(&CefString::from("darkhub://bridge")), 0);
                }
        }
    }
}

/// What a page may have without asking, as Chromium's permission bits, from the switches in Settings.
/// Anything without a switch (USB, MIDI, protocol handlers, local fonts…) stays off.
fn prompt_bits(s: &crate::config::Settings) -> u32 {
    const CAMERA_MOVE: u32 = 1 << 1;
    const CAMERA: u32 = 1 << 2;
    const CLIPBOARD: u32 = 1 << 4;
    const TOP_LEVEL_STORAGE: u32 = 1 << 5;
    const DISK: u32 = 1 << 6;
    const LOCATION: u32 = 1 << 8;
    const MICROPHONE: u32 = 1 << 12;
    const DOWNLOADS: u32 = 1 << 14;
    const NOTIFICATIONS: u32 = 1 << 15;
    const STORAGE: u32 = 1 << 20;
    // Signing in with Microsoft needs its cookies inside Teams' page (storage); notifications have
    // their own switch, and downloads show up in DarkHub.
    let mut bits = TOP_LEVEL_STORAGE | DISK | DOWNLOADS | NOTIFICATIONS | STORAGE;
    for (on, b) in [(s.allow_camera, CAMERA | CAMERA_MOVE), (s.allow_microphone, MICROPHONE), (s.allow_location, LOCATION), (s.allow_clipboard, CLIPBOARD)] {
        if on {
            bits |= b;
        }
    }
    bits
}

wrap_permission_handler! {
    struct ZdPermission {
        h: Handle,
    }

    impl PermissionHandler {
        fn on_request_media_access_permission(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _requesting_origin: Option<&CefString>,
            requested_permissions: u32,
            callback: Option<&mut MediaAccessCallback>,
        ) -> ::std::os::raw::c_int {
            let Some(cb) = callback else { return 0 };
            let (mic, cam, screen) = self.h.0.allow.read().map(|s| (s.allow_microphone, s.allow_camera, s.allow_screen)).unwrap_or((true, true, true));
            // Device audio 1, device video 2, desktop audio 4, desktop video 8.
            let mut allowed = 0;
            if mic {
                allowed |= 1;
            }
            if cam {
                allowed |= 2;
            }
            if screen {
                allowed |= 4 | 8;
            }
            cb.cont(requested_permissions & allowed);
            1
        }

        fn on_show_permission_prompt(
            &self,
            _browser: Option<&mut Browser>,
            _prompt_id: u64,
            _requesting_origin: Option<&CefString>,
            requested_permissions: u32,
            callback: Option<&mut PermissionPromptCallback>,
        ) -> ::std::os::raw::c_int {
            let Some(cb) = callback else { return 0 };
            let allowed = self.h.0.allow.read().map(|s| prompt_bits(&s)).unwrap_or(0);
            // Everything it asks for has to be allowed in Settings; one answer covers them all.
            let ok = requested_permissions != 0 && requested_permissions & !allowed == 0;
            cb.cont(if ok { PermissionRequestResult::ACCEPT } else { PermissionRequestResult::DENY });
            1
        }
    }
}

wrap_download_handler! {
    struct ZdDownload {
        h: Handle,
    }

    impl DownloadHandler {
        fn can_download(&self, _browser: Option<&mut Browser>, _url: Option<&CefString>, _request_method: Option<&CefString>) -> ::std::os::raw::c_int {
            1
        }

        fn on_before_download(
            &self,
            _browser: Option<&mut Browser>,
            _download_item: Option<&mut DownloadItem>,
            suggested_name: Option<&CefString>,
            callback: Option<&mut BeforeDownloadCallback>,
        ) -> ::std::os::raw::c_int {
            let Some(cb) = callback else { return 0 };
            let folder = self.h.0.allow.read().map(|s| s.download_folder()).unwrap_or_else(|_| PathBuf::from("."));
            let _ = std::fs::create_dir_all(&folder);
            let name = suggested_name.map(|n| n.to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| "download".into());
            let name: String = name.chars().map(|c| if c == '/' || c == '\0' { '_' } else { c }).collect();
            let base = Path::new(&name);
            let stem = base.file_stem().and_then(|s| s.to_str()).unwrap_or("download").to_string();
            let ext = base.extension().and_then(|s| s.to_str()).map(|e| format!(".{e}")).unwrap_or_default();
            let mut target = folder.join(&name);
            let mut n = 1;
            while target.exists() {
                target = folder.join(format!("{stem} ({n}){ext}"));
                n += 1;
            }
            cb.cont(Some(&CefString::from(target.to_string_lossy().as_ref())), 0);
            1
        }

        fn on_download_updated(&self, _browser: Option<&mut Browser>, download_item: Option<&mut DownloadItem>, _callback: Option<&mut DownloadItemCallback>) {
            let Some(item) = download_item else { return };
            if item.is_complete() == 1 {
                let path = CefString::from(&item.full_path()).to_string();
                (self.h.0.sink)(PageEvent::Download(Some(PathBuf::from(path)), true));
            } else if item.is_canceled() == 1 {
                (self.h.0.sink)(PageEvent::Download(None, false));
            }
        }
    }
}

wrap_dialog_handler! {
    struct ZdDialog {
        h: Handle,
    }

    impl DialogHandler {
        fn on_file_dialog(
            &self,
            _browser: Option<&mut Browser>,
            mode: FileDialogMode,
            title: Option<&CefString>,
            default_file_path: Option<&CefString>,
            _accept_filters: Option<&mut CefStringList>,
            _accept_extensions: Option<&mut CefStringList>,
            _accept_descriptions: Option<&mut CefStringList>,
            callback: Option<&mut FileDialogCallback>,
        ) -> ::std::os::raw::c_int {
            let Some(cb) = callback else { return 0 };
            let cb = cb.clone();
            let action = match mode {
                FileDialogMode::SAVE => gtk::FileChooserAction::Save,
                FileDialogMode::OPEN_FOLDER => gtk::FileChooserAction::SelectFolder,
                _ => gtk::FileChooserAction::Open,
            };
            let parent = self.h.0.area.toplevel().and_then(|t| t.downcast::<gtk::Window>().ok());
            let title = title.map(|t| t.to_string()).filter(|t| !t.is_empty()).unwrap_or_else(|| "Choose a file".into());
            let dialog = gtk::FileChooserNative::new(Some(&title), parent.as_ref(), action, None, None);
            dialog.set_select_multiple(mode == FileDialogMode::OPEN_MULTIPLE);
            if let Some(d) = default_file_path.map(|d| d.to_string()).filter(|d| !d.is_empty())
                && action == gtk::FileChooserAction::Save {
                    dialog.set_current_name(Path::new(&d).file_name().and_then(|n| n.to_str()).unwrap_or(&d));
                }
            dialog.connect_response(move |d, response| {
                if response == gtk::ResponseType::Accept {
                    let mut list = CefStringList::new();
                    for f in d.filenames() {
                        list.append(&f.to_string_lossy());
                    }
                    cb.cont(Some(&mut list));
                } else {
                    cb.cancel();
                }
            });
            dialog.show();
            // Keep the dialog alive until it answers.
            let keep = dialog.clone();
            dialog.connect_response(move |_, _| {
                let _ = &keep;
            });
            1
        }
    }
}

wrap_context_menu_handler! {
    struct ZdMenu {
        h: Handle,
    }

    impl ContextMenuHandler {
        // Right-click: a small GTK menu with what fits where you clicked (the page draws no menu of its own here).
        fn run_context_menu(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            params: Option<&mut ContextMenuParams>,
            _model: Option<&mut MenuModel>,
            callback: Option<&mut RunContextMenuCallback>,
        ) -> ::std::os::raw::c_int {
            if let Some(cb) = callback {
                cb.cancel();
            }
            let (Some(frame), Some(params)) = (frame, params) else { return 1 };
            let frame = frame.clone();
            let link = CefString::from(&params.link_url()).to_string();
            let selection = CefString::from(&params.selection_text()).to_string();
            let editable = params.is_editable() == 1;
            let menu = gtk::Menu::new();
            let add = |label: &str, f: Box<dyn Fn()>| {
                let item = gtk::MenuItem::with_label(label);
                item.connect_activate(move |_| f());
                menu.append(&item);
            };
            if !link.is_empty() {
                let l = link.clone();
                add("Open link in browser", Box::new(move || crate::config::open_external(&l)));
                let l = link.clone();
                add("Copy link", Box::new(move || gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD).set_text(&l)));
            }
            let _ = &frame;
            let cmd = |what: &'static str| {
                let w = StdRc::downgrade(&self.h.0);
                Box::new(move || {
                    if let Some(s) = w.upgrade() {
                        edit(&s, what);
                    }
                }) as Box<dyn Fn()>
            };
            if editable {
                add("Cut", cmd("cut"));
            }
            if editable || !selection.is_empty() {
                add("Copy", cmd("copy"));
            }
            if editable {
                add("Paste", cmd("paste"));
                add("Undo", cmd("undo"));
            }
            add("Select all", cmd("selectall"));
            if menu.children().is_empty() {
                return 1;
            }
            if let Some(top) = self.h.0.area.toplevel() {
                menu.set_attach_widget(Some(&top));
            }
            menu.show_all();
            menu.popup_at_pointer(None);
            1
        }
    }
}
