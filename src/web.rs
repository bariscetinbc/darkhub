// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 DarkHub contributors
//! One account's WhatsApp Web window: its own browser profile, the darker styles,
//! notifications, downloads, permissions and custom CSS/JavaScript.
//! Runs as its own process (`darkhub --webview <id>`), started by the main window.

use crate::config::{self, Settings};
#[cfg(not(target_os = "linux"))]
use crate::config::{AccountStatus, DownloadBehavior};
use crate::theme;
#[cfg(not(target_os = "linux"))]
use std::path::PathBuf;
#[cfg(not(target_os = "linux"))]
use std::time::{Duration, Instant};
#[cfg(not(target_os = "linux"))]
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::WindowBuilder,
};
#[cfg(not(target_os = "linux"))]
use wry::{PermissionKind, PermissionResponse, WebContext, WebViewBuilder};

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) const WHATSAPP: &str = "https://web.whatsapp.com/";

#[cfg(not(target_os = "linux"))]
enum UserEvent {
    Notify { title: String, body: String },
    Title(String),
    DownloadDone(Option<PathBuf>, bool),
}

/// Replaces the page's Notification API with one that hands notifications to the
/// desktop, and forces WhatsApp's own dark theme before it loads.
pub(crate) fn bridge_script(dark: bool, darken: bool, css: &str, webrtc: bool, remap: &serde_json::Value, identity: &serde_json::Value, device_name: &str, login_re: &str, login_sel: &str) -> String {
    let login_re = serde_json::to_string(login_re).unwrap_or_default();
    let login_sel = serde_json::to_string(login_sel).unwrap_or_default();
    let device_name = serde_json::to_string(device_name).unwrap_or_else(|_| "\"\"".into());
    let theme = if dark { "dark" } else { "light" };
    let css_json = serde_json::to_string(css).unwrap_or_else(|_| "\"\"".into());
    format!(
        r##"
(function() {{
  try {{
    localStorage.setItem("theme", JSON.stringify("{theme}"));
    localStorage.setItem("system-theme-mode", JSON.stringify(false));
  }} catch (e) {{}}
  // ---- Storage: Chrome always has navigator.storage; this engine lacks it. Sites that think
  // they're in Chrome check it to decide whether their saved data (the login) will be kept.
  try {{
    if (!navigator.storage) {{
      const storage = {{
        estimate: () => Promise.resolve({{ quota: 20 * 1024 * 1024 * 1024, usage: 0, usageDetails: {{}} }}),
        persisted: () => Promise.resolve(true),
        persist: () => Promise.resolve(true),
      }};
      Object.defineProperty(Navigator.prototype, "storage", {{ get: () => storage, configurable: true }});
    }}
  }} catch (e) {{}}

  // ---- Browser identity: look like the chosen browser all the way through, not just its name.
  (function(id) {{
    if (!id) return;
    const def = (obj, name, value) => {{ try {{ Object.defineProperty(obj, name, {{ get: () => value, configurable: true }}); }} catch (e) {{}} }};
    def(Navigator.prototype, "vendor", id.vendor);
    def(Navigator.prototype, "platform", id.platform);
    def(Navigator.prototype, "userAgentData", {{
      brands: id.brands, mobile: false, platform: id.uaPlatform,
      getHighEntropyValues: () => Promise.resolve({{ brands: id.brands, mobile: false, platform: id.uaPlatform,
        platformVersion: id.uaPlatform === "Windows" ? "15.0.0" : "", architecture: "x86", bitness: "64",
        fullVersionList: id.brands, uaFullVersion: id.version }}),
      toJSON() {{ return {{ brands: id.brands, mobile: false, platform: id.uaPlatform }}; }}
    }});
    if (!window.chrome) window.chrome = {{ runtime: {{}}, app: {{ isInstalled: false }}, csi: function() {{}}, loadTimes: function() {{}} }};
  }})({identity});

  // ---- Darker chats: WhatsApp names its colours automatically, so find its dark
  // background colours by brightness and swap them for this theme's (AMOLED: pure black).
  function zdParse(v) {{
    v = (v || "").trim(); let m;
    if ((m = /^#([0-9a-f]{{3}}|[0-9a-f]{{6}})$/i.exec(v))) {{
      let h = m[1]; if (h.length === 3) h = h.split("").map(c => c + c).join("");
      return [parseInt(h.slice(0, 2), 16), parseInt(h.slice(2, 4), 16), parseInt(h.slice(4, 6), 16), 1];
    }}
    if ((m = /^rgba?\(\s*(\d+)[\s,]+(\d+)[\s,]+(\d+)(?:[\s,\/]+([\d.]+%?))?\s*\)$/i.exec(v)))
      return [+m[1], +m[2], +m[3], m[4] === undefined ? 1 : (m[4].endsWith("%") ? parseFloat(m[4]) / 100 : +m[4])];
    return null;
  }}
  function zdMap(c, R) {{
    const [r, g, b, a] = c; if (a < 0.99) return null;
    const mx = Math.max(r, g, b), mn = Math.min(r, g, b);
    if (R.out && g > r + 40 && b < g && mx >= 55 && mx <= 125) return R.out;
    if (mx - mn > 26) return null;
    if (mx <= 26) return R.t1; if (mx <= 46) return R.t2; if (mx <= 66) return R.t3;
    return null;
  }}
  const zdSheets = new Map();
  function zdScanSheet(sh, R) {{
    let rules; try {{ rules = sh.cssRules; }} catch (e) {{ return ""; }}
    const out = [];
    const walk = (rs, open, close) => {{
      for (const r of rs) {{
        if (r.media && r.cssRules) {{ walk(r.cssRules, open + "@media " + r.media.mediaText + "{{", "}}" + close); continue; }}
        if (!r.style || !r.selectorText || r.selectorText.indexOf("::") >= 0) continue;
        let vars = "";
        for (let i = 0; i < r.style.length; i++) {{
          const p = r.style[i];
          if (p.charCodeAt(0) === 45 && p.charCodeAt(1) === 45) {{
            const c = zdParse(r.style.getPropertyValue(p)); const m = c && zdMap(c, R);
            if (m) vars += p + ":" + m + " !important;";
          }}
        }}
        if (vars) out.push(open + ":is(" + r.selectorText + "){{" + vars + "}}" + close);
        const bg = r.style.getPropertyValue("background-color");
        if (bg) {{ const c = zdParse(bg); const m = c && zdMap(c, R); if (m) out.push(open + "html :is(" + r.selectorText + "){{background-color:" + m + "}}" + close); }}
      }}
    }};
    walk(rules, "", "");
    return out.join("\n");
  }}
  function zdRemap(force) {{
    const z = window.__zd, R = z.dark && z.darken ? z.remap : null;
    let el = document.getElementById("darkhub-remap");
    if (!R) {{ if (el) el.textContent = ""; zdSheets.clear(); return; }}
    if (!document.head) return;
    let changed = !!force;
    if (force) zdSheets.clear();
    const live = new Set();
    for (const sh of Array.from(document.styleSheets)) {{
      const owner = sh.ownerNode;
      if (owner && owner.id && owner.id.indexOf("darkhub") === 0) continue;
      live.add(sh);
      let n = 0; try {{ n = sh.cssRules.length; }} catch (e) {{ continue; }}
      const prev = zdSheets.get(sh);
      if (!prev || prev.n !== n) {{ zdSheets.set(sh, {{ n, css: zdScanSheet(sh, R) }}); changed = true; }}
    }}
    for (const k of Array.from(zdSheets.keys())) if (!live.has(k)) {{ zdSheets.delete(k); changed = true; }}
    if (!changed) return;
    if (!el) {{ el = document.createElement("style"); el.id = "darkhub-remap"; }}
    if (el.parentNode !== document.head || el !== document.head.lastElementChild) document.head.appendChild(el);
    el.textContent = Array.from(zdSheets.values()).map(x => x.css).join("\n");
  }}
  setInterval(function() {{ try {{ zdRemap(false); }} catch (e) {{}} }}, 1500);
  window.__zd = {{ dark: {dark}, darken: {darken}, css: {css_json}, remap: {remap} }};
  function addStyle() {{
    const z = window.__zd;
    if (!document.documentElement) return;
    const want = z.dark && z.darken;
    if (document.documentElement.classList.contains("darkhub-dark") !== want)
      document.documentElement.classList.toggle("darkhub-dark", want);
    let s = document.getElementById("darkhub-style");
    if (!s) {{
      s = document.createElement("style");
      s.id = "darkhub-style";
      (document.head || document.documentElement).appendChild(s);
    }}
    // Compare by reference: reading textContent back on every page change is slow.
    if (s.__zdCss !== z.css) {{ s.textContent = z.css; s.__zdCss = z.css; }}
    if (!window.__zdCheck && window.top === window) {{
      window.__zdCheck = setTimeout(function() {{
        window.__zdCheck = null;
        const wa = location.host === "web.whatsapp.com";
        const logged = !!document.querySelector("#side, #pane-side");
        const landing = wa && !logged && !!document.querySelector("canvas");
        document.documentElement.classList.toggle("zd-landing", landing);
        // Each service says how its login page looks: an address pattern and/or a page element.
        const where = location.host + location.pathname + location.hash;
        let needs = landing;
        if (!wa) {{
          needs = false;
          try {{ if ({login_re}) needs = new RegExp({login_re}, "i").test(where); }} catch (e) {{}}
          try {{ if (!needs && {login_sel}) needs = !!document.querySelector({login_sel}); }} catch (e) {{}}
        }}
        if (needs !== window.__zdNeeds) {{ window.__zdNeeds = needs; post({{ t: "login", needed: needs }}); }}
        try {{ zdRemap(false); }} catch (e) {{}}
      }}, 250);
    }}
  }}
  window.__zdApply = function(z) {{
    const force = JSON.stringify(z.remap) !== JSON.stringify(window.__zd.remap) || z.dark !== window.__zd.dark || z.darken !== window.__zd.darken;
    window.__zd = z;
    try {{ zdRemap(force); }} catch (e) {{}}
    try {{
      localStorage.setItem("theme", JSON.stringify(z.dark ? "dark" : "light"));
      localStorage.setItem("system-theme-mode", JSON.stringify(false));
    }} catch (e) {{}}
    addStyle();
  }};
  addStyle();
  document.addEventListener("DOMContentLoaded", addStyle);
  new MutationObserver(addStyle).observe(document, {{ childList: true, subtree: true }});

  function post(msg) {{ try {{ window.ipc.postMessage(JSON.stringify(msg)); }} catch (e) {{}} }}
  // Desktop notifications: clicking one calls the page's own handler, which opens that chat.
  const zdNotes = new Map(); let zdNoteId = 0;
  class ZapNotification extends EventTarget {{
    constructor(title, options) {{
      super();
      options = options || {{}};
      this.title = title; this.body = options.body || ""; this.tag = options.tag || ""; this.data = options.data;
      this.icon = options.icon || ""; this.onclick = null; this.onclose = null; this.onshow = null; this.onerror = null;
      const nid = ++zdNoteId; this.__nid = nid; zdNotes.set(nid, this);
      if (zdNotes.size > 50) zdNotes.delete(zdNotes.keys().next().value);
      post({{ t: "notify", nid: nid, title: String(title || ""), body: String(this.body) }});
    }}
    close() {{ zdNotes.delete(this.__nid); }}
    static get permission() {{ return "granted"; }}
    static requestPermission(cb) {{ if (cb) cb("granted"); return Promise.resolve("granted"); }}
  }}
  window.__zdNotifyClick = function(nid) {{
    const n = zdNotes.get(nid); if (!n) return;
    const ev = new Event("click");
    try {{ window.focus(); }} catch (e) {{}}
    try {{ if (typeof n.onclick === "function") n.onclick.call(n, ev); n.dispatchEvent(ev); }} catch (e) {{}}
    zdNotes.delete(nid);
  }};

  // Name shown on the phone under Linked devices: the app's name instead of the operating system.
  (function(deviceName) {{
    if (!deviceName || location.host !== "web.whatsapp.com" || window.top !== window) return;
    const started = Date.now();
    const t = setInterval(function() {{
      if (Date.now() - started > 120000) {{ clearInterval(t); return; }}
      if (typeof window.require !== "function") return;
      let p;
      try {{ p = window.require("WAWebUA").UA.parser; }} catch (e) {{ return; }}
      clearInterval(t);
      if (!p || p.__zdNamed) return;
      p.__zdNamed = true;
      const gr = p.getResult.bind(p), go = p.getOS.bind(p);
      p.getResult = function() {{ const r = gr(); r.os = Object.assign({{}}, r.os, {{ name: deviceName }}); return r; }};
      p.getOS = function() {{ return Object.assign({{}}, go(), {{ name: deviceName }}); }};
    }}, 15);
  }})({device_name});

  document.addEventListener("keydown", function(e) {{
    if (e.ctrlKey && !e.altKey && !e.shiftKey && (/^[1-9]$/.test(e.key) || e.key === "," || e.key === "l")) {{
      e.preventDefault(); e.stopPropagation(); post({{ t: "key", k: e.key }});
    }}
  }}, true);
  try {{ Object.defineProperty(window, "Notification", {{ value: ZapNotification, writable: true }}); }} catch (e) {{}}
  // Some sites (Google Messages) notify through their service worker; route those to the desktop too.
  try {{
    if (window.ServiceWorkerRegistration)
      ServiceWorkerRegistration.prototype.showNotification = function(title, options) {{ new ZapNotification(title, options); return Promise.resolve(); }};
  }} catch (e) {{}}

  // Teams: the Linux browser engine has no calling engine (WebRTC), so Teams shows "You can't receive
  // or make calls right now… restarting the app" again and again. Close that box and say why once,
  // with a way to take a call in the web browser.
  if (/(^|\.)(teams\.microsoft\.com|teams\.live\.com|teams\.cloud\.microsoft|microsoftonline\.com)$/.test(location.hostname)) {{
    const NOTE_KEY = "darkhub-calls-note";
    const explain = () => {{
      if (sessionStorage.getItem(NOTE_KEY) || document.getElementById("zd-calls-note")) return;
      sessionStorage.setItem(NOTE_KEY, "1");
      const n = document.createElement("div");
      n.id = "zd-calls-note";
      n.setAttribute("role", "status");
      n.style.cssText = "position:fixed;left:50%;bottom:22px;transform:translateX(-50%);z-index:2147483647;max-width:560px;" +
        "background:#1f1f1f;color:#f0f0f0;border:1px solid #444;border-radius:10px;padding:14px 16px;font:14px/1.45 'Segoe UI',sans-serif;" +
        "box-shadow:0 8px 28px rgba(0,0,0,.5);display:flex;gap:12px;align-items:center";
      const t = document.createElement("div");
      t.style.flex = "1";
      t.textContent = "This account uses the system's browser engine, which has no calling support. Chats work as usual. " +
        "For calls, choose \u201cEngine: Chromium\u201d for it in Settings \u2192 Accounts (it stays in this window).";
      const open = document.createElement("a");
      open.textContent = "Open in browser";
      open.href = location.hostname.endsWith("live.com") ? "https://teams.live.com/" : "https://teams.cloud.microsoft/";
      open.target = "_blank"; open.rel = "noopener";
      open.style.cssText = "color:#fff;background:#5b5fc7;border-radius:6px;padding:7px 12px;text-decoration:none;font-weight:600;white-space:nowrap";
      const close = document.createElement("button");
      close.textContent = "✕"; close.title = "Close";
      close.style.cssText = "background:none;border:none;color:#bbb;font-size:16px;cursor:pointer";
      close.onclick = () => n.remove();
      n.append(t, open, close);
      (document.body || document.documentElement).appendChild(n);
    }};
    const CALLS = /can.t receive or make calls right now/i;
    const sweep = () => {{
      for (const d of document.querySelectorAll('[role="dialog"],[role="alertdialog"]')) {{
        if (!CALLS.test(d.textContent || "")) continue;
        const cancel = [...d.querySelectorAll("button")].find((b) => /^(cancel|close|dismiss)$/i.test((b.textContent || b.getAttribute("aria-label") || "").trim()))
          || d.querySelector('button[aria-label*="lose" i]');
        if (cancel) cancel.click(); else d.remove();
        explain();
      }}
    }};
    let queued = false;
    const watch = () => new MutationObserver(() => {{
      if (queued) return;
      queued = true;
      setTimeout(() => {{ queued = false; sweep(); }}, 300);
    }}).observe(document.documentElement, {{ childList: true, subtree: true }});
    if (document.documentElement) watch(); else document.addEventListener("DOMContentLoaded", watch);
  }}

  if ({webrtc}) {{
    try {{
      const Orig = window.RTCPeerConnection;
      if (Orig) window.RTCPeerConnection = function(cfg, extra) {{
        cfg = cfg || {{}}; cfg.iceTransportPolicy = "relay"; return new Orig(cfg, extra);
      }};
    }} catch (e) {{}}
  }}
}})();
"##
    )
}

pub(crate) fn custom_files(settings: &Settings, id: u32, kind: &str) -> String {
    let mut out = String::new();
    let mut files = config::list_custom(kind, None);
    if let Some(acc) = settings.account(id)
        && acc.custom_mode == "extend" {
            files.extend(config::list_custom(kind, Some(id)));
        }
    for f in files {
        if let Ok(t) = std::fs::read_to_string(&f) {
            out.push_str(&format!("\n/* {} */\n", f.display()));
            out.push_str(&t);
        }
    }
    out
}

pub(crate) fn unread_from_title(title: &str) -> u32 {
    // "(3) WhatsApp", "(2) Chat | Microsoft Teams", "Messages (4)": the first number in brackets.
    let normal = title.replace('[', "(").replace(']', ")");
    let mut rest = normal.as_str();
    while let Some(start) = rest.find('(') {
        let after = &rest[start + 1..];
        if let Some(end) = after.find(')') {
            if let Ok(n) = after[..end].trim().trim_end_matches('+').parse::<u32>() {
                return n;
            }
            rest = &after[end + 1..];
        } else {
            break;
        }
    }
    0
}

/// `sound`: the account's sound ("" default, "none" silent). `actions`: extra buttons (id, label).
pub(crate) fn notify(settings: &Settings, account_name: &str, title: &str, body: &str, sound: &str, actions: &[(&str, &str)]) -> Option<notify_rust::NotificationHandle> {
    // Off, or inside "Do not disturb" quiet hours.
    if !settings.notifications || settings.quiet_now() {
        return None;
    }
    let summary = if settings.notify_name && !title.is_empty() {
        title.to_string()
    } else {
        format!("{account_name}: new message")
    };
    let body = if settings.notify_preview { body.to_string() } else { "New message".into() };
    // Linux desktops read a notification's text as simple HTML: a message must not be able to draw
    // links or pictures in it.
    #[cfg(all(unix, not(target_os = "macos")))]
    let body = body.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let mut n = notify_rust::Notification::new();
    n.appname(config::APP_NAME).summary(&summary).body(&body).icon(&crate::appicon::file());
    if settings.notify_sound && sound != "none" {
        n.sound_name(if sound.is_empty() { "message-new-instant" } else { sound });
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        n.action("default", "Open");
        for (id, label) in actions {
            n.action(id, label);
        }
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    let _ = actions;
    n.show().ok()
}

pub(crate) fn apply_proxy(settings: &Settings) {
    if !settings.proxy_enabled || settings.proxy_host.trim().is_empty() {
        return;
    }
    let scheme = match settings.proxy_type.as_str() {
        "SOCKS5" => "socks5",
        _ => "http",
    };
    let auth = if settings.proxy_user.is_empty() {
        String::new()
    } else {
        format!("{}:{}@", settings.proxy_user, settings.proxy_password)
    };
    let url = format!("{scheme}://{auth}{}:{}", settings.proxy_host.trim(), settings.proxy_port.trim());
    // SAFETY: called once, before any other thread or the browser engine starts.
    unsafe {
        for k in ["http_proxy", "https_proxy", "all_proxy", "HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"] {
            std::env::set_var(k, &url);
        }
        std::env::set_var("GIO_USE_PROXY_RESOLVER", "environment");
    }
}

/// One account's WhatsApp window (Windows and macOS; Linux keeps every account in one window).
#[cfg(not(target_os = "linux"))]
pub fn run(id: u32) -> Result<(), Box<dyn std::error::Error>> {
    let settings = Settings::load();
    let account = settings.account(id).cloned().ok_or("no such account")?;
    apply_proxy(&settings);
    if !settings.hardware_acceleration {
        // SAFETY: set before the browser engine starts.
        unsafe { std::env::set_var("WEBKIT_DISABLE_COMPOSITING_MODE", "1") };
    }

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    // Colours for the page come from the same palette as the main window.
    let dark = !matches!(settings.theme, config::ThemeChoice::Light);
    let pal = match settings.theme {
        config::ThemeChoice::Dark => theme_palette_static(config::ThemeChoice::Dark, settings.accent),
        config::ThemeChoice::Amoled => theme_palette_static(config::ThemeChoice::Amoled, settings.accent),
        config::ThemeChoice::AmoledGlass => theme_palette_static(config::ThemeChoice::AmoledGlass, settings.accent),
        config::ThemeChoice::LiquidGlass => theme_palette_static(config::ThemeChoice::LiquidGlass, settings.accent),
        _ => theme_palette_static(config::ThemeChoice::Midnight, settings.accent),
    };
    let mut css = String::new();
    if dark && settings.darken_whatsapp {
        css.push_str(&theme::whatsapp_css(&pal));
    }
    if settings.custom_css {
        css.push_str(&custom_files(&settings, id, "css"));
    }

    let window = WindowBuilder::new()
        .with_window_icon(crate::appicon::window_icon())
        .with_title(format!("{} — {}", account.name, config::APP_NAME))
        .with_inner_size(LogicalSize::new(1180.0, 800.0))
        .with_min_inner_size(LogicalSize::new(520.0, 480.0))
        .build(&event_loop)?;

    let profile = config::account_dir(id).join("profile");
    let _ = std::fs::create_dir_all(&profile);
    let mut context = WebContext::new(Some(profile));

    let p_ipc = proxy.clone();
    let p_title = proxy.clone();
    let p_dl = proxy.clone();
    let dl_settings = settings.clone();
    let perm = settings.clone();
    let bg = pal.window;

    let svc = account.svc();
    let home = account.home_url();
    let ua = settings.user_agent_for(&account);
    let device_name = if account.is_whatsapp() { settings.device_name.clone() } else { String::new() };
    let mut builder = WebViewBuilder::new_with_web_context(&mut context).with_url(home);
    if !ua.is_empty() {
        builder = builder.with_user_agent(ua);
    }
    let builder = builder
        .with_background_color((bg.r(), bg.g(), bg.b(), 255))
        .with_initialization_script(bridge_script(dark, settings.darken_whatsapp, &css, settings.webrtc_protection, &theme::remap_json(&pal, &settings), &config::identity_json(&account.user_agent), &device_name, svc.login_re, svc.login_sel))
        .with_clipboard(settings.allow_clipboard)
        .with_devtools(cfg!(debug_assertions))
        .with_ipc_handler(move |req| {
            let body = req.body();
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
                if v["t"] == "notify" {
                    let _ = p_ipc.send_event(UserEvent::Notify {
                        title: v["title"].as_str().unwrap_or("").to_string(),
                        body: v["body"].as_str().unwrap_or("").to_string(),
                    });
                }
            }
        })
        .with_document_title_changed_handler(move |t| {
            let _ = p_title.send_event(UserEvent::Title(t));
        })
        .with_permission_handler(move |kind| {
            let allow = match kind {
                PermissionKind::Microphone => perm.allow_microphone,
                PermissionKind::Camera => perm.allow_camera,
                PermissionKind::Geolocation => perm.allow_location,
                PermissionKind::DisplayCapture => perm.allow_screen,
                PermissionKind::ClipboardRead => perm.allow_clipboard,
                PermissionKind::Notifications => true,
                _ => false,
            };
            if allow { PermissionResponse::Allow } else { PermissionResponse::Default }
        })
        .with_new_window_req_handler(move |url, _features| {
            // Sign-in pop-ups stay in the app; links in chats open in the person's own browser.
            if svc.sign_in.iter().any(|p| url.starts_with(p)) {
                return wry::NewWindowResponse::Allow;
            }
            if url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:") || url.starts_with("tel:") {
                config::open_external(&url);
            }
            wry::NewWindowResponse::Deny
        })
        // Also sees hidden helper frames, so it never opens the browser itself.
        .with_navigation_handler(|url| {
            url.starts_with("https://") || url.starts_with("about:") || url.starts_with("blob:") || url.starts_with("data:")
        })
        .with_download_started_handler(move |_url, path| {
            let folder = dl_settings.download_folder();
            let _ = std::fs::create_dir_all(&folder);
            let name = path
                .file_name()
                .map(|n| n.to_owned())
                .unwrap_or_else(|| std::ffi::OsString::from("download"));
            if dl_settings.download_behavior == DownloadBehavior::SaveToFolder || path.as_os_str().is_empty() {
                let mut target = folder.join(&name);
                let mut n = 1;
                while target.exists() {
                    let stem = std::path::Path::new(&name).file_stem().and_then(|s| s.to_str()).unwrap_or("download").to_string();
                    let ext = std::path::Path::new(&name).extension().and_then(|s| s.to_str()).map(|e| format!(".{e}")).unwrap_or_default();
                    target = folder.join(format!("{stem} ({n}){ext}"));
                    n += 1;
                }
                *path = target;
            }
            true
        })
        .with_download_completed_handler(move |_url, path, ok| {
            let _ = p_dl.send_event(UserEvent::DownloadDone(path, ok));
        });

    #[cfg(target_os = "linux")]
    let webview = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        let vbox = window.default_vbox().ok_or("no window box")?;
        builder.build_gtk(vbox)?
    };
    #[cfg(not(target_os = "linux"))]
    let webview = builder.build(&window)?;

    #[cfg(target_os = "linux")]
    {
        use webkit2gtk::{WebContextExt, WebViewExt};
        use wry::WebViewExtUnix;
        if let Some(ctx) = webview.webview().context() {
            ctx.set_spell_checking_enabled(settings.spellcheck);
            let langs: Vec<&str> = settings.spell_languages.iter().map(|s| s.as_str()).collect();
            ctx.set_spell_checking_languages(&langs);
        }
    }

    // Custom JavaScript runs after the page has loaded.
    let custom_js = if settings.custom_js { custom_files(&settings, id, "js") } else { String::new() };
    let mut js_pending = !custom_js.trim().is_empty();
    let started = Instant::now();

    let mut status = AccountStatus { pid: std::process::id(), updated: config::now_secs(), ..Default::default() };
    status.save(id);
    let _ = std::fs::remove_file(config::command_path(id));
    let name = account.name.clone();

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(600));
        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                status.pid = 0;
                status.updated = config::now_secs();
                status.save(id);
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::Notify { title, body }) => {
                if account.notifications {
                    let sound = settings.account(id).map(|a| a.sound.clone()).unwrap_or_default();
                    let _ = notify(&settings, &name, &title, &body, &sound, &[]);
                }
            }
            Event::UserEvent(UserEvent::Title(t)) => {
                status.unread = unread_from_title(&t);
                status.title = t;
                status.updated = config::now_secs();
                status.save(id);
                let label = if status.unread > 0 {
                    format!("({}) {} — {}", status.unread, name, config::APP_NAME)
                } else {
                    format!("{} — {}", name, config::APP_NAME)
                };
                window.set_title(&label);
            }
            Event::UserEvent(UserEvent::DownloadDone(path, ok)) => {
                if ok {
                    if let Some(p) = path {
                        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                        let is_img = matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif");
                        if (ext == "pdf" && settings.open_pdfs) || (is_img && settings.open_images) {
                            config::open_external(&p.display().to_string());
                        }
                        let _ = notify_rust::Notification::new()
                            .appname(config::APP_NAME)
                            .summary("Download finished")
                            .body(&p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())
                            .icon("folder-download")
                            .show();
                    }
                }
            }
            Event::NewEvents(_) => {
                if js_pending && started.elapsed() > Duration::from_secs(8) {
                    js_pending = false;
                    let _ = webview.evaluate_script(&custom_js);
                }
                // Commands from the main window.
                let cmd_path = config::command_path(id);
                if let Ok(cmd) = std::fs::read_to_string(&cmd_path) {
                    let _ = std::fs::remove_file(&cmd_path);
                    let cmd = cmd.trim();
                    if cmd == "show" {
                        window.set_visible(true);
                        window.set_minimized(false);
                        window.set_focus();
                    } else if cmd == "reload" {
                        let _ = webview.load_url(home);
                    } else if cmd == "quit" {
                        status.pid = 0;
                        status.save(id);
                        *control_flow = ControlFlow::Exit;
                    } else if let Some(url) = cmd.strip_prefix("open ") {
                        if url.starts_with("https://web.whatsapp.com/") {
                            let _ = webview.load_url(url);
                        }
                        window.set_minimized(false);
                        window.set_focus();
                    }
                }
            }
            _ => {}
        }
    });
}

/// The palette for web pages (they have no system theme signal here; Automatic is dark).
pub(crate) fn theme_palette_static(choice: config::ThemeChoice, accent: usize) -> theme::Palette {
    theme::palette(choice, accent, true)
}
