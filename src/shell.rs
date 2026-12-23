// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 DarkHub contributors
//! The main window: a dark account bar on the left and the selected account's
//! WhatsApp Web chats beside it, all in one window. Every turned-on account keeps
//! its chats loaded (its own login and profile), so notifications and unread
//! counts arrive for all of them. Settings open in their own window (`--settings`).

use crate::config::{self, Account, AccountStatus, CloseBehavior, DownloadBehavior, Settings, ThemeChoice};
use crate::theme::{self, Palette, AVATARS};
use crate::chromium;
use crate::pages::{account_favorites, escape, hex, hub_page, merge_favorites, native_html, native_vars};
use crate::native;
use crate::tray::{SharedTray, Tray, TrayAction, Waker};
use crate::web;
use gtk::cairo;
use gtk::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant, SystemTime};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    platform::unix::WindowExtUnix,
    window::{Window, WindowBuilder},
};
use wry::{PermissionKind, PermissionResponse, WebContext, WebView, WebViewBuilder, WebViewBuilderExtUnix, WebViewExtUnix};

const RAIL_W: i32 = 72;
/// Width of the unified chat list (Settings → Appearance → Unified chat): 30% of the space beside
/// the account bar, between these two, so the open chat keeps room in a small window.
const UNIFIED_W: i32 = 360;
const UNIFIED_MIN_W: i32 = 260;
/// The smallest window: with the unified list, room for the bar, the list and a readable chat.
const MIN_W: f64 = 560.0;
const MIN_W_UNIFIED: f64 = 720.0;
const MIN_H: f64 = 460.0;

/// The unified list's width for a window row this wide (the account bar's width taken off).
fn unified_width(row_w: i32, rail_w: i32) -> i32 {
    (((row_w - rail_w) as f64 * 0.3).round() as i32).clamp(UNIFIED_MIN_W, UNIFIED_W)
}

enum Ev {
    Notify { id: u32, nid: u64, title: String, body: String, sound: String },
    NotifyClick { id: u32, nid: u64 },
    PageLoaded(u32),
    Title { id: u32, title: String },
    DownloadDone(Option<PathBuf>, bool),
    Rail(String),
    Key(String),
    Settings(String),
    Menu(u32, String),
    Login { id: u32, needed: bool },
    /// JavaScript for a native WhatsApp account's page.
    NativeJs(u32, String),
    Unread { id: u32, count: u32 },
    Quit,
    Restart,
    Wake,
}

struct AccountView {
    // Field order matters: the page is dropped before its browser profile.
    webview: Page,
    /// A native WhatsApp account's connection.
    native: Option<native::Session>,
    /// Native page finished loading its HTML/JS and sent "ready".
    ready: bool,
    _context: Option<Box<WebContext>>,
    container: gtk::Box,
    status: AccountStatus,
    custom_js: String,
    js_due: Option<Instant>,
}

/// An account's page: the built-in engine (WebKitGTK) or, for calls, Chromium.
enum Page {
    Web(WebView),
    Chromium(chromium::View),
}

impl Page {
    fn evaluate_script(&self, js: &str) -> Result<(), ()> {
        match self {
            Page::Web(w) => w.evaluate_script(js).map_err(|_| ()),
            Page::Chromium(c) => {
                c.run_script(js);
                Ok(())
            }
        }
    }
    fn reload(&self) -> Result<(), ()> {
        match self {
            Page::Web(w) => w.reload().map_err(|_| ()),
            Page::Chromium(c) => {
                c.reload();
                Ok(())
            }
        }
    }
    fn load_url(&self, url: &str) -> Result<(), ()> {
        match self {
            Page::Web(w) => w.load_url(url).map_err(|_| ()),
            Page::Chromium(c) => {
                c.load_url(url);
                Ok(())
            }
        }
    }
    fn load_html(&self, html: &str) -> Result<(), ()> {
        match self {
            Page::Web(w) => w.load_html(html).map_err(|_| ()),
            Page::Chromium(_) => Ok(()),
        }
    }
    fn zoom(&self, z: f64) -> Result<(), ()> {
        match self {
            Page::Web(w) => w.zoom(z).map_err(|_| ()),
            Page::Chromium(c) => {
                c.zoom(z);
                Ok(())
            }
        }
    }
    fn set_background_color(&self, c: (u8, u8, u8, u8)) -> Result<(), ()> {
        match self {
            Page::Web(w) => w.set_background_color(c).map_err(|_| ()),
            Page::Chromium(_) => Ok(()),
        }
    }
    /// The WebKitGTK view, for engine-specific work (profile data, settings, pictures).
    fn webkit(&self) -> Option<webkit2gtk::WebView> {
        match self {
            Page::Web(w) => Some(w.webview()),
            Page::Chromium(_) => None,
        }
    }
}

fn initial(name: &str) -> String {
    name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into())
}

fn palette_for(s: &Settings) -> Palette {
    // The browser side has no system-theme signal here; Automatic uses Midnight.
    let choice = match s.theme {
        ThemeChoice::Automatic => ThemeChoice::Midnight,
        c => c,
    };
    web::theme_palette_static(choice, s.accent)
}

/// The account bar, drawn as a small local page so it sits right beside WhatsApp.
fn rail_html(state: &str) -> String {
    format!(
        r##"<!doctype html><html><head><meta charset="utf-8"><style>
:root {{ --win:#05090c; --panel:#090f13; --surface:#131c21; --hover:#1a252c; --active:#22303a;
  --text:#e4e9ec; --dim:#6c7a82; --accent:#00a884; --on:#05090c; --outline:#16202a; }}
* {{ box-sizing:border-box; margin:0; padding:0; }}
html,body {{ height:100%; background:var(--win); color:var(--text); overflow:hidden; transition: background-color .3s;
  font-family: Inter, "Noto Sans", Ubuntu, Cantarell, sans-serif; user-select:none; -webkit-user-select:none; }}
body {{ display:flex; flex-direction:column; align-items:center; padding:12px 0 10px; border-right:1px solid var(--outline); }}
body.glass {{ background:radial-gradient(120% 50% at 50% 0%,rgba(68,145,255,.22),transparent 58%),radial-gradient(120% 45% at 50% 100%,rgba(0,210,180,.13),transparent 55%),linear-gradient(180deg,rgba(16,22,36,.92),rgba(8,12,21,.96)); border-right:1px solid rgba(255,255,255,.14); box-shadow:inset -1px 0 0 rgba(255,255,255,.08); }}
body.glass.amoled {{ background:#000000; border-right:1px solid rgba(255,255,255,.12); box-shadow:inset -1px 0 0 rgba(255,255,255,.06); }}
body.glass .btn {{ background:rgba(255,255,255,.05); border:1px solid rgba(255,255,255,.1); backdrop-filter:blur(16px) saturate(170%); -webkit-backdrop-filter:blur(16px) saturate(170%); box-shadow:inset 0 1px 0 rgba(255,255,255,.14); }}
body.glass .btn:hover {{ background:rgba(255,255,255,.12); border-color:rgba(255,255,255,.22); }}
body.glass .btn.on {{ background:color-mix(in srgb,var(--accent) 26%,rgba(30,44,68,.7)); border-color:color-mix(in srgb,var(--accent) 55%,rgba(255,255,255,.25)); box-shadow:inset 0 1px 0 rgba(255,255,255,.28),0 6px 18px rgba(0,0,0,.35); }}
body.glass .acct .ring {{ box-shadow:0 4px 16px rgba(0,0,0,.36),inset 0 1px 0 rgba(255,255,255,.24); }}
body.glass .acct.sel .ring {{ box-shadow:0 0 0 2px color-mix(in srgb,var(--accent) 70%,#fff 30%),0 6px 20px rgba(0,0,0,.42); }}
#accts {{ display:flex; flex-direction:column; align-items:center; gap:10px; width:100%; overflow-y:auto; overflow-x:hidden; flex:1; scrollbar-width:none; padding-top:2px; }}
#accts::-webkit-scrollbar {{ display:none; }}
/* More accounts than fit: the list fades at the edge where more are hidden. */
#accts.below {{ -webkit-mask-image: linear-gradient(#000 calc(100% - 36px), transparent); mask-image: linear-gradient(#000 calc(100% - 36px), transparent); }}
#accts.above {{ -webkit-mask-image: linear-gradient(transparent, #000 36px); mask-image: linear-gradient(transparent, #000 36px); }}
#accts.above.below {{ -webkit-mask-image: linear-gradient(transparent, #000 36px, #000 calc(100% - 36px), transparent); mask-image: linear-gradient(transparent, #000 36px, #000 calc(100% - 36px), transparent); }}
/* Short windows: smaller gaps and buttons, so more accounts fit. */
@media (max-height: 560px) {{
  body {{ padding:8px 0 6px; }}
  #accts {{ gap:6px; }}
  .brand {{ width:28px; height:28px; flex-basis:28px; margin-bottom:4px; }}
  .btn {{ width:40px; height:40px; flex-basis:40px; margin-top:2px; }}
  .btn svg {{ width:20px; height:20px; }}
  .spacer {{ flex-basis:4px; }}
}}
.acct {{ position:relative; width:100%; height:48px; flex:0 0 48px; scroll-margin:40px 0; display:flex; align-items:center; justify-content:center; cursor:pointer;
  animation: enter .35s cubic-bezier(.2,.9,.3,1.2) both; transition: opacity .25s, transform .25s; }}
.acct.leaving {{ opacity:0; transform:translateX(-20px) scale(.7); }}
.acct .ring {{ width:48px; height:48px; border-radius:50%; display:flex; align-items:center; justify-content:center;
  transition: background-color .2s, transform .2s cubic-bezier(.2,.9,.3,1.3); }}
.acct:hover .ring {{ background:var(--hover); transform:scale(1.06); }}
.acct:active .ring {{ transform:scale(.92); }}
.acct.sel .ring {{ background:var(--active); }}
.bar {{ position:absolute; left:0; top:50%; width:4px; height:28px; margin-top:-14px; border-radius:0 3px 3px 0; background:var(--accent);
  transform:scaleY(0); transition: transform .25s cubic-bezier(.2,.9,.3,1.2); }}
.acct.sel .bar {{ transform:scaleY(1); }}
.acct:hover:not(.sel) .bar {{ transform:scaleY(.45); }}
.av {{ width:40px; height:40px; border-radius:50%; display:flex; align-items:center; justify-content:center; font-size:17px; font-weight:600;
  transition: opacity .25s, filter .25s, background-color .25s; }}
.acct.all .av {{ background:var(--surface); color:var(--text); font-size:13px; font-weight:700; letter-spacing:.2px; border:1px solid var(--outline); }}
.acct.all.sel .av {{ background:var(--accent); color:var(--on); border-color:transparent; }}
body.glass .acct.all .av {{ background:rgba(255,255,255,.09); border-color:rgba(255,255,255,.18); }}
body.glass .acct.all.sel .av {{ background:color-mix(in srgb,var(--accent) 82%,#fff 18%); color:var(--on); border-color:rgba(255,255,255,.35); }}
.sep {{ width:28px; height:1px; flex:0 0 1px; background:var(--outline); opacity:.85; margin:2px 0; }}
body.glass .sep {{ background:rgba(255,255,255,.14); }}
.off .av {{ opacity:.35; filter:grayscale(1); }}
.svc {{ position:absolute; top:31px; left:15px; min-width:17px; height:17px; padding:0 2px; letter-spacing:-.3px; border-radius:5px; background:#5b5fc7; color:#fff; font-size:10px; font-weight:800;
  display:none; align-items:center; justify-content:center; border:2px solid var(--win); }}
.marked .svc {{ display:flex; }}
.login .av {{ box-shadow: 0 0 0 2px var(--win), 0 0 0 4px var(--accent); animation: pulse 1.8s ease-in-out infinite; }}
@keyframes pulse {{ 0%,100% {{ box-shadow: 0 0 0 2px var(--win), 0 0 0 4px color-mix(in srgb, var(--accent) 90%, transparent); }}
  50% {{ box-shadow: 0 0 0 2px var(--win), 0 0 0 6px color-mix(in srgb, var(--accent) 25%, transparent); }} }}
.badge {{ position:absolute; top:0; left:42px; min-width:20px; height:20px; padding:0 5px; border-radius:10px; background:var(--accent);
  color:var(--on); font-size:11px; font-weight:700; display:flex; align-items:center; justify-content:center; border:2px solid var(--win);
  transform:scale(0); transition: transform .25s cubic-bezier(.2,.9,.3,1.5); }}
.badge.show {{ transform:scale(1); }}
.badge.pop {{ animation: pop .45s cubic-bezier(.2,.9,.3,1.5); }}
.dot {{ position:absolute; top:34px; left:44px; width:12px; height:12px; border-radius:50%; background:var(--accent); border:2px solid var(--win);
  transform:scale(0); transition: transform .25s cubic-bezier(.2,.9,.3,1.5); }}
.dot.show {{ transform:scale(1); }}
.btn {{ width:44px; height:44px; flex:0 0 44px; border-radius:50%; display:flex; align-items:center; justify-content:center; cursor:pointer; color:var(--dim); margin-top:6px;
  transition: background-color .2s, color .2s, transform .2s cubic-bezier(.2,.9,.3,1.3); }}
.btn:hover {{ background:var(--hover); color:var(--text); transform:scale(1.06); }}
.btn:active {{ transform:scale(.9); }}
.btn.on {{ background:var(--active); color:var(--accent); }}
#gear svg {{ transition: transform .5s cubic-bezier(.2,.9,.3,1.2); }}
#gear.on svg, #gear:hover svg {{ transform: rotate(60deg); }}
#reload.spin svg {{ animation: spin .7s ease-in-out; }}
.add {{ border:1.5px dashed var(--active); animation: enter .35s both; }}
.add:hover {{ border-color:var(--accent); color:var(--accent); }}
.btn svg {{ width:22px; height:22px; stroke:currentColor; fill:none; stroke-width:1.8; stroke-linecap:round; stroke-linejoin:round; }}
/* The app's own red-and-black mark, the same shapes as assets/icon.svg. */
.brand {{ width:34px; height:34px; flex:0 0 34px; margin-bottom:8px; filter:drop-shadow(0 2px 6px rgba(0,0,0,.5)); }}
.brand svg {{ width:100%; height:100%; display:block; }}
.spacer {{ flex:0 0 8px; }}
@keyframes enter {{ from {{ opacity:0; transform:translateX(-14px) scale(.6); }} to {{ opacity:1; transform:none; }} }}
@keyframes pop {{ 0% {{ transform:scale(.4); }} 60% {{ transform:scale(1.25); }} 100% {{ transform:scale(1); }} }}
@keyframes spin {{ to {{ transform: rotate(360deg); }} }}
@media (prefers-reduced-motion: reduce) {{ * {{ animation:none !important; transition:none !important; }} }}
</style></head><body>
<div class="brand" title="DarkHub"><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"><rect x="16" y="16" width="480" height="480" rx="112" fill="#050505" stroke="#222326" stroke-width="8"/><path d="M131 340 L91 421 L187 389 Z" fill="#E11D2A"/><circle cx="256" cy="256" r="126.25" fill="none" stroke="#E11D2A" stroke-width="47.5"/><circle cx="256" cy="256" r="36" fill="#FF4A4A"/></svg></div>
<div id="accts"></div>
<div class="spacer"></div>
<div class="btn" id="inbox" title="Inbox: every chat in one list"><svg viewBox="0 0 24 24"><path d="M4 13h4l2 3h4l2-3h4"/><path d="M5.5 5h13L21 13v6H3v-6z"/></svg></div>
<div class="btn" id="phone" title="Chat with a phone number"><svg viewBox="0 0 24 24"><path d="M5 4h3l1.5 4-2 1.5a11 11 0 0 0 5 5l1.5-2 4 1.5v3a2 2 0 0 1-2 2A16 16 0 0 1 3 6a2 2 0 0 1 2-2z"/></svg></div>
<div class="btn" id="reload" title="Reload WhatsApp (Ctrl+R)"><svg viewBox="0 0 24 24"><path d="M20 12a8 8 0 1 1-2.4-5.7"/><path d="M20 4v5h-5"/></svg></div>
<div class="btn" id="gear" title="Settings (Ctrl+,)"><svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z"/></svg></div>
<script>
function post(m) {{ try {{ window.ipc.postMessage(JSON.stringify(m)); }} catch (e) {{}} }}
function el(tag, cls) {{ const e = document.createElement(tag); if (cls) e.className = cls; return e; }}
const items = new Map();   // account id -> element, kept between renders so changes animate
let allBtn = null, sepEl = null, addBtn = null, shownSel = null;
function edges() {{
  const r = document.getElementById("accts");
  r.classList.toggle("above", r.scrollTop > 2);
  r.classList.toggle("below", r.scrollTop + r.clientHeight < r.scrollHeight - 2);
}}
document.getElementById("accts").addEventListener("scroll", edges, {{ passive: true }});
addEventListener("resize", () => {{ const d = items.get(shownSel); if (d) d.scrollIntoView({{ block: "nearest" }}); edges(); }});
function make(a) {{
  const d = el("div", "acct");
  const bar = el("div", "bar"), ring = el("div", "ring"), av = el("div", "av"), badge = el("div", "badge"), dot = el("div", "dot"), svc = el("div", "svc");
  svc.textContent = "T";
  ring.appendChild(av); d.append(bar, ring, badge, dot, svc);
  d.onclick = () => post({{ t: "select", id: d._id }});
  d.oncontextmenu = (e) => {{
    e.preventDefault();
    const r = d.getBoundingClientRect();
    post({{ t: "ctx", id: d._id, y: Math.round(r.top + r.height / 2) }});
  }};
  d._parts = {{ av, badge, dot, svc }};
  return d;
}}
function render(st) {{
  const r = document.documentElement.style;
  for (const k in st.colors) r.setProperty("--" + k, st.colors[k]);
  document.body.classList.toggle("glass", !!st.glass);
  document.body.classList.toggle("amoled", !!st.amoled_glass);
  const root = document.getElementById("accts");
  if (!allBtn) {{
    allBtn = el("div", "acct all");
    const bar = el("div", "bar"), ring = el("div", "ring"), av = el("div", "av"), badge = el("div", "badge");
    av.textContent = "All";
    ring.appendChild(av); allBtn.append(bar, ring, badge);
    allBtn.title = "All chats (unified inbox across all accounts)";
    allBtn.onclick = () => post({{ t: "all" }});
    allBtn._badge = badge;
    sepEl = el("div", "sep");
  }}
  allBtn.classList.toggle("sel", !!st.all_selected);
  const allN = st.total_unread || 0;
  const allTxt = allN > 99 ? "99+" : String(allN || "");
  if (allN > 0 && allBtn._badge.textContent !== allTxt) {{
    allBtn._badge.textContent = allTxt;
    allBtn._badge.classList.remove("pop"); void allBtn._badge.offsetWidth; allBtn._badge.classList.add("pop");
  }}
  allBtn._badge.classList.toggle("show", allN > 0);
  root.append(allBtn, sepEl);
  const seen = new Set();
  for (const a of st.accounts) {{
    seen.add(a.id);
    let d = items.get(a.id);
    if (!d) {{ d = make(a); d.style.animationDelay = (items.size * 40) + "ms"; items.set(a.id, d); }}
    d._id = a.id;
    d.classList.toggle("sel", !!a.selected);
    d.classList.toggle("off", !a.enabled);
    d.classList.toggle("marked", !!a.mark);
    d._parts.svc.textContent = a.mark || "";
    d._parts.svc.style.background = a.mark_color || "";
    d.classList.toggle("login", !!a.needs_login && a.enabled);
    d.classList.remove("leaving");
    d.title = a.name + " · " + (a.label || "WhatsApp") + (a.needs_login ? " · needs login" : "") + (a.unread ? " (" + a.unread + " unread)" : "") + (a.index <= 9 ? "  ·  Ctrl+" + a.index : "") + "\nRight-click for more";
    const p = d._parts;
    p.av.style.background = a.bg; p.av.style.color = a.fg; p.av.textContent = a.initial;
    const txt = a.unread > 99 ? "99+" : String(a.unread || "");
    if (a.unread > 0 && p.badge.textContent !== txt) {{
      p.badge.textContent = txt;
      p.badge.classList.remove("pop"); void p.badge.offsetWidth; p.badge.classList.add("pop");
    }}
    p.badge.classList.toggle("show", a.unread > 0);
    p.dot.classList.toggle("show", a.unread === 0 && a.loaded && !a.selected);
    root.appendChild(d);
  }}
  for (const [id, d] of items) {{
    if (!seen.has(id)) {{ items.delete(id); d.classList.add("leaving"); setTimeout(() => d.remove(), 260); }}
  }}
  if (!addBtn) {{
    addBtn = el("div", "btn add");
    addBtn.title = "Add account";
    addBtn.innerHTML = '<svg viewBox="0 0 24 24"><path d="M12 5v14M5 12h14"/></svg>';
    addBtn.onclick = () => post({{ t: "settings", page: "add" }});
  }}
  addBtn.style.display = st.can_add ? "" : "none";
  root.appendChild(addBtn);
  // The selected account stays in view, however many accounts there are.
  const sel = st.accounts.find((a) => a.selected);
  if (sel && sel.id !== shownSel) {{ shownSel = sel.id; const d = items.get(sel.id); if (d) d.scrollIntoView({{ block: "nearest" }}); }}
  edges();
  document.getElementById("inbox").classList.toggle("on", !!st.all_selected);
  document.getElementById("gear").classList.toggle("on", !!st.settings_open);
}}
document.getElementById("gear").onclick = () => post({{ t: "settings", page: "appearance" }});
document.getElementById("reload").onclick = () => {{
  const b = document.getElementById("reload"); b.classList.remove("spin"); void b.offsetWidth; b.classList.add("spin");
  post({{ t: "reload" }});
}};
document.getElementById("phone").onclick = () => post({{ t: "phone" }});
document.getElementById("inbox").onclick = () => post({{ t: "inbox" }});
document.addEventListener("keydown", (e) => {{
  if (e.ctrlKey && !e.altKey && (/^[1-9]$/.test(e.key) || e.key === "," || e.key === "q" || e.key === "r")) {{ e.preventDefault(); post({{ t: "key", k: e.key }}); }}
}});
document.addEventListener("contextmenu", (e) => e.preventDefault());
render({state});
</script></body></html>"##
    )
}

/// Shown where chats go when an account is turned off (and in the demo picture).
fn placeholder_html(pal: &Palette, acc: Option<&Account>, title: &str, text: &str) -> String {
    let (bg, fg) = acc.map(|a| AVATARS[a.color % AVATARS.len()]).unwrap_or(AVATARS[0]);
    let name = acc.map(|a| a.name.as_str()).unwrap_or("");
    let doodles: String = (0..60)
        .map(|i| {
            let x = (i * 137) % 100;
            let y = (i * 61) % 100;
            let shape = match i % 4 {
                0 => "border-radius:50%;",
                1 => "border-radius:4px;",
                2 => "border-radius:6px 6px 6px 0;width:20px;",
                _ => "border-radius:50%;width:6px;height:6px;background:var(--d);border:none;",
            };
            format!(r#"<i style="left:{x}%;top:{y}%;{shape}"></i>"#)
        })
        .collect();
    format!(
        r##"<!doctype html><html><head><meta charset="utf-8"><style>
:root {{ --d: rgba(255,255,255,{alpha}); }}
* {{ box-sizing:border-box; margin:0; padding:0; }}
html,body {{ height:100%; background:{win}; color:{fgc}; font-family: Inter, "Noto Sans", Ubuntu, Cantarell, sans-serif; overflow:hidden; }}
.bg {{ position:fixed; inset:0; }}
.bg i {{ position:absolute; width:15px; height:15px; border:1.6px solid var(--d); }}
.wrap {{ position:relative; height:100%; display:flex; align-items:center; justify-content:center; }}
.card {{ width:min(460px, 86vw); background:{panel}; border:1px solid {outline}; border-radius:18px; padding:30px 28px;
  text-align:center; box-shadow:0 10px 30px rgba(0,0,0,.45); }}
.av {{ width:84px; height:84px; border-radius:50%; margin:0 auto 14px; display:flex; align-items:center; justify-content:center;
  font-size:36px; font-weight:600; background:{abg}; color:{afg}; box-shadow:0 0 0 3px {panel}, 0 0 0 5px {accent}; }}
h1 {{ font-size:21px; font-weight:600; margin-bottom:6px; }}
p {{ color:{sec}; font-size:14px; line-height:1.5; }}
.bar {{ height:4px; border-radius:2px; background:{surface}; margin:22px auto 0; width:60%; overflow:hidden; }}
.bar b {{ display:block; height:100%; width:35%; background:{accent}; border-radius:2px; animation: slide 1.6s ease-in-out infinite; }}
.card {{ animation: up .45s cubic-bezier(.2,.8,.3,1) both; }}
.av {{ animation: pop .5s .1s cubic-bezier(.2,.9,.3,1.4) both; }}
.bg i {{ animation: drift 14s ease-in-out infinite alternate; }}
.bg i:nth-child(3n) {{ animation-duration: 18s; animation-direction: alternate-reverse; }}
@keyframes slide {{ 0% {{ transform: translateX(-100%); }} 100% {{ transform: translateX(290%); }} }}
@keyframes up {{ from {{ opacity:0; transform: translateY(16px) scale(.98); }} to {{ opacity:1; transform:none; }} }}
@keyframes pop {{ from {{ opacity:0; transform: scale(.6); }} to {{ opacity:1; transform:none; }} }}
@keyframes drift {{ from {{ transform: translate(0,0); }} to {{ transform: translate(8px,-10px) rotate(8deg); }} }}
@media (prefers-reduced-motion: reduce) {{ * {{ animation:none !important; }} }}
</style></head><body><div class="bg">{doodles}</div><div class="wrap"><div class="card">
<div class="av">{init}</div><h1>{title}</h1><p>{text}</p><div class="bar"><b></b></div>
</div></div></body></html>"##,
        alpha = if pal.dark { "0.035" } else { "0.08" },
        win = hex(pal.window),
        panel = hex(pal.panel),
        outline = hex(pal.outline),
        surface = hex(pal.surface),
        fgc = hex(pal.text),
        sec = hex(pal.secondary),
        accent = hex(pal.accent),
        abg = hex(bg),
        afg = hex(fg),
        init = escape(&initial(name)),
        title = escape(title),
        text = escape(text),
    )
}

fn popover_css(p: &Palette) -> String {
    format!(
        "popover.zd {{ background-color: {panel}; background-image: none; border: 1px solid {outline}; border-radius: 14px; padding: 6px; box-shadow: 0 8px 28px rgba(0,0,0,.55); }}
popover.zd label {{ color: {text}; }}
popover.zd label.title {{ color: {dim}; font-weight: bold; padding: 6px 12px 4px; }}
popover.zd label.question {{ font-weight: bold; font-size: 1.05em; padding: 6px 8px 0; }}
popover.zd label.detail {{ color: {sec}; padding: 0 8px; }}
popover.zd button {{ background: none; background-image: none; border: none; box-shadow: none; border-radius: 9px; padding: 7px 14px; min-width: 210px; transition: background-color 120ms; }}
popover.zd button label {{ color: {text}; }}
popover.zd button:hover {{ background-color: {hover}; }}
popover.zd button.danger label {{ color: {danger}; }}
popover.zd button.danger-fill {{ background-color: {danger}; min-width: 0; }}
popover.zd button.danger-fill label {{ color: #ffffff; font-weight: bold; }}
popover.zd separator {{ background-color: {outline}; margin: 2px 6px; }}
paned > separator {{ min-width: 1px; background-color: {line}; background-image: none; }}",
        panel = hex(p.panel),
        outline = hex(p.surface_active),
        line = hex(p.outline),
        text = hex(p.text),
        dim = hex(p.dim),
        sec = hex(p.secondary),
        hover = hex(p.surface_hover),
        danger = hex(p.danger),
    )
}

/// The app-lock screen.
fn lock_html(p: &Palette) -> String {
    format!(
        r##"<!doctype html><html><head><meta charset="utf-8"><style>
html,body {{ height:100%; margin:0; background:{win}; color:{text}; font-family: Inter, "Noto Sans", sans-serif; }}
body {{ display:flex; align-items:center; justify-content:center; }}
.box {{ text-align:center; animation: in .35s ease-out; }}
@keyframes in {{ from {{ opacity:0; transform: translateY(10px); }} }}
.ic {{ font-size:46px; margin-bottom:12px; }}
h1 {{ font-size:22px; margin:0 0 6px; }} p {{ color:{sec}; margin:0 0 18px; }}
input {{ font-size:22px; letter-spacing:6px; text-align:center; width:220px; padding:10px; border-radius:12px; border:1px solid {out};
  background:{panel}; color:{text}; outline:none; }}
input:focus {{ border-color:{acc}; }}
button {{ display:block; margin:14px auto 0; border:none; border-radius:20px; padding:10px 28px; background:{acc}; color:{on}; font:600 15px sans-serif; cursor:pointer; }}
.shake {{ animation: shake .4s; }} @keyframes shake {{ 25% {{ transform:translateX(-8px); }} 75% {{ transform:translateX(8px); }} }}
#err {{ color:{danger}; min-height:20px; margin-top:10px; }}
</style></head><body><form class="box" id="f"><div class="ic">🔒</div><h1>DarkHub is locked</h1><p>Type your PIN to open your chats.</p>
<input id="pin" type="password" autocomplete="off" autofocus><button>Unlock</button><div id="err"></div></form><script>
const f = document.getElementById("f"), pin = document.getElementById("pin");
f.onsubmit = (e) => {{ e.preventDefault(); window.ipc.postMessage("unlock:" + pin.value); }};
window.zdWrong = () => {{ pin.value = ""; f.classList.remove("shake"); void f.offsetWidth; f.classList.add("shake"); document.getElementById("err").textContent = "That's not the PIN."; pin.focus(); }};
setTimeout(() => pin.focus(), 100);
</script></body></html>"##,
        win = hex(p.window), text = hex(p.text), sec = hex(p.secondary), out = hex(p.outline), panel = hex(p.panel),
        acc = hex(p.accent), on = hex(p.on_accent), danger = hex(p.danger)
    )
}

fn demo_settings() -> (Settings, HashMap<u32, u32>) {
    let mut s = Settings::default();
    // Pictures of the unified chat layout: DARKHUB_DEMO_UNIFIED=1 with --screenshot.
    s.unified = std::env::var_os("DARKHUB_DEMO_UNIFIED").is_some();
    if cfg!(debug_assertions) && std::env::var_os("DARKHUB_DEMO_AMOLED_GLASS").is_some() {
        s.theme = ThemeChoice::AmoledGlass;
    } else if cfg!(debug_assertions) && std::env::var_os("DARKHUB_DEMO_GLASS").is_some() {
        s.theme = ThemeChoice::LiquidGlass;
    }
    s.accounts = vec![
        Account { id: 1, name: "Personal".into(), color: 0, ..Default::default() },
        Account { id: 2, name: "Work".into(), color: 2, service: "teams".into(), ..Default::default() },
        Account { id: 3, name: "Family".into(), color: 1, ..Default::default() },
        Account { id: 5, name: "Texts".into(), color: 5, service: "messages".into(), ..Default::default() },
        Account { id: 6, name: "Phone".into(), color: 4, service: config::NATIVE_SERVICE.into(), ..Default::default() },
        Account { id: 4, name: "Side project".into(), color: 3, enabled: false, ..Default::default() },
    ];
    s.selected = 1;
    let unread = HashMap::from([(2, 3), (3, 1)]);
    (s, unread)
}

struct Shell {
    settings: Settings,
    pal: Palette,
    window: Window,
    stack: gtk::Stack,
    rail: WebView,
    empty: WebView,
    settings_view: WebView,
    rail_box: gtk::Box,
    in_settings: bool,
    pending_load: Vec<(u32, Instant)>,
    exit_at: Option<Instant>,
    restart: bool,
    css: gtk::CssProvider,
    menu_y: i32,
    live: Arc<RwLock<Settings>>,
    dicts: Vec<String>,
    views: HashMap<u32, AccountView>,
    proxy: EventLoopProxy<Ev>,
    demo: bool,
    demo_unread: HashMap<u32, u32>,
    tray: Option<Tray>,
    tray_shared: SharedTray,
    tray_sig: (Vec<(u32, String)>, u32, bool),
    settings_mtime: Option<SystemTime>,
    last_poll: Instant,
    rail_state: String,
    shot: Option<PathBuf>,
    shot_parts: Rc<RefCell<(Option<cairo::Surface>, Option<cairo::Surface>, Option<String>)>>,
    /// The unified chat list's picture, when it's showing.
    shot_pane: Rc<RefCell<Option<cairo::Surface>>>,
    shot_requested: bool,
    started: Instant,
    /// App lock: the window shows only the PIN screen.
    locked: bool,
    /// Last time the window had the focus (for locking after being away).
    last_active: Instant,
    /// The inbox page (All chats) is showing.
    in_inbox: bool,
    /// The spare page holds the inbox in the current colours: coming back to it shows it as it was
    /// left (place in the list, filter, search) instead of loading it again.
    inbox_loaded: bool,
    /// Native accounts' chat lists, for the unified inbox.
    native_chats: HashMap<u32, serde_json::Value>,
    /// Unified chat: the chat list of every account, left of the open chat.
    unified: WebView,
    unified_box: gtk::Box,
    /// Split view separating the unified chat list (left) and the open chat (right).
    paned: gtk::Paned,
    /// Whether the top "All" unified chats view is active.
    all_mode: bool,
    /// The password typed for the backup or restore being chosen (empty: none).
    backup_password: HashMap<u32, String>,
    /// Chat waiting to open once a native account's page finishes loading ("ready").
    pending_open: HashMap<u32, String>,
}

impl Shell {
    fn load_account(&mut self, acc: &Account) {
        if self.views.contains_key(&acc.id) || !acc.enabled {
            return;
        }
        if acc.is_native() {
            self.load_native(acc);
            return;
        }
        if !self.demo && acc.uses_chromium() && chromium::available() && self.load_chromium(acc) {
            return;
        }
        let id = acc.id;
        let s = &self.settings;
        let container = gtk::Box::new(gtk::Orientation::Vertical, 0);
        container.set_hexpand(true);
        container.set_vexpand(true);
        self.stack.add_named(&container, &id.to_string());
        container.show();

        let mut context = Box::new(if self.demo {
            WebContext::new(None)
        } else {
            let profile = profile_dir(id);
            let _ = std::fs::create_dir_all(&profile);
            WebContext::new(Some(profile))
        });

        let (dark, css) = self.account_css(id);
        let svc = acc.svc();
        let whatsapp = acc.is_whatsapp();
        let home = acc.home_url();
        let p_ipc = self.proxy.clone();
        let p_title = self.proxy.clone();
        let p_dl = self.proxy.clone();
        let dl = self.live.clone();
        let perm = self.live.clone();
        let bg = self.pal.window;

        let builder = WebViewBuilder::new_with_web_context(&mut context)
            .with_background_color((bg.r(), bg.g(), bg.b(), 255))
            .with_initialization_script(web::bridge_script(
                dark,
                s.darken_whatsapp,
                &css,
                s.webrtc_protection,
                &theme::remap_json(&self.pal, s),
                &config::identity_json(&acc.user_agent),
                if whatsapp { &s.device_name } else { "" },
                svc.login_re,
                svc.login_sel,
            ))
            .with_clipboard(s.allow_clipboard)
            .with_devtools(cfg!(debug_assertions))
            .with_ipc_handler(move |req| {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(req.body()) {
                    match v["t"].as_str() {
                        Some("notify") => {
                            let _ = p_ipc.send_event(Ev::Notify {
                                id,
                                nid: v["nid"].as_u64().unwrap_or(0),
                                title: v["title"].as_str().unwrap_or("").to_string(),
                                body: v["body"].as_str().unwrap_or("").to_string(),
                                sound: String::new(),
                            });
                        }
                        Some("key") => {
                            let _ = p_ipc.send_event(Ev::Key(v["k"].as_str().unwrap_or("").to_string()));
                        }
                        Some("login") => {
                            let _ = p_ipc.send_event(Ev::Login { id, needed: v["needed"].as_bool().unwrap_or(false) });
                        }
                        _ => {}
                    }
                }
            })
            .with_document_title_changed_handler(move |t| {
                let _ = p_title.send_event(Ev::Title { id, title: t });
            })
            .with_permission_handler(move |kind| {
                let Ok(perm) = perm.read() else { return PermissionResponse::Default };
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
            .with_new_window_req_handler(move |url, _| {
                // Microsoft or Google sign-in may open a small pop-up; everything else opens in the browser.
                if svc.sign_in.iter().any(|p| url.starts_with(p)) {
                    return wry::NewWindowResponse::Allow;
                }
                if url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:") || url.starts_with("tel:") {
                    config::open_external(&url);
                }
                wry::NewWindowResponse::Deny
            })
            .with_navigation_handler(move |url| {
                // This also sees WhatsApp's hidden helper frames (PDF viewer, cache cleaner on
                // whatsapp.net...), so it never opens a browser itself: links the person clicks
                // open in a new window and go to the browser through the handler above.
                url.starts_with("https://")
                    || url.starts_with("about:")
                    || url.starts_with("blob:")
                    || url.starts_with("data:")
            })
            .with_on_page_load_handler({
                let p = self.proxy.clone();
                move |ev, _url| {
                    if matches!(ev, wry::PageLoadEvent::Finished) {
                        let _ = p.send_event(Ev::PageLoaded(id));
                    }
                }
            })
            .with_download_started_handler(move |_url, path| {
                let Ok(dl) = dl.read() else { return true };
                let folder = dl.download_folder();
                let _ = std::fs::create_dir_all(&folder);
                let name = path.file_name().map(|n| n.to_owned()).unwrap_or_else(|| "download".into());
                if dl.download_behavior == DownloadBehavior::SaveToFolder || path.as_os_str().is_empty() {
                    let base = std::path::Path::new(&name);
                    let stem = base.file_stem().and_then(|s| s.to_str()).unwrap_or("download").to_string();
                    let ext = base.extension().and_then(|s| s.to_str()).map(|e| format!(".{e}")).unwrap_or_default();
                    let mut target = folder.join(&name);
                    let mut n = 1;
                    while target.exists() {
                        target = folder.join(format!("{stem} ({n}){ext}"));
                        n += 1;
                    }
                    *path = target;
                }
                true
            })
            .with_download_completed_handler(move |_url, path, ok| {
                let _ = p_dl.send_event(Ev::DownloadDone(path, ok));
            });
        let builder = if self.demo {
            builder.with_html(placeholder_html(
                &self.pal,
                Some(acc),
                &format!("{} for {}", acc.service_label(), acc.name),
                &format!(
                    "Your {} chats appear right here. {}{}",
                    svc.label,
                    svc.steps.first().map(|s| s.0).unwrap_or(""),
                    svc.steps.first().map(|s| s.1).unwrap_or("")
                ),
            ))
        } else {
            builder
        };
        let webview = match builder.build_gtk(&container) {
            Ok(w) => w,
            Err(e) => {
                eprintln!("couldn't load {}: {e}", acc.name);
                self.stack.remove(&container);
                return;
            }
        };
        {
            use webkit2gtk::{CookieManagerExt, SettingsExt, WebContextExt, WebViewExt, WebsiteDataManagerExt};
            // The browser engine normally tells WhatsApp it is Safari on a Mac. Switch that off and
            // use the account's chosen identity (Chrome on Windows unless changed).
            let ua = s.user_agent_for(acc);
            if let Some(ws) = WebViewExt::settings(&webview.webview()) {
                if !ua.is_empty() {
                    ws.set_enable_site_specific_quirks(false);
                    ws.set_user_agent(Some(&ua));
                }
                // Calls: the engine ships with WebRTC and microphone/camera access switched off,
                // which makes Teams say "You can't receive or make calls right now" and hides
                // WhatsApp's call buttons. Whether a site may then use the microphone, camera or
                // screen is still decided per permission in Settings → Permissions.
                ws.set_enable_webrtc(true);
                ws.set_enable_media_stream(true);
                ws.set_enable_mediasource(true);
                ws.set_enable_media_capabilities(true);
                ws.set_enable_encrypted_media(true);
                ws.set_enable_webaudio(true);
                ws.set_media_playback_requires_user_gesture(false);
            }
            if !self.demo {
                let _ = webview.load_url(home);
            }
            // Microsoft and Google keep you signed in with cookies set from their sign-in pages;
            // the engine blocks those by default, which signs Teams and Google accounts out.
            if let Some(cm) = webview.webview().website_data_manager().and_then(|dm| dm.cookie_manager()) {
                cm.set_accept_policy(webkit2gtk::CookieAcceptPolicy::Always);
            }
            if let Some(ctx) = webview.webview().context() {
                ctx.set_spell_checking_enabled(s.spellcheck);
                let langs: Vec<&str> = s.spell_languages.iter().map(|x| x.as_str()).collect();
                ctx.set_spell_checking_languages(&langs);
            }
        }
        let _ = webview.zoom(s.scale.clamp(0.5, 3.0) as f64);
        container.show_all();
        // Custom JavaScript runs a few seconds after every page load (see Ev::PageLoaded).
        let custom_js = String::new();
        let js_due = None;
        let status = AccountStatus { pid: std::process::id(), updated: config::now_secs(), ..Default::default() };
        if !self.demo {
            status.save(id);
            let _ = std::fs::remove_file(config::command_path(id));
        }
        self.views.insert(id, AccountView { webview: Page::Web(webview), native: None, ready: false, _context: Some(context), container, status, custom_js, js_due });
    }

    /// WhatsApp's colours for one account: whether it's dark, and the CSS to add.
    fn account_css(&self, id: u32) -> (bool, String) {
        let s = &self.settings;
        let dark = !matches!(s.theme, ThemeChoice::Light);
        let whatsapp = s.account(id).map(|a| a.is_whatsapp()).unwrap_or(true);
        let mut css = String::new();
        if dark && s.darken_whatsapp && whatsapp {
            css.push_str(&theme::whatsapp_css(&self.pal));
        }
        if s.custom_css {
            css.push_str(&web::custom_files(s, id, "css"));
        }
        (dark, css)
    }

    /// Re-colours every loaded WhatsApp page without reloading it.
    fn refresh_styles(&self, reload: bool) {
        let bg = self.pal.window;
        for (id, v) in &self.views {
            let (dark, css) = self.account_css(*id);
            let z = serde_json::json!({
                "dark": dark,
                "darken": self.settings.darken_whatsapp,
                "css": css,
                "remap": theme::remap_json(&self.pal, &self.settings),
            });
            let _ = v.webview.evaluate_script(&format!("window.__zdApply && window.__zdApply({z})"));
            let _ = v.webview.set_background_color((bg.r(), bg.g(), bg.b(), 255));
            if reload && !self.demo {
                let _ = v.webview.reload();
            }
        }
        let _ = self.rail.set_background_color((bg.r(), bg.g(), bg.b(), 255));
        let _ = self.settings_view.set_background_color((bg.r(), bg.g(), bg.b(), 255));
    }

    /// Applies a changed set of settings (from the settings page or the file on disk).
    fn apply_settings(&mut self, mut new: Settings, save: bool) {
        new.selected = self.settings.selected;
        if new.account(new.selected).is_none() {
            new.selected = new.accounts.first().map(|a| a.id).unwrap_or(0);
        }
        let old = std::mem::replace(&mut self.settings, new);
        if let Ok(mut l) = self.live.write() {
            *l = self.settings.clone();
        }
        if save && !self.demo {
            let mut disk = self.settings.clone();
            disk.selected = self.settings.selected;
            disk.save();
            self.settings_mtime = settings_mtime();
        }
        let s = self.settings.clone();
        self.pal = palette_for(&s);
        // Accounts removed or turned off are unloaded; new or turned-on ones load.
        let ids: Vec<u32> = self.views.keys().copied().collect();
        for id in ids {
            if !s.account(id).map(|a| a.enabled).unwrap_or(false) {
                self.unload_account(id);
            }
        }
        for acc in &s.accounts {
            let was_on = old.account(acc.id).map(|a| a.enabled).unwrap_or(false);
            if acc.enabled && !self.views.contains_key(&acc.id) && (s.open_on_start || !was_on || acc.id == s.selected || ((s.unified || self.all_mode) && acc.is_native())) {
                self.load_account(acc);
            }
        }
        // Changes baked into a page when it is created need the page rebuilt.
        for acc in &s.accounts {
            let rebuild = old.account(acc.id).map(|o| o.user_agent != acc.user_agent || o.service != acc.service || o.engine != acc.engine).unwrap_or(false)
                || old.webrtc_protection != s.webrtc_protection;
            if rebuild && self.views.contains_key(&acc.id) {
                // Let the old page release the account's data before a new one opens it.
                self.unload_account(acc.id);
                self.pending_load.push((acc.id, Instant::now() + Duration::from_millis(1500)));
            }
        }
        let flip = matches!(old.theme, ThemeChoice::Light) != matches!(s.theme, ThemeChoice::Light);
        if old.theme != s.theme || old.accent != s.accent || old.darken_whatsapp != s.darken_whatsapp || old.custom_css != s.custom_css || flip {
            self.refresh_styles(flip);
        }
        let _ = self.css.load_from_data(popover_css(&self.pal).as_bytes());
        // Native accounts' pages follow the theme and the account's name.
        let vars = native_vars(&self.pal);
        let wp = self.wallpaper_json();
        let glass = self.pal.glass;
        let amoled_glass = self.pal.amoled_glass;
        for acc in s.accounts.iter().filter(|a| a.is_native()) {
            if let Some(v) = self.views.get(&acc.id) {
                let _ = v.webview.evaluate_script(&format!(
                    "window.zdNative && (zdNative.colors({vars}), zdNative.glass && zdNative.glass({glass}, {amoled_glass}), zdNative.name({}), zdNative.density({}), zdNative.sounds && zdNative.sounds({}), zdNative.wallpaper && zdNative.wallpaper({wp}))",
                    serde_json::json!(acc.name),
                    serde_json::json!(s.density),
                    s.chat_sounds
                ));
            }
        }
        if old.bar_size != s.bar_size {
            self.apply_bar_size();
        }
        if old.theme != s.theme || old.accent != s.accent || flip {
            self.inbox_loaded = false;
        }
        if old.unified != s.unified || ((s.unified || self.all_mode) && (old.theme != s.theme || old.accent != s.accent || flip)) {
            if old.unified != s.unified {
                self.all_mode = s.unified;
            }
            if self.all_mode {
                self.in_inbox = false;
                let _ = self.unified.load_html(&hub_page(&self.pal, true));
            }
            self.apply_unified();
        }
        if old.scale != s.scale {
            let z = s.scale.clamp(0.5, 3.0) as f64;
            for v in self.views.values() {
                let _ = v.webview.zoom(z);
            }
            let _ = self.settings_view.zoom(z);
        }
        if old.spellcheck != s.spellcheck || old.spell_languages != s.spell_languages {
            use webkit2gtk::{WebContextExt, WebViewExt};
            for v in self.views.values() {
                if let Some(ctx) = v.webview.webkit().and_then(|w| w.context()) {
                    ctx.set_spell_checking_enabled(s.spellcheck);
                    let langs: Vec<&str> = s.spell_languages.iter().map(|x| x.as_str()).collect();
                    ctx.set_spell_checking_languages(&langs);
                }
            }
        }
        if !self.demo && (old.autostart != s.autostart || old.start_hidden != s.start_hidden) {
            config::apply_autostart(s.autostart, s.start_hidden);
        }
        if s.tray_icon && self.tray.is_none() {
            self.start_tray();
        } else if !s.tray_icon
            && let Some(t) = self.tray.take() {
                t.stop();
            }
        self.show_selected();
        // Accounts renamed, recoloured, added or turned off show in the list beside the chat too.
        self.hub_accounts();
        self.push_settings_state();
    }

    fn wallpaper_json(&self) -> serde_json::Value {
        let img = if self.settings.wallpaper == "custom" { config::wallpaper_data_url() } else { String::new() };
        serde_json::json!({
            "kind": self.settings.wallpaper,
            "dim": self.settings.wallpaper_dim.clamp(0.0, 0.85),
            "img": img,
        })
    }

    fn settings_state(&self) -> String {
        let p = &self.pal;
        let status: serde_json::Map<String, serde_json::Value> = self
            .settings
            .accounts
            .iter()
            .map(|a| (a.id.to_string(), serde_json::json!({ "unread": self.unread(a.id), "loaded": self.views.contains_key(&a.id), "needs_login": self.views.get(&a.id).map(|v| v.status.needs_login).unwrap_or(false) })))
            .collect();
        serde_json::json!({
            "settings": self.settings,
            "status": status,
            "dicts": self.dicts,
            "services": config::services_json(),
            "app_name": config::APP_NAME,
            "version": env!("CARGO_PKG_VERSION"),
            "download_folder": self.settings.download_folder().display().to_string(),
            "has_wallpaper": config::wallpaper_path().is_file(),
            "glass": p.glass,
            "amoled_glass": p.amoled_glass,
            "max_accounts": config::MAX_ACCOUNTS,
            "chromium": chromium::available(),
            "user_agents": config::USER_AGENTS.iter().map(|(n, _)| *n).collect::<Vec<_>>(),
            "accents": theme::ACCENTS.iter().map(|(n, c)| (n.to_string(), hex(*c))).collect::<Vec<_>>(),
            "avatars": AVATARS.iter().map(|(b, f)| (hex(*b), hex(*f))).collect::<Vec<_>>(),
            "colors": {
                "win": hex(p.window), "panel": hex(p.panel), "surface": hex(p.surface), "hover": hex(p.surface_hover),
                "active": hex(p.surface_active), "text": hex(p.text), "sec": hex(p.secondary), "dim": hex(p.dim),
                "accent": hex(p.accent), "on": hex(p.on_accent), "outline": hex(p.outline),
                "danger": hex(p.danger), "warning": hex(p.warning),
            }
        })
        .to_string()
    }

    fn push_settings_state(&self) {
        let st = self.settings_state();
        // Development check: keep the settings page's data for layout tests (DARKHUB_DUMP_STATE=file).
        if let Some(p) = std::env::var_os("DARKHUB_DUMP_STATE").filter(|_| cfg!(debug_assertions) && self.demo) {
            let _ = std::fs::write(p, &st);
        }
        let _ = self.settings_view.evaluate_script(&format!("window.zdState && window.zdState({st})"));
    }

    fn open_settings_page(&mut self, page: &str) {
        self.in_settings = true;
        self.unified_box.set_visible(false);
        self.push_settings_state();
        let _ = self.settings_view.evaluate_script(&format!("window.zdPage && window.zdPage({})", serde_json::json!(page)));
        self.stack.set_visible_child_name("settings");
        self.render_rail();
    }

    fn close_settings(&mut self) {
        self.in_settings = false;
        self.show_selected();
    }

    fn custom_files_json(kind: &str, scope: Option<u32>) -> String {
        let list: Vec<serde_json::Value> = config::list_custom(kind, scope)
            .into_iter()
            .map(|p| serde_json::json!({ "name": p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), "path": p.display().to_string() }))
            .collect();
        serde_json::Value::Array(list).to_string()
    }

    fn handle_settings_msg(&mut self, body: &str) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else { return };
        let custom_root = config::config_dir().join("custom");
        let safe = |p: &str| -> Option<PathBuf> {
            let pb = PathBuf::from(p);
            (pb.starts_with(&custom_root) && !p.contains("..")).then_some(pb)
        };
        match v["t"].as_str().unwrap_or("") {
            "ready" => self.push_settings_state(),
            "close" => self.close_settings(),
            "set" => {
                let Some(key) = v["key"].as_str() else { return };
                let mut j = serde_json::to_value(&self.settings).unwrap_or_default();
                if j.get(key).is_none() || matches!(key, "accounts" | "lock_hash" | "lock_salt") {
                    return;
                }
                j[key] = v["value"].clone();
                if let Ok(new) = serde_json::from_value::<Settings>(j) {
                    self.apply_settings(new, true);
                }
            }
            "acct_update" => {
                let (Some(id), Some(field)) = (v["id"].as_u64(), v["field"].as_str()) else { return };
                let mut new = self.settings.clone();
                if let Some(a) = new.accounts.iter_mut().find(|a| a.id == id as u32) {
                    let mut j = serde_json::to_value(&*a).unwrap_or_default();
                    if j.get(field).is_none() || field == "id" {
                        return;
                    }
                    j[field] = v["value"].clone();
                    if let Ok(acc) = serde_json::from_value(j) {
                        *a = acc;
                    }
                }
                self.apply_settings(new, true);
            }
            "acct_add" => {
                let mut new = self.settings.clone();
                if new.accounts.len() >= config::MAX_ACCOUNTS {
                    return;
                }
                let id = new.next_account_id();
                let name = v["name"].as_str().unwrap_or("").trim().to_string();
                let n = new.accounts.len();
                let service = config::service(v["service"].as_str().unwrap_or("whatsapp")).id;
                let color = v["color"].as_u64().map(|c| c as usize % AVATARS.len()).unwrap_or(n % AVATARS.len());
                new.accounts.push(Account {
                    id,
                    name: if name.is_empty() { format!("Account {}", n + 1) } else { name },
                    color,
                    service: service.into(),
                    ..Default::default()
                });
                self.apply_settings(new, true);
                // Straight to the new account's login page.
                self.select(id);
            }
            "acct_remove" => {
                if let Some(id) = v["id"].as_u64() {
                    self.remove_account(id as u32);
                }
            }
            "lock_set" => {
                let pin = v["pin"].as_str().unwrap_or("").trim().to_string();
                if pin.chars().count() < 4 {
                    let _ = self.settings_view.evaluate_script("window.zdToast && window.zdToast('Use at least 4 characters.')");
                    return;
                }
                let mut new = self.settings.clone();
                new.lock_salt = config::new_salt();
                new.lock_hash = config::pin_hash(&new.lock_salt, &pin);
                self.apply_settings(new, true);
                let _ = self.settings_view.evaluate_script("window.zdToast && window.zdToast('App lock is on. Ctrl+L locks now.')");
            }
            "lock_clear" => {
                let mut new = self.settings.clone();
                new.lock_hash.clear();
                new.lock_salt.clear();
                self.apply_settings(new, true);
            }
            "lock_now" => self.lock(),
            "wallpaper_pick" => {
                let dialog = gtk::FileChooserNative::new(Some("Choose chat wallpaper"), None::<&gtk::Window>, gtk::FileChooserAction::Open, None, None);
                let filter = gtk::FileFilter::new();
                filter.set_name(Some("Images (PNG, JPG, WebP)"));
                for pat in ["*.png", "*.jpg", "*.jpeg", "*.webp", "*.PNG", "*.JPG", "*.JPEG", "*.WEBP"] {
                    filter.add_pattern(pat);
                }
                dialog.add_filter(filter);
                let p = self.proxy.clone();
                dialog.connect_response(move |d, r| {
                    if r == gtk::ResponseType::Accept
                        && let Some(f) = d.filename() {
                            let _ = p.send_event(Ev::Menu(0, format!("wallpaper:{}", f.display())));
                        }
                });
                dialog.show();
            }
            "wallpaper_clear" => {
                let _ = std::fs::remove_file(config::wallpaper_path());
                let mut new = self.settings.clone();
                if new.wallpaper == "custom" {
                    new.wallpaper.clear();
                }
                self.apply_settings(new, true);
                let _ = self.settings_view.evaluate_script("window.zdToast && window.zdToast('Wallpaper picture removed.')");
            }
            "acct_backup" | "acct_restore" => {
                if let Some(id) = v["id"].as_u64() {
                    self.backup_password.insert(id as u32, v["password"].as_str().unwrap_or("").to_string());
                    self.backup_restore(id as u32, v["t"] == "acct_backup");
                }
            }
            "acct_reset" => {
                if let Some(id) = v["id"].as_u64() {
                    self.reset_account(id as u32);
                    let _ = self.settings_view.evaluate_script("window.zdToast && window.zdToast('Logged out. Scan the new code to link again.')");
                }
            }
            "acct_move" => {
                let (Some(id), Some(dir)) = (v["id"].as_u64(), v["dir"].as_i64()) else { return };
                let mut new = self.settings.clone();
                if let Some(i) = new.accounts.iter().position(|a| a.id == id as u32) {
                    let j = i as i64 + dir;
                    if j >= 0 && (j as usize) < new.accounts.len() {
                        new.accounts.swap(i, j as usize);
                    }
                }
                self.apply_settings(new, true);
            }
            "files" => {
                let kind = if v["kind"] == "js" { "js" } else { "css" };
                let scope = v["scope"].as_u64().map(|x| x as u32);
                let list = Self::custom_files_json(kind, scope);
                let _ = self.settings_view.evaluate_script(&format!("window.zdFiles({list})"));
            }
            "file_create" => {
                let kind = if v["kind"] == "js" { "js" } else { "css" };
                let scope = v["scope"].as_u64().map(|x| x as u32);
                let mut stem: String = v["name"].as_str().unwrap_or("").trim().chars().filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_').collect();
                if stem.is_empty() {
                    stem = "custom".into();
                }
                let dir = config::custom_dir(kind, scope);
                let _ = std::fs::create_dir_all(&dir);
                let path = dir.join(format!("{stem}.{kind}"));
                if !path.exists() {
                    let starter = if kind == "css" { "/* Your styles for WhatsApp Web */\n" } else { "// Your script for WhatsApp Web\n" };
                    let _ = std::fs::write(&path, starter);
                }
                let list = Self::custom_files_json(kind, scope);
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                let _ = self.settings_view.evaluate_script(&format!(
                    "window.zdFiles({list}); window.zdFile({}, {}, {})",
                    serde_json::json!(path.display().to_string()),
                    serde_json::json!(format!("{stem}.{kind}")),
                    serde_json::json!(text)
                ));
            }
            "file_read" => {
                let Some(path) = v["path"].as_str().and_then(safe) else { return };
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let _ = self.settings_view.evaluate_script(&format!(
                    "window.zdFile({}, {}, {})",
                    serde_json::json!(path.display().to_string()),
                    serde_json::json!(name),
                    serde_json::json!(text)
                ));
            }
            "file_save" => {
                let Some(path) = v["path"].as_str().and_then(safe) else { return };
                let _ = std::fs::write(&path, v["text"].as_str().unwrap_or(""));
                if v["apply"].as_bool().unwrap_or(false) {
                    let is_js = path.extension().and_then(|e| e.to_str()) == Some("js");
                    self.refresh_styles(is_js);
                }
            }
            "file_delete" => {
                if let Some(path) = v["path"].as_str().and_then(safe) {
                    let _ = std::fs::remove_file(&path);
                }
                let kind = if v["kind"] == "js" { "js" } else { "css" };
                let list = Self::custom_files_json(kind, v["scope"].as_u64().map(|x| x as u32));
                let _ = self.settings_view.evaluate_script(&format!("window.zdFiles({list})"));
                self.refresh_styles(false);
            }
            "open" => {
                let target = match v["what"].as_str() {
                    Some("downloads") => Some(self.settings.download_folder()),
                    Some("config") => Some(config::config_dir()),
                    Some("data") => Some(config::data_dir()),
                    Some("path") => v["path"].as_str().and_then(safe).and_then(|p| p.parent().map(|x| x.to_path_buf())),
                    _ => None,
                };
                if let Some(t) = target {
                    let _ = std::fs::create_dir_all(&t);
                    config::open_external(&t.display().to_string());
                }
            }
            "clear_cache" => {
                for a in &self.settings.accounts {
                    let prof = profile_dir(a.id);
                    let _ = std::fs::remove_dir_all(prof.join("WebKitCache"));
                    let _ = std::fs::remove_dir_all(prof.join("CacheStorage"));
                }
            }
            "restart" => {
                let _ = self.proxy.send_event(Ev::Restart);
            }
            "quit" => {
                let _ = self.proxy.send_event(Ev::Quit);
            }
            "key" => {
                let k = v["k"].as_str().unwrap_or("").to_string();
                self.handle_key(&k);
            }
            "phone" => {
                let n = v["n"].as_str().unwrap_or("").to_string();
                self.close_settings();
                self.open_phone(&n);
            }
            _ => {}
        }
    }

    /// Removes an account and everything it stored. Removing the last one leaves a fresh, empty account.
    fn remove_account(&mut self, id: u32) {
        let mut new = self.settings.clone();
        if !new.accounts.iter().any(|a| a.id == id) {
            return;
        }
        new.accounts.retain(|a| a.id != id);
        if new.accounts.is_empty() {
            new.accounts.push(Account { id: self.settings.next_account_id(), ..Default::default() });
        }
        if self.settings.selected == id {
            self.settings.selected = new.accounts[0].id;
        }
        // A native account also leaves the phone's "Linked devices" list.
        let native = self.views.get(&id).and_then(|v| v.native.as_ref()).map(|s| s.send(native::Cmd::Forget)).is_some();
        self.unload_account(id);
        self.apply_settings(new, true);
        if !self.demo {
            let dir = config::account_dir(id);
            config::mark_removed(id);
            std::thread::spawn(move || {
                // A native account first says goodbye to WhatsApp.
                std::thread::sleep(Duration::from_secs(if native { 10 } else { 2 }));
                let _ = std::fs::remove_dir_all(dir);
            });
        }
    }

    /// Logs an account out on this computer: wipes its stored WhatsApp data and
    /// shows a fresh code to link it again. Fixes a page stuck after logging out.
    fn reset_account(&mut self, id: u32) {
        if self.demo {
            return;
        }
        if matches!(self.views.get(&id).map(|v| &v.webview), Some(Page::Chromium(_))) {
            // Close the page, forget its profile (sign-in and all), and open it fresh.
            if let Some(v) = self.views.remove(&id) {
                self.stack.remove(&v.container);
                if let Page::Chromium(c) = v.webview {
                    c.close_and_wait();
                }
            }
            let _ = std::fs::remove_dir_all(chromium::profile_dir(id));
            if let Some(acc) = self.settings.account(id).cloned() {
                self.load_account(&acc);
            }
            self.show_selected();
            return;
        }
        if let Some(session) = self.views.get_mut(&id).and_then(|v| {
            v.status.unread = 0;
            v.status.needs_login = v.native.is_some();
            v.native.as_ref()
        }) {
            session.send(native::Cmd::Logout);
            self.render_rail();
            return;
        }
        if let Some(v) = self.views.get_mut(&id) {
            use webkit2gtk::{WebViewExt, WebsiteDataManagerExtManual, WebsiteDataTypes};
            v.status.unread = 0;
            v.status.title.clear();
            v.status.save(id);
            let Some(wv) = v.webview.webkit() else { return };
            let _ = v.webview.load_html("<html><body style='background:#000'></body></html>");
            if let Some(dm) = wv.website_data_manager() {
                let p = self.proxy.clone();
                dm.clear(WebsiteDataTypes::ALL, webkit2gtk::glib::TimeSpan(0), None::<&webkit2gtk::gio::Cancellable>, move |_| {
                    let _ = p.send_event(Ev::Menu(id, "reload_fresh".into()));
                });
            } else {
                let home = self.settings.account(id).map(|a| a.home_url()).unwrap_or(web::WHATSAPP);
                let _ = v.webview.load_url(home);
            }
        } else {
            let _ = std::fs::remove_dir_all(profile_dir(id));
        }
        self.render_rail();
    }

    fn bar_zoom(&self) -> f64 {
        self.settings.bar_size.clamp(0.8, 1.6)
    }

    /// Sizes the account bar and everything on it.
    fn apply_bar_size(&self) {
        let z = self.bar_zoom();
        self.rail_box.set_size_request((RAIL_W as f64 * z).round() as i32, -1);
        let _ = self.rail.zoom(z);
    }

    fn popover(&self, y: i32) -> gtk::Popover {
        let pop = gtk::Popover::new(Some(&self.rail.webview()));
        pop.style_context().add_class("zd");
        pop.set_position(gtk::PositionType::Right);
        // The bar's page is zoomed, so its positions are scaled to the widget's.
        let z = self.bar_zoom();
        pop.set_pointing_to(&gtk::gdk::Rectangle::new((58.0 * z) as i32, (y as f64 * z) as i32 - 4, 8, 8));
        pop.set_modal(true);
        pop.connect_closed(|p| {
            let p = p.clone();
            gtk::glib::idle_add_local_once(move || unsafe { p.destroy() });
        });
        pop
    }

    fn menu_button(&self, pop: &gtk::Popover, id: u32, act: &str, label: &str, class: Option<&str>) -> gtk::Button {
        let b = gtk::Button::with_label(label);
        b.set_relief(gtk::ReliefStyle::None);
        if let Some(l) = b.child().and_then(|c| c.downcast::<gtk::Label>().ok()) {
            l.set_xalign(0.0);
        }
        if let Some(c) = class {
            b.style_context().add_class(c);
        }
        let p = self.proxy.clone();
        let popc = pop.clone();
        let act = act.to_string();
        b.connect_clicked(move |_| {
            popc.popdown();
            let _ = p.send_event(Ev::Menu(id, act.clone()));
        });
        b
    }

    /// The right-click menu of an account in the bar.
    fn account_menu(&mut self, id: u32, y: i32) {
        let Some(acc) = self.settings.account(id).cloned() else { return };
        self.menu_y = y;
        let pop = self.popover(y);
        let bx = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let title = gtk::Label::new(Some(&acc.name));
        title.style_context().add_class("title");
        title.set_xalign(0.0);
        bx.pack_start(&title, false, false, 0);
        let loaded = self.views.contains_key(&id);
        if acc.is_native() {
            let mut items: Vec<(&str, &str, Option<&str>)> = vec![
                ("mute", if acc.notifications { "Mute notifications" } else { "Turn notifications on" }, None),
                ("toggle", if acc.enabled { "Turn off this account" } else { "Turn on this account" }, None),
            ];
            if loaded {
                items.push(("reset", "Log out and link again…", None));
            }
            items.push(("sep", "", None));
            items.push(("edit", "Rename or change colour…", None));
            items.push(("remove", "Remove from the bar…", Some("danger")));
            for (act, label, class) in items {
                if act == "sep" {
                    bx.pack_start(&gtk::Separator::new(gtk::Orientation::Horizontal), false, false, 4);
                    continue;
                }
                let b = self.menu_button(&pop, id, act, label, class);
                bx.pack_start(&b, false, false, 0);
            }
            pop.add(&bx);
            bx.show_all();
            pop.popup();
            return;
        }
        let mut items: Vec<(&str, &str, Option<&str>)> = vec![("show", "Show chats", None)];
        if loaded {
            items.push(("reload", "Reload", None));
        }
        items.push(("mute", if acc.notifications { "Mute notifications" } else { "Turn notifications on" }, None));
        items.push(("toggle", if acc.enabled { "Turn off this account" } else { "Turn on this account" }, None));
        items.push(("sep", "", None));
        items.push(("reset", acc.svc().reset_label, None));
        items.push(("edit", "Rename or change colour…", None));
        items.push(("remove", "Remove account…", Some("danger")));
        for (act, label, class) in items {
            if act == "sep" {
                bx.pack_start(&gtk::Separator::new(gtk::Orientation::Horizontal), false, false, 4);
                continue;
            }
            let b = self.menu_button(&pop, id, act, label, class);
            bx.pack_start(&b, false, false, 0);
        }
        pop.add(&bx);
        bx.show_all();
        pop.popup();
    }

    fn confirm_menu(&mut self, id: u32, act: &str, question: &str, detail: &str, yes: &str) {
        let pop = self.popover(self.menu_y);
        let bx = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let q = gtk::Label::new(Some(question));
        q.style_context().add_class("question");
        q.set_xalign(0.0);
        let d = gtk::Label::new(Some(detail));
        d.style_context().add_class("detail");
        d.set_xalign(0.0);
        d.set_line_wrap(true);
        d.set_max_width_chars(34);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        row.set_halign(gtk::Align::End);
        let cancel = self.menu_button(&pop, id, "none", "Cancel", None);
        let ok = self.menu_button(&pop, id, act, yes, Some("danger-fill"));
        row.pack_start(&cancel, false, false, 0);
        row.pack_start(&ok, false, false, 0);
        bx.pack_start(&q, false, false, 0);
        bx.pack_start(&d, false, false, 0);
        bx.pack_start(&row, false, false, 4);
        pop.add(&bx);
        bx.show_all();
        pop.popup();
    }

    fn menu_action(&mut self, id: u32, act: &str) {
        let name = self.settings.account(id).map(|a| a.name.clone()).unwrap_or_default();
        if act == "debugpaste" {
            if let Some(Page::Chromium(c)) = self.views.get(&id).map(|v| &v.webview) {
                c.debug_edit("paste");
                let p = self.proxy.clone();
                gtk::glib::timeout_add_local_once(Duration::from_millis(800), move || { let _ = p.send_event(Ev::Menu(id, "debugpaste2".into())); });
            }
            return;
        }
        if act == "debugpaste2" {
            if let Some(Page::Chromium(c)) = self.views.get(&id).map(|v| &v.webview) {
                gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD).set_text("");
                c.run_script("const f = document.getElementById('f'); f.select(); document.title = 'FIELD ' + f.value;");
                c.debug_edit("copy");
                let p = self.proxy.clone();
                gtk::glib::timeout_add_local_once(Duration::from_millis(800), move || { let _ = p.send_event(Ev::Menu(id, "debugpaste3".into())); });
            }
            return;
        }
        if act == "debugpaste3" {
            let t = gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD).wait_for_text().map(|t| t.to_string()).unwrap_or_default();
            eprintln!("CLIPBOARD-AFTER-COPY {t}");
            return;
        }
        if let Some(rest) = act.strip_prefix("backup:") {
            let (how, file) = rest.split_once(':').unwrap_or(("", ""));
            self.do_backup(id, how == "save", file);
            return;
        }
        if let Some(list) = act.strip_prefix("chats:") {
            if let Ok(v) = serde_json::from_str(list) {
                self.native_chats.insert(id, v);
                if (self.in_inbox || self.all_mode) && !self.locked {
                    self.hub_chats(id);
                }
            }
            return;
        }
        if let Some(msg) = act.strip_prefix("page:") {
            if let Some(pin) = msg.strip_prefix("unlock:") {
                self.unlock(pin);
            } else if let Some(m) = msg.strip_prefix("hub:") {
                self.hub_msg(m);
            } else if let Some(rest) = msg.strip_prefix("inbox:") {
                let (acc, chat) = rest.split_once(':').unwrap_or((rest, ""));
                if let Ok(acc) = acc.parse::<u32>() {
                    self.open_native_chat(acc, chat.to_string());
                }
            }
            return;
        }
        if let Some(rest) = act.strip_prefix("notify:") {
            // A button on a notification: "reply" opens the chat ready to type, "read" marks it read.
            let (what, nid) = rest.split_once(':').unwrap_or((rest, "0"));
            if what == "reply" {
                self.select(id);
                self.present();
            }
            if let Some(v) = self.views.get(&id) {
                let f = if what == "reply" { "__zdNotifyReply" } else { "__zdNotifyRead" };
                let _ = v.webview.evaluate_script(&format!("window.{f} && window.{f}({nid})"));
            }
            return;
        }
        if let Some(path) = act.strip_prefix("wallpaper:") {
            let src = PathBuf::from(path);
            let too_big = std::fs::metadata(&src).map(|m| m.len() > 25 * 1024 * 1024).unwrap_or(false);
            if too_big {
                let _ = self.settings_view.evaluate_script("window.zdToast && window.zdToast('That image is larger than 25 MB.')");
                return;
            }
            match image::open(&src) {
                Ok(img) => {
                    let resized = if img.width() > 1920 || img.height() > 1920 {
                        img.resize(1920, 1920, image::imageops::FilterType::Triangle)
                    } else {
                        img
                    };
                    let mut buf = std::io::Cursor::new(Vec::new());
                    let encoded = resized.to_rgb8().write_to(&mut buf, image::ImageFormat::Jpeg).is_ok();
                    let _ = std::fs::create_dir_all(config::data_dir());
                    let dst = config::wallpaper_path();
                    if encoded && config::write_private(&dst, buf.get_ref()).is_ok() {
                        let mut new = self.settings.clone();
                        new.wallpaper = "custom".into();
                        self.apply_settings(new, true);
                        let _ = self.settings_view.evaluate_script("window.zdToast && window.zdToast('Chat wallpaper updated.')");
                    } else {
                        let _ = self.settings_view.evaluate_script("window.zdToast && window.zdToast('Could not save that picture.')");
                    }
                }
                Err(_) => {
                    let _ = self.settings_view.evaluate_script("window.zdToast && window.zdToast('Could not open that image file.')");
                }
            }
            return;
        }
        if let Some(body) = act.strip_prefix("native:") {
            self.native_msg(id, body);
            return;
        }
        match act {
            "show" => self.select(id),
            "reload" => {
                if let Some(v) = self.views.get(&id) {
                    let _ = v.webview.reload();
                }
            }
            "reload_fresh" if !self.settings.account(id).map(|a| a.is_native()).unwrap_or(false) => {
                let home = self.settings.account(id).map(|a| a.home_url()).unwrap_or(web::WHATSAPP);
                if let Some(v) = self.views.get(&id) {
                    let _ = v.webview.load_url(home);
                }
            }
            "mute" | "toggle" => {
                let mut new = self.settings.clone();
                if let Some(a) = new.accounts.iter_mut().find(|a| a.id == id) {
                    if act == "mute" {
                        a.notifications = !a.notifications;
                    } else {
                        a.enabled = !a.enabled;
                    }
                }
                self.apply_settings(new, true);
            }
            "edit" => self.open_settings_page("accounts"),
            "reset" => self.confirm_menu(
                id,
                "reset_yes",
                &format!("Log {name} out?"),
                "Its WhatsApp login and stored chats on this computer are wiped, and a new code appears to link it again. Your chats stay on your phone.",
                "Log out",
            ),
            "reset_yes" => {
                self.reset_account(id);
                self.select(id);
            }
            "remove" => self.confirm_menu(
                id,
                "remove_yes",
                &format!("Remove {name}?"),
                "The account and everything it stored on this computer are deleted. Your chats stay on your phone.",
                "Remove",
            ),
            "remove_yes" => self.remove_account(id),
            _ => {}
        }
    }

    /// An account that needs calls (Teams by default): a Chromium page in its place, drawn inside
    /// this window. False when Chromium can't start (the account then uses the built-in engine).
    fn load_chromium(&mut self, acc: &Account) -> bool {
        let id = acc.id;
        let p = self.proxy.clone();
        let sink: chromium::Sink = Rc::new(move |e| {
            let _ = p.send_event(match e {
                chromium::PageEvent::Title(title) => Ev::Title { id, title },
                chromium::PageEvent::Notify { nid, title, body } => Ev::Notify { id, nid, title, body, sound: String::new() },
                chromium::PageEvent::Download(path, ok) => Ev::DownloadDone(path, ok),
                chromium::PageEvent::Key(k) => Ev::Key(k),
            });
        });
        let dark = !matches!(self.settings.theme, ThemeChoice::Light);
        let profile = chromium::profile_dir(id);
        // Development check: open another page instead (DARKHUB_CEF_URL).
        let test_url = std::env::var("DARKHUB_CEF_URL").ok().filter(|_| cfg!(debug_assertions));
        let url = test_url.as_deref().unwrap_or(acc.home_url());
        let Some(view) = chromium::View::new(url, &profile, dark, sink, self.live.clone(), acc.svc().sign_in) else {
            return false;
        };
        let container = gtk::Box::new(gtk::Orientation::Vertical, 0);
        container.set_hexpand(true);
        container.set_vexpand(true);
        container.pack_start(&view.widget, true, true, 0);
        self.stack.add_named(&container, &id.to_string());
        container.show_all();
        let z = self.settings.scale.clamp(0.5, 3.0) as f64;
        if (z - 1.0).abs() > f64::EPSILON {
            view.zoom(z);
        }
        let status = AccountStatus::default();
        self.views.insert(id, AccountView { webview: Page::Chromium(view), native: None, ready: false, _context: None, container, status, custom_js: String::new(), js_due: None });
        true
    }

    /// A native WhatsApp account: its own page here, connected straight to WhatsApp.
    fn load_native(&mut self, acc: &Account) {
        let id = acc.id;
        let container = gtk::Box::new(gtk::Orientation::Vertical, 0);
        container.set_hexpand(true);
        container.set_vexpand(true);
        self.stack.add_named(&container, &id.to_string());
        container.show();
        let mut context = Box::new(WebContext::new(None));
        let p = self.proxy.clone();
        let bg = self.pal.window;
        let built = WebViewBuilder::new_with_web_context(&mut context)
            .with_background_color((bg.r(), bg.g(), bg.b(), 255))
            .with_html(native_html(&self.pal, acc))
            .with_devtools(cfg!(debug_assertions))
            .with_ipc_handler(move |req| {
                let _ = p.send_event(Ev::Menu(id, format!("native:{}", req.body())));
            })
            .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:"))
            // Pictures, videos and voice messages play inside the chat from the account's own media folder.
            .with_custom_protocol("zdm".into(), {
                let media = config::account_dir(id).join("native").join("media");
                move |_, req| {
                    let range = req.headers().get("range").and_then(|v| v.to_str().ok());
                    let (status, headers, body) = native::serve_media(&media, &req.uri().to_string(), range);
                    let mut res = wry::http::Response::builder().status(status);
                    for (k, v) in headers {
                        res = res.header(k, v);
                    }
                    res.body(std::borrow::Cow::Owned(body)).unwrap_or_else(|_| wry::http::Response::new(std::borrow::Cow::Borrowed(&[][..])))
                }
            })
            .with_new_window_req_handler(|url, _| {
                // Web links, and email addresses and phone numbers written in messages.
                if ["http://", "https://", "mailto:", "tel:"].iter().any(|p| url.starts_with(p)) {
                    config::open_external(&url);
                }
                wry::NewWindowResponse::Deny
            })
            .build_gtk(&container);
        let Ok(webview) = built else {
            self.stack.remove(&container);
            return;
        };
        let _ = webview.zoom(self.settings.scale.clamp(0.5, 3.0) as f64);
        {
            // The composer underlines typos like the web accounts do.
            use webkit2gtk::{WebContextExt, WebViewExt};
            if let Some(ctx) = webview.webview().context() {
                ctx.set_spell_checking_enabled(self.settings.spellcheck);
                let langs: Vec<&str> = self.settings.spell_languages.iter().map(|x| x.as_str()).collect();
                ctx.set_spell_checking_languages(&langs);
            }
        }
        container.show_all();
        let session = if self.demo {
            None
        } else {
            let p = self.proxy.clone();
            let sink: native::Sink = Arc::new(move |u| {
                let ev = match u {
                    native::Update::Js(js) => Ev::NativeJs(id, js),
                    native::Update::Unread(count) => Ev::Unread { id, count },
                    // The unified inbox uses the whole list (unread ones included).
                    native::Update::UnreadChats(_) => return,
                    native::Update::Chats(list) => Ev::Menu(id, format!("chats:{list}")),
                    native::Update::NeedsLogin(needed) => Ev::Login { id, needed },
                    native::Update::Notify { nid, title, body, sound, .. } => Ev::Notify { id, nid, title, body, sound },
                };
                let _ = p.send_event(ev);
            });
            {
                let name = Some(self.settings.device_name.trim()).filter(|n| !n.is_empty()).unwrap_or(config::APP_NAME).to_string();
                Some(native::Session::start(config::account_dir(id).join("native"), name, sink))
            }
        };
        let status = AccountStatus { needs_login: session.is_some(), ..Default::default() };
        self.views.insert(id, AccountView { webview: Page::Web(webview), native: session, ready: false, _context: Some(context), container, status, custom_js: String::new(), js_due: None });
    }

    /// A message from a native account's page.
    fn native_msg(&mut self, id: u32, body: &str) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else { return };
        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        if v["t"] == "key" {
            self.handle_key(&s("k"));
            return;
        }
        if self.demo {
            if v["t"] == "ready" {
                self.native_demo(id);
            }
            return;
        }
        if cfg!(debug_assertions) && v["t"] == "debug" {
            eprintln!("native-debug {id}: {body}");
            return;
        }
        if cfg!(debug_assertions) && v["t"] == "ready" && std::env::var_os("DARKHUB_MEDIA_TEST").is_some() {
            // Development check: can the page play files from the account's media folder?
            if let Some(view) = self.views.get(&id) {
                let _ = view.webview.evaluate_script(r#"(() => { const rep = (o) => window.ipc.postMessage(JSON.stringify(Object.assign({t:"debug"}, o)));
                  const img = new Image(); img.onload = () => rep({tag: "img", ok: true, w: img.naturalWidth}); img.onerror = () => rep({tag: "img", ok: false});
                  img.src = "zdm://media/t.jpg";
                  for (const [tag, src] of [["video","zdm://media/t.mp4"],["audio","zdm://media/t.ogg"]]) {
                    fetch(src).then((r) => r.blob()).then((b) => { const e = document.createElement(tag); e.muted = true;
                      e.onloadedmetadata = () => { rep({via: "blob", tag, ok: true, dur: e.duration}); e.currentTime = 1.5; };
                      e.onseeked = () => rep({via: "blob", tag, seeked: e.currentTime});
                      e.onerror = () => rep({via: "blob", tag, ok: false, err: e.error && e.error.code});
                      e.src = URL.createObjectURL(b); document.body.appendChild(e); }, (err) => rep({via: "blob", tag, fetch: String(err)})); } })()"#);
            }
        }
        // Favourites chosen in this account's own chat list: kept with everyone's, and the inbox shows them.
        if v["t"] == "favorites" {
            let chats: Vec<String> = v["chats"].as_array().map(|l| l.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
            let list = merge_favorites(&self.settings.favorites, id, &chats);
            if list != self.settings.favorites {
                let mut new = self.settings.clone();
                new.favorites = list;
                self.apply_settings(new, true);
                self.hub_accounts();
            }
            return;
        }
        if v["t"] == "ready" {
            if let Some(view) = self.views.get_mut(&id) {
                view.ready = true;
            }
            let pending = self.pending_open.remove(&id);
            let favs = serde_json::json!(account_favorites(&self.settings.favorites, id));
            let wp = self.wallpaper_json();
            let glass = self.pal.glass;
            let amoled_glass = self.pal.amoled_glass;
            if let Some(view) = self.views.get(&id) {
                let _ = view.webview.evaluate_script(&format!("window.zdNative && zdNative.favorites && zdNative.favorites({favs})"));
                let _ = view.webview.evaluate_script(&format!(
                    "window.zdNative && (zdNative.glass && zdNative.glass({glass}, {amoled_glass}), zdNative.density({}), zdNative.chatOnly && zdNative.chatOnly({}), zdNative.sounds && zdNative.sounds({}), zdNative.wallpaper && zdNative.wallpaper({wp}))",
                    serde_json::json!(self.settings.density),
                    self.all_mode,
                    self.settings.chat_sounds
                ));
                if let Some(chat) = &pending {
                    let _ = view.webview.evaluate_script(&format!("window.zdNative && zdNative.openChat({})", serde_json::json!(chat)));
                }
            }
            if let Some(session) = self.views.get(&id).and_then(|a| a.native.as_ref()) {
                session.send(native::Cmd::Ready);
                if let Some(chat) = pending {
                    session.send(native::Cmd::Open(chat));
                }
            }
            return;
        }
        let Some(session) = self.views.get(&id).and_then(|a| a.native.as_ref()) else { return };
        let Some(cmd) = native::command(&v) else { return };
        session.send(cmd);
    }

    /// Sample chats for pictures of the window (`--screenshot`).
    fn native_demo(&self, id: u32) {
        let Some(v) = self.views.get(&id) else { return };
        if cfg!(debug_assertions) && std::env::var_os("DARKHUB_DEMO_LINK").is_some() {
            let st = serde_json::json!({ "state": "qr", "svg": native::qr_svg("2@demo-code-for-a-picture-only") });
            let _ = v.webview.evaluate_script(&format!("zdNative.status({st})"));
            return;
        }
        let now = config::now_secs() as i64;
        let chats = serde_json::json!([
            {"id":"1@s.whatsapp.net","name":"Maya","ts":now-120,"unread":2,"last":"See you at seven?","last_me":false,"pinned":true},
            {"id":"2@g.us","name":"Weekend hike","group":true,"ts":now-3600,"unread":5,"last":"I'll bring the map","last_me":true,"muted":true},
            {"id":"3@s.whatsapp.net","name":"Jonas","ts":now-90000,"unread":0,"last":"Thanks!","last_me":false,"marked":true},
            {"id":"4@g.us","name":"Old school friends","group":true,"ts":now-400000,"unread":1,"last":"Reunion photos 📷","last_me":false,"archived":true},
        ]);
        // A drawn picture for the sample photo (no real media in pictures of the window).
        const DEMO_PIC: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='640' height='400'%3E%3Cdefs%3E%3ClinearGradient id='g' x1='0' y1='0' x2='0' y2='1'%3E%3Cstop offset='0' stop-color='%23ff9a5a'/%3E%3Cstop offset='.6' stop-color='%23c2456e'/%3E%3Cstop offset='1' stop-color='%23302050'/%3E%3C/linearGradient%3E%3C/defs%3E%3Crect width='640' height='400' fill='url(%23g)'/%3E%3Ccircle cx='320' cy='250' r='70' fill='%23ffd27a'/%3E%3Crect y='290' width='640' height='110' fill='%23203a5a'/%3E%3C/svg%3E";
        let msgs = serde_json::json!({"chat":"1@s.whatsapp.net","name":"Maya","messages":[
            {"id":"a","me":false,"text":"Hey! Are we still on for *dinner* tonight?","ts":now-600,"sender":"","reactions":[{"e":"👍","n":1,"mine":true,"who":["You"]},{"e":"❤️","n":1,"mine":false,"who":["Maya"]}]},
            {"id":"b","me":true,"text":"Yes, the place by the river: https://example.org/menu","ts":now-500,"sender":"","status":3,
             "quote":{"id":"a","name":"Maya","text":"Hey! Are we still on for dinner tonight?"}},
            {"id":"d","me":false,"text":"","kind":"document","file":"Menu.pdf","ts":now-300,"sender":""},
            {"id":"v","me":false,"text":"","kind":"audio","secs":14,"ts":now-280,"sender":""},
            {"id":"p","me":false,"text":"Sunset at the lake","kind":"image","ts":now-270,"sender":"","thumb":DEMO_PIC},
            {"id":"w","me":true,"text":"The view from here","kind":"video","secs":37,"ts":now-250,"sender":"","status":3},
            {"id":"c","me":false,"text":"See you at seven?","ts":now-120,"sender":"","edited":true},
            {"id":"j","me":false,"text":"🎉😄","ts":now-90,"sender":""},
            {"id":"k","me":false,"kind":"location","text":"Riverside Café","ts":now-80,"sender":"","extra":{"lat":52.52,"lon":13.405,"name":"Riverside Café","address":"Spreeweg 4, Berlin"}},
            {"id":"l","me":false,"kind":"poll","text":"Which dessert?","ts":now-70,"sender":"","extra":{"options":[{"name":"Tiramisu","n":2,"who":["Maya","You"],"mine":true},{"name":"Cheesecake","n":1,"who":["Jonas"],"mine":false}],"multi":false,"voters":3,"can_vote":true}},
            {"id":"m","me":true,"text":"Menu: https://example.org/menu","ts":now-65,"sender":"","status":3,"starred":true,"extra":{"preview":{"url":"https://example.org/menu","title":"Riverside Café · Menu","desc":"Seasonal dishes and homemade desserts by the river."}}},
            {"id":"n","me":false,"kind":"contact","text":"Lena","ts":now-62,"sender":"","extra":{"contacts":[{"name":"Lena Fischer","phones":[{"shown":"+49 170 1234567","wa":"491701234567"}]}]}},
            {"id":"e","me":true,"text":"Perfect 🙌","ts":now-60,"sender":"","status":2},
        ]});
        let zoom_check = if cfg!(debug_assertions) && std::env::var_os("DARKHUB_DEMO_POLL").is_some() {
                ";setTimeout(() => { document.getElementById('moreBtn').click(); document.querySelector('#pop [data-menu=poll]').click(); \
                 document.querySelector('#pop .pq').value = 'Where shall we eat?'; const o = document.querySelectorAll('#pop .po'); o[0].value = 'Pizza'; o[1].value = 'Sushi'; }, 300)"
            } else if cfg!(debug_assertions) && std::env::var_os("DARKHUB_DEMO_PANEL").is_some() {
                // Development check of the details panel.
                ";setTimeout(() => { document.getElementById('cav').click(); zdNative.groupInfo({chat: '1@s.whatsapp.net', group: true, name: 'Maya', \
                 desc: 'Dinner club 🍝', ephemeral: 604800, members: [{id: 'a', name: 'Maya', admin: true, number: '+491701111111'}, \
                 {id: 'b', name: 'You', me: true, number: '+491702222222'}, {id: 'c', name: 'Jonas', number: '+491703333333'}]}); }, 300)"
            } else if cfg!(debug_assertions) && std::env::var_os("DARKHUB_DEMO_SWITCH").is_some() {
                // Development check of the quick switcher and the chat menu.
                ";setTimeout(() => { const c = document.querySelectorAll('#list .chat')[1]; const r = c.getBoundingClientRect(); \
                 c.dispatchEvent(new MouseEvent('contextmenu', {bubbles: true, cancelable: true, clientX: r.left + 120, clientY: r.top + 30})); \
                 setTimeout(() => { document.body.click(); zdNative.recording({on: true}); \
                   document.dispatchEvent(new KeyboardEvent('keydown', {key: 'k', ctrlKey: true, bubbles: true})); \
                   const t = document.getElementById('swText'); t.value = 'we'; t.dispatchEvent(new Event('input')); }, 150); }, 300)"
            } else if cfg!(debug_assertions) && std::env::var_os("DARKHUB_DEMO_FIND").is_some() {
                // Development check of the chat search, the filters and a draft.
                ";setTimeout(() => { zdNative.prefs({'draft:3@s.whatsapp.net': 'Let me check the photos'}); \
                 document.querySelector('#filters [data-f=people]').click(); document.getElementById('findBtn').click(); \
                 const f = document.getElementById('findText'); f.value = 'the'; f.dispatchEvent(new Event('input')); }, 300)"
            } else if cfg!(debug_assertions) && std::env::var_os("DARKHUB_DEMO_REACT").is_some() {
                // Development check of the right-click reaction menu.
                ";setTimeout(() => { const b = [...document.querySelectorAll('.msg')].find((x) => x.dataset.id === 'c'); const r = b.getBoundingClientRect(); \
                 b.dispatchEvent(new MouseEvent('contextmenu', {bubbles: true, cancelable: true, clientX: r.left + 40, clientY: r.top + 10})); \
                 if (location.hash !== '#menu') setTimeout(() => document.querySelector('#pop [data-more]').click(), 150); }, 300)"
            } else if cfg!(debug_assertions) && std::env::var_os("DARKHUB_DEMO_ZOOM").is_some() {
                // Development check of the picture viewer's Ctrl + wheel zoom.
                ";setTimeout(() => { const p = [...document.querySelectorAll('.msg')].find((b) => b.dataset.id === 'p').querySelector('.pic'); p.click(); \
                 setTimeout(() => { const v = document.getElementById('viewer'); for (let i = 0; i < 4; i++) v.dispatchEvent(new WheelEvent('wheel', {deltaY: -100, ctrlKey: true, clientX: 700, clientY: 420, bubbles: true, cancelable: true})); }, 200); }, 100)"
            } else { "" };
        // As a real account's page: without its own list when the unified list is beside it.
        let unified = self.all_mode;
        let _ = v.webview.evaluate_script(&format!(
            "zdNative.chatOnly({unified});zdNative.status({{state:'ready'}});zdNative.chats({chats});zdNative.openChat('1@s.whatsapp.net');zdNative.messages({msgs});zdNative.typing({{chat:'1@s.whatsapp.net',on:true,name:''}}){zoom_check}"
        ));
        if unified {
            let _ = self.unified.evaluate_script(&format!("window.hub && (hub.chats({id}, {chats}), hub.selected({id}, '1@s.whatsapp.net'))"));
        }
    }

    fn unload_account(&mut self, id: u32) {
        self.pending_open.remove(&id);
        if let Some(v) = self.views.remove(&id) {
            self.stack.remove(&v.container);
            let mut st = v.status.clone();
            st.pid = 0;
            st.unread = 0;
            if !self.demo {
                st.save(id);
            }
            drop(v);
        }
        if self.settings.selected == id {
            self.show_selected();
        }
    }

    fn show_selected(&mut self) {
        let id = self.settings.selected;
        self.rail_box.set_visible(!self.locked);
        let show_unified = self.all_mode && !self.locked && !self.in_settings;
        self.unified_box.set_visible(show_unified);
        if show_unified {
            let pos = self.paned.position();
            if !(220..=520).contains(&pos) {
                self.paned.set_position(UNIFIED_W);
            }
        }
        if self.locked {
            self.inbox_loaded = false;
            let _ = self.empty.load_html(&lock_html(&self.pal));
            self.stack.set_visible_child_name("empty");
            return;
        }
        if self.in_inbox && !self.in_settings {
            if self.inbox_loaded {
                self.hub_push();
            } else {
                // It asks for the accounts and chats once it's there ("ready").
                self.inbox_loaded = true;
                let _ = self.empty.load_html(&self.inbox_html());
            }
            self.stack.set_visible_child_name("empty");
            self.render_rail();
            return;
        }
        if self.in_settings {
            self.stack.set_visible_child_name("settings");
        } else if let Some(v) = self.views.get(&id) {
            v.container.show_all();
            self.stack.set_visible_child_name(&id.to_string());
            v.container.queue_draw();
        } else {
            let acc = self.settings.account(id).cloned();
            let (title, text) = match &acc {
                Some(a) if !a.enabled => (
                    format!("{} is turned off", a.name),
                    "Turn it on in Settings → Accounts to load its chats here.".to_string(),
                ),
                Some(a) => (format!("Loading {}…", a.name), "Your chats are on their way.".to_string()),
                None => ("No account".to_string(), "Add an account in Settings.".to_string()),
            };
            let html = placeholder_html(&self.pal, acc.as_ref(), &title, &text);
            self.inbox_loaded = false;
            let _ = self.empty.load_html(&html);
            self.stack.set_visible_child_name("empty");
        }
        self.render_rail();
    }

    fn select(&mut self, id: u32) {
        if self.settings.account(id).is_none() || self.locked {
            return;
        }
        self.in_inbox = false;
        self.settings.selected = id;
        self.in_settings = false;
        if let Some(acc) = self.settings.account(id).cloned() {
            self.load_account(&acc);
        }
        self.show_selected();
        // Remember the choice for next time without overwriting other changes.
        if !self.demo {
            let mut on_disk = Settings::load();
            if on_disk.selected != id && on_disk.account(id).is_some() {
                on_disk.selected = id;
                on_disk.save();
                self.settings_mtime = settings_mtime();
            }
        }
    }

    fn present(&self) {
        self.window.set_visible(true);
        self.window.set_minimized(false);
        self.window.set_focus();
    }

    fn unread(&self, id: u32) -> u32 {
        if self.demo {
            return self.demo_unread.get(&id).copied().unwrap_or(0);
        }
        self.views.get(&id).map(|v| v.status.unread).unwrap_or(0)
    }

    fn total_unread(&self) -> u32 {
        self.settings.accounts.iter().map(|a| self.unread(a.id)).sum()
    }

    fn state_json(&self) -> String {
        let p = &self.pal;
        let accounts: Vec<serde_json::Value> = self
            .settings
            .accounts
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let (bg, fg) = AVATARS[a.color % AVATARS.len()];
                serde_json::json!({
                    "id": a.id, "name": a.name, "initial": initial(&a.name), "index": i + 1,
                    "bg": hex(bg), "fg": hex(fg), "unread": self.unread(a.id),
                    "selected": a.id == self.settings.selected && !self.in_settings && !self.all_mode, "enabled": a.enabled,
                    "loaded": self.views.contains_key(&a.id),
                    "service": a.service,
                    "mark": a.svc().mark,
                    "mark_color": a.svc().color,
                    "label": a.svc().label,
                    "needs_login": self.views.get(&a.id).map(|v| v.status.needs_login).unwrap_or(false),
                })
            })
            .collect();
        serde_json::json!({
            "accounts": accounts,
            "can_add": self.settings.accounts.len() < config::MAX_ACCOUNTS,
            "settings_open": self.in_settings,
            "all_selected": self.all_mode && !self.in_settings,
            "total_unread": self.total_unread(),
            "glass": p.glass,
            "amoled_glass": p.amoled_glass,
            "colors": {
                "win": hex(p.window), "panel": hex(p.panel), "surface": hex(p.surface), "hover": hex(p.surface_hover),
                "active": hex(p.surface_active), "text": hex(p.text), "dim": hex(p.dim), "accent": hex(p.accent),
                "on": hex(p.on_accent), "outline": hex(p.outline),
            }
        })
        .to_string()
    }

    fn render_rail(&mut self) {
        let st = self.state_json();
        if st != self.rail_state {
            let _ = self.rail.evaluate_script(&format!("render({st})"));
            self.rail_state = st;
        }
        let total = self.total_unread();
        let title = if total > 0 { format!("({total}) {}", config::APP_NAME) } else { config::APP_NAME.to_string() };
        self.window.set_title(&title);
        let sig = (
            self.settings.accounts.iter().filter(|a| a.enabled).map(|a| (a.id, a.name.clone())).collect::<Vec<_>>(),
            total,
            self.settings.tray_unread_badge,
        );
        if sig != self.tray_sig {
            if let Some(t) = &self.tray {
                t.update(sig.0.clone(), sig.1, sig.2);
            }
            self.tray_sig = sig;
        }
    }

    fn reload_settings(&mut self) {
        let new = Settings::load();
        if new != self.settings {
            self.apply_settings(new, false);
        }
    }

    fn start_tray(&mut self) {
        if self.demo {
            return;
        }
        let p = self.proxy.clone();
        let wake: Waker = Arc::new(move || {
            let _ = p.send_event(Ev::Wake);
        });
        let names = self.settings.accounts.iter().filter(|a| a.enabled).map(|a| (a.id, a.name.clone())).collect();
        self.tray = Tray::start(self.tray_shared.clone(), wake, names, self.settings.tray_unread_badge);
        self.tray_sig = (Vec::new(), u32::MAX, false);
    }

    fn quit(&mut self) {
        self.save_window();
        let ids: Vec<u32> = self.views.keys().copied().collect();
        for id in ids {
            if let Some(v) = self.views.get(&id) {
                let mut st = v.status.clone();
                st.pid = 0;
                st.unread = 0;
                if !self.demo {
                    st.save(id);
                }
            }
        }
        if let Some(t) = self.tray.take() {
            t.stop();
        }
        if !self.demo {
            config::release_instance("main");
        }
    }

    /// Closes every page first and gives the browser engine a moment to finish saving
    /// (logins live in its databases), then exits. Exiting at once could lose a fresh login.
    fn begin_exit(&mut self, restart: bool) {
        if self.exit_at.is_some() {
            return;
        }
        self.quit();
        self.window.set_visible(false);
        let ids: Vec<u32> = self.views.keys().copied().collect();
        for id in ids {
            if let Some(v) = self.views.remove(&id) {
                self.stack.remove(&v.container);
                drop(v);
            }
        }
        self.restart = restart;
        self.exit_at = Some(Instant::now() + Duration::from_millis(if self.demo { 0 } else { 1200 }));
    }

    /// Native WhatsApp backup (`backup`) or restore: the account's link, chats and media in one
    /// .tar.gz file. The connection is stopped while the files are copied, then started again.
    fn backup_restore(&mut self, id: u32, backup: bool) {
        let Some(acc) = self.settings.account(id).cloned() else { return };
        if !acc.is_native() {
            return;
        }
        let action = if backup { gtk::FileChooserAction::Save } else { gtk::FileChooserAction::Open };
        let title = if backup { "Back up native WhatsApp" } else { "Restore native WhatsApp" };
        let dialog = gtk::FileChooserNative::new(Some(title), None::<&gtk::Window>, action, None, None);
        if backup {
            let locked = self.backup_password.get(&id).is_some_and(|p| !p.is_empty());
            dialog.set_current_name(&format!("DarkHub {} backup.{}", acc.name, if locked { "darkhub-backup" } else { "tar.gz" }));
            dialog.set_do_overwrite_confirmation(true);
        }
        let p = self.proxy.clone();
        dialog.connect_response(move |d, r| {
            if r == gtk::ResponseType::Accept
                && let Some(f) = d.filename() {
                    let _ = p.send_event(Ev::Menu(id, format!("backup:{}:{}", if backup { "save" } else { "load" }, f.display())));
                }
        });
        dialog.show();
        let keep = dialog.clone();
        dialog.connect_response(move |_, _| { let _ = &keep; });
    }

    fn do_backup(&mut self, id: u32, save: bool, file: &str) {
        let dir = config::account_dir(id);
        let Some(acc) = self.settings.account(id).cloned() else { return };
        // Stop the connection so the database is complete on disk.
        self.unload_account(id);
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_millis(1500) {
            while gtk::events_pending() {
                gtk::main_iteration();
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        let password = self.backup_password.remove(&id).unwrap_or_default();
        let result = if save { save_backup(&dir, file, &password) } else { restore_backup(&dir, file, &password) };
        self.load_account(&acc);
        self.show_selected();
        let msg = match (save, &result) {
            (true, Ok(())) if password.is_empty() => format!("Backed up to {file}. Keep it safe: it holds the account's link and chats."),
            (true, Ok(())) => format!("Backed up to {file}, locked with your password. Without the password it can't be opened."),
            (false, Ok(())) => "Restored. The account reconnects with the restored link and chats.".to_string(),
            (_, Err(e)) => e.clone(),
        };
        let _ = self.settings_view.evaluate_script(&format!("window.zdToast && window.zdToast({})", serde_json::json!(msg)));
    }

    /// App lock: hide everything behind the PIN screen.
    fn lock(&mut self) {
        if self.settings.lock_hash.is_empty() || self.demo || self.locked {
            return;
        }
        self.locked = true;
        self.show_selected();
    }

    fn unlock(&mut self, pin: &str) {
        if config::pin_hash(&self.settings.lock_salt, pin) == self.settings.lock_hash {
            self.locked = false;
            self.last_active = Instant::now();
            self.show_selected();
            // What arrived while locked.
            self.hub_push();
        } else {
            let _ = self.empty.evaluate_script("window.zdWrong && zdWrong()");
        }
    }

    /// The unified inbox (like Beeper): every chat of every account in one list. It's the phone
    /// app's inbox page, in this window's colours; the account bar on the left replaces its tabs.
    fn inbox_html(&self) -> String {
        hub_page(&self.pal, false)
    }

    /// Runs a call on the inbox pages that are showing (the full-page inbox, the unified chat list).
    fn hub_eval(&self, js: &str) {
        if self.in_inbox {
            let _ = self.empty.evaluate_script(js);
        }
        if self.all_mode {
            let _ = self.unified.evaluate_script(js);
        }
    }

    /// Unified chat on or off: the list beside the chats, and native pages without their own list.
    fn apply_unified(&self) {
        let show = self.all_mode && !self.locked && !self.in_settings;
        self.unified_box.set_visible(show);
        if show {
            let pos = self.paned.position();
            if !(220..=520).contains(&pos) {
                self.paned.set_position(UNIFIED_W);
            }
        }
        self.window.set_min_inner_size(Some(LogicalSize::new(if self.all_mode { MIN_W_UNIFIED } else { MIN_W }, MIN_H)));
        for v in self.views.values().filter(|v| v.native.is_some()) {
            let _ = v.webview.evaluate_script(&format!("window.zdNative && zdNative.chatOnly && zdNative.chatOnly({})", self.all_mode));
        }
    }

    /// Activates the top "All" selection: unified chats from every account beside the open chat.
    fn enter_all(&mut self) {
        if self.locked {
            return;
        }
        self.all_mode = true;
        self.in_settings = false;
        self.in_inbox = false;
        for acc in self.settings.accounts.clone() {
            if acc.enabled && acc.is_native() {
                self.load_account(&acc);
            }
        }
        // Make sure the right pane shows a native account ready for the selected chat.
        let sel_native = self.settings.account(self.settings.selected).is_some_and(|a| a.enabled && a.is_native());
        if !sel_native
            && let Some(first) = self.settings.accounts.iter().find(|a| a.enabled && a.is_native()).map(|a| a.id)
        {
            self.settings.selected = first;
        }
        self.apply_unified();
        self.hub_accounts();
        self.hub_login();
        let ids: Vec<u32> = self.native_chats.keys().copied().collect();
        for id in ids {
            self.hub_chats(id);
        }
        self.show_selected();
    }

    /// The accounts, with their unread counts, for the inbox page.
    fn hub_accounts(&self) {
        let list: Vec<serde_json::Value> = self
            .settings
            .accounts
            .iter()
            .filter(|a| a.enabled)
            .map(|a| {
                let (bg, _) = AVATARS[a.color % AVATARS.len()];
                let label = a.service_label();
                let mark: String = label.split_whitespace().filter_map(|w| w.chars().find(|c| c.is_alphanumeric())).take(2).collect();
                serde_json::json!({ "id": a.id, "name": a.name, "service": a.service, "label": label, "mark": mark,
                    "color": hex(bg), "native": a.is_native(), "unread": self.unread(a.id) })
            })
            .collect();
        let js = format!("window.hub && hub.accounts({}, [], {})", serde_json::Value::Array(list), serde_json::json!({ "battery": true, "desktop": true, "favorites": self.settings.favorites }));
        self.hub_eval(&js);
    }

    fn hub_chats(&self, id: u32) {
        let Some(list) = self.native_chats.get(&id) else { return };
        // Profile pictures come from the account's own media folder (the zdi:// scheme of this page).
        let list = list.to_string().replace("zdm://media/", &format!("zdi://a{id}/"));
        self.hub_eval(&format!("window.hub && hub.chats({id}, {list})"));
    }

    /// Everything the inbox pages show: accounts, links and every account's chats.
    fn hub_push(&self) {
        self.hub_accounts();
        self.hub_login();
        for id in self.native_chats.keys() {
            self.hub_chats(*id);
        }
    }

    fn hub_login(&self) {
        for (id, v) in &self.views {
            if v.native.is_some() {
                self.hub_eval(&format!("window.hub && hub.login({id}, {})", v.status.needs_login));
            }
        }
    }

    /// Switches to `acc` and opens `chat` inside it, queuing it if the native page is still loading.
    fn open_native_chat(&mut self, acc: u32, chat: String) {
        self.select(acc);
        if chat.is_empty() {
            return;
        }
        let is_ready = self.views.get(&acc).map(|v| v.ready).unwrap_or(false);
        if is_ready {
            self.pending_open.remove(&acc);
            if let Some(view) = self.views.get(&acc) {
                let _ = view.webview.evaluate_script(&format!("window.zdNative && zdNative.openChat({})", serde_json::json!(chat)));
                if let Some(session) = &view.native {
                    session.send(native::Cmd::Open(chat.clone()));
                }
            }
        } else {
            self.pending_open.insert(acc, chat.clone());
            // Also try immediately in case the page already loaded before the flag updated.
            if let Some(view) = self.views.get(&acc) {
                let _ = view.webview.evaluate_script(&format!("window.zdNative && zdNative.openChat({})", serde_json::json!(chat)));
            }
        }
        if self.all_mode {
            let _ = self.unified.evaluate_script(&format!("window.hub && hub.selected({acc}, {})", serde_json::json!(chat)));
        }
    }

    /// Messages from the inbox page.
    fn hub_msg(&mut self, body: &str) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else { return };
        let acc = v["account"].as_u64().map(|x| x as u32).unwrap_or(0);
        let chat = v["chat"].as_str().unwrap_or("").to_string();
        match v["t"].as_str().unwrap_or("") {
            "ready" => {
                self.hub_push();
                // Development check (DARKHUB_DEMO_INBOX=back): scroll, open a chat and come back; the
                // list must be where it was, and this must run only once.
                if cfg!(debug_assertions) && self.demo && v["pane"] == false && std::env::var_os("DARKHUB_DEMO_INBOX").is_some_and(|v| v == "back") {
                    eprintln!("inbox page started");
                    let _ = self.empty.evaluate_script("setTimeout(() => { const m = document.getElementById('main'); m.scrollTop = 3000; setTimeout(() => m.querySelectorAll('.row[data-chat]')[45].click(), 200); }, 250)");
                    let _ = self.rail.evaluate_script("setTimeout(() => window.ipc.postMessage(JSON.stringify({ t: 'inbox' })), 1000)");
                }
            }
            "open" => {
                self.open_native_chat(acc, chat);
                if cfg!(debug_assertions) && self.demo {
                    eprintln!("opened a chat of account {acc}, inbox showing: {}", self.in_inbox);
                }
            }
            // Right-click a chat: pin, mute, archive, mark read or unread — synced with the phone.
            "chat" => {
                let msg = serde_json::json!({ "t": "native", "a": "chat", "chat": chat, "action": v["action"], "hours": v["hours"] });
                if let (Some(session), Some(cmd)) = (self.views.get(&acc).and_then(|x| x.native.as_ref()), native::command(&msg)) {
                    session.send(cmd);
                }
            }
            // Profile pictures for the chats showing in the inbox.
            "avatars" => {
                let msg = serde_json::json!({ "t": "native", "a": "avatars", "ids": v["ids"] });
                if let (Some(session), Some(cmd)) = (self.views.get(&acc).and_then(|x| x.native.as_ref()), native::command(&msg)) {
                    session.send(cmd);
                }
            }
            // Mark all as read: every native account.
            "readAll" => {
                for v in self.views.values() {
                    if let (Some(session), Some(cmd)) = (v.native.as_ref(), native::command(&serde_json::json!({ "t": "native", "a": "readall" }))) {
                        session.send(cmd);
                    }
                }
            }
            "add" | "settings" => self.open_settings_page("accounts"),
            // Favourites changed in one inbox (the list beside the chat or the inbox page): kept, and
            // the other one shows them too.
            "favorites" => {
                let list: Vec<String> = v["list"].as_array().map(|l| l.iter().filter_map(|x| x.as_str().map(str::to_string)).take(200).collect()).unwrap_or_default();
                if list != self.settings.favorites {
                    let mut new = self.settings.clone();
                    new.favorites = list;
                    self.apply_settings(new, true);
                    self.hub_accounts();
                    // Each account's own chat list shows its favourites too.
                    for (id, view) in self.views.iter().filter(|(_, v)| v.native.is_some()) {
                        let favs = serde_json::json!(account_favorites(&self.settings.favorites, *id));
                        let _ = view.webview.evaluate_script(&format!("window.zdNative && zdNative.favorites && zdNative.favorites({favs})"));
                    }
                }
            }
            _ => {}
        }
    }

    fn handle_key(&mut self, k: &str) {
        if k == "l" {
            self.lock();
            return;
        }
        if k == "," {
            if self.in_settings {
                self.close_settings();
            } else {
                self.open_settings_page("appearance");
            }
        } else if k == "q" {
            let _ = self.proxy.send_event(Ev::Quit);
        } else if k == "r" {
            if let Some(v) = self.views.get(&self.settings.selected) {
                let _ = v.webview.reload();
            }
        } else if let Ok(n) = k.parse::<usize>()
            && let Some(a) = self.settings.accounts.get(n.saturating_sub(1)).cloned() {
                self.select(a.id);
            }
    }

    fn open_phone(&mut self, raw: &str) {
        let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
        if digits.len() < 6 {
            return;
        }
        // Use the selected account if it's WhatsApp, otherwise the first WhatsApp account.
        let sel = self.settings.account(self.settings.selected).filter(|a| a.is_whatsapp() && a.enabled).map(|a| a.id);
        let Some(id) = sel.or_else(|| self.settings.accounts.iter().find(|a| a.is_whatsapp() && a.enabled).map(|a| a.id)) else { return };
        self.select(id);
        if let Some(v) = self.views.get(&id) {
            let _ = v.webview.load_url(&format!("https://web.whatsapp.com/send?phone={digits}"));
        }
    }

    /// Remembers the window's size for next time (without overwriting other changes).
    fn save_window(&mut self) {
        if self.demo {
            return;
        }
        let max = self.window.is_maximized();
        let size = self.window.inner_size().to_logical::<f64>(self.window.scale_factor());
        let mut disk = Settings::load();
        disk.window_maximized = max;
        if !max && size.width > 300.0 && size.height > 300.0 {
            disk.window_width = size.width;
            disk.window_height = size.height;
        }
        disk.save();
        self.settings.window_maximized = disk.window_maximized;
        self.settings.window_width = disk.window_width;
        self.settings.window_height = disk.window_height;
        if let Ok(mut l) = self.live.write() {
            *l = self.settings.clone();
        }
        self.settings_mtime = settings_mtime();
    }

    /// Commands from the settings window, the tray and a second start of the app.
    /// Returns true when the app should quit.
    fn poll(&mut self) -> bool {
        if self.last_poll.elapsed() < Duration::from_millis(500) {
            return false;
        }
        self.last_poll = Instant::now();
        let now = Instant::now();
        // App lock after being away from the window for a while.
        if self.window.is_focused() {
            self.last_active = now;
        } else if self.settings.lock_idle > 0 && !self.locked && !self.settings.lock_hash.is_empty()
            && now.duration_since(self.last_active) > Duration::from_secs(self.settings.lock_idle as u64 * 60)
        {
            self.lock();
        }
        let due: Vec<u32> = self.views.iter().filter(|(_, v)| v.js_due.map(|t| now >= t).unwrap_or(false)).map(|(id, _)| *id).collect();
        for id in due {
            // Read the files fresh, so edits apply on the next reload without restarting.
            let js = if self.settings.custom_js && !self.demo { web::custom_files(&self.settings, id, "js") } else { String::new() };
            if let Some(v) = self.views.get_mut(&id) {
                v.js_due = None;
                v.custom_js = js;
                if !v.custom_js.trim().is_empty() {
                    let _ = v.webview.evaluate_script(&format!("try {{ {} \n}} catch (e) {{ console.error('custom script', e); }}", v.custom_js));
                }
            }
        }
        if self.demo {
            return false;
        }
        let due: Vec<u32> = self.pending_load.iter().filter(|(_, t)| Instant::now() >= *t).map(|(id, _)| *id).collect();
        if !due.is_empty() {
            self.pending_load.retain(|(id, _)| !due.contains(id));
            for id in due {
                if let Some(acc) = self.settings.account(id).cloned() {
                    self.load_account(&acc);
                }
            }
            self.show_selected();
        }
        let mut quit = false;
        // Tray
        let actions: Vec<TrayAction> = self.tray_shared.lock().map(|mut s| std::mem::take(&mut s.actions)).unwrap_or_default();
        for a in actions {
            match a {
                TrayAction::Show => self.present(),
                TrayAction::OpenAccount(id) => {
                    self.select(id);
                    self.present();
                }
                TrayAction::Quit => quit = true,
            }
        }
        // Main-window commands
        if let Some(cmd) = config::take_instance_command("main") {
            match cmd.as_str() {
                "quit" => quit = true,
                _ => self.present(),
            }
        }
        // Settings changed on disk
        let m = settings_mtime();
        if m != self.settings_mtime {
            self.settings_mtime = m;
            self.reload_settings();
        }
        // Per-account commands
        for acc in self.settings.accounts.clone() {
            let path = config::command_path(acc.id);
            let Ok(cmd) = std::fs::read_to_string(&path) else { continue };
            let _ = std::fs::remove_file(&path);
            let cmd = cmd.trim();
            if cmd == "show" {
                self.select(acc.id);
                self.present();
            } else if cmd == "reload" {
                if let Some(v) = self.views.get(&acc.id) {
                    let _ = v.webview.reload();
                }
            } else if cmd == "quit" {
                self.unload_account(acc.id);
                self.render_rail();
            } else if let Some(url) = cmd.strip_prefix("open ") {
                self.select(acc.id);
                if url.starts_with("https://web.whatsapp.com/")
                    && let Some(v) = self.views.get(&acc.id) {
                        let _ = v.webview.load_url(url);
                    }
                self.present();
            }
        }
        quit
    }

    fn take_screenshot(&mut self) {
        use webkit2gtk::{SnapshotOptions, SnapshotRegion, WebViewExt};
        let chat = if self.in_settings { self.settings_view.webview() } else if self.in_inbox { self.empty.webview() } else { match self.views.get(&self.settings.selected) {
            Some(v) => v.webview.webkit().unwrap_or_else(|| self.empty.webview()),
            None => self.empty.webview(),
        } };
        let parts = self.shot_parts.clone();
        self.rail.webview().snapshot(SnapshotRegion::Visible, SnapshotOptions::NONE, None::<&gtk::gio::Cancellable>, move |r| {
            let mut p = parts.borrow_mut();
            match r {
                Ok(s) => p.0 = Some(s),
                Err(e) => p.2 = Some(e.to_string()),
            }
        });
        if self.unified_box.is_visible() {
            let pane = self.shot_pane.clone();
            self.unified.webview().snapshot(SnapshotRegion::Visible, SnapshotOptions::NONE, None::<&gtk::gio::Cancellable>, move |r| {
                if let Ok(s) = r {
                    *pane.borrow_mut() = Some(s);
                }
            });
        }
        let parts = self.shot_parts.clone();
        chat.snapshot(SnapshotRegion::Visible, SnapshotOptions::NONE, None::<&gtk::gio::Cancellable>, move |r| {
            let mut p = parts.borrow_mut();
            match r {
                Ok(s) => p.1 = Some(s),
                Err(e) => p.2 = Some(e.to_string()),
            }
        });
    }

    fn save_screenshot(&self, path: &PathBuf) -> Result<(), String> {
        let parts = self.shot_parts.borrow();
        let rail = cairo::ImageSurface::try_from(parts.0.clone().ok_or("no rail picture")?).map_err(|_| "rail picture isn't an image")?;
        let chat = cairo::ImageSurface::try_from(parts.1.clone().ok_or("no chat picture")?).map_err(|_| "chat picture isn't an image")?;
        let pane = self.shot_pane.borrow().clone().and_then(|s| cairo::ImageSurface::try_from(s).ok());
        let pw = pane.as_ref().map(|p| p.width()).unwrap_or(0);
        let (rw, rh, cw, ch) = (rail.width(), rail.height(), chat.width(), chat.height());
        let (w, h) = (rw + pw + cw, rh.max(ch));
        let mut out = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).map_err(|e| e.to_string())?;
        {
            let cr = cairo::Context::new(&out).map_err(|e| e.to_string())?;
            let bg = self.pal.window;
            cr.set_source_rgb(bg.r() as f64 / 255.0, bg.g() as f64 / 255.0, bg.b() as f64 / 255.0);
            cr.paint().map_err(|e| e.to_string())?;
            cr.set_source_surface(&rail, 0.0, 0.0).map_err(|e| e.to_string())?;
            cr.paint().map_err(|e| e.to_string())?;
            if let Some(p) = &pane {
                cr.set_source_surface(p, rw as f64, 0.0).map_err(|e| e.to_string())?;
                cr.paint().map_err(|e| e.to_string())?;
            }
            cr.set_source_surface(&chat, (rw + pw) as f64, 0.0).map_err(|e| e.to_string())?;
            cr.paint().map_err(|e| e.to_string())?;
        }
        out.flush();
        let stride = out.stride() as usize;
        let data = out.data().map_err(|e| e.to_string())?;
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            for x in 0..w as usize {
                let i = y * stride + x * 4;
                let (b, g, r, a) = (data[i], data[i + 1], data[i + 2], data[i + 3]);
                let un = |c: u8| if a == 0 { 0 } else { ((c as u32 * 255 + a as u32 / 2) / a as u32).min(255) as u8 };
                rgba.extend_from_slice(&[un(r), un(g), un(b), a]);
            }
        }
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        image::save_buffer(path, &rgba, w as u32, h as u32, image::ColorType::Rgba8).map_err(|e| e.to_string())
    }
}

/// The browser engine's version as one number (2.54 -> 2054).
fn engine_version() -> u32 {
    // SAFETY: plain getters with no arguments.
    unsafe { webkit2gtk::ffi::webkit_get_major_version() * 1000 + webkit2gtk::ffi::webkit_get_minor_version() }
}

/// An account's browser profile. The regular build and the AppImage carry different versions
/// of the browser engine; an older engine opening data a newer one wrote can lose the login,
/// so an older engine gets a folder of its own instead of touching the newer one's.
fn profile_dir(id: u32) -> PathBuf {
    let base = config::account_dir(id);
    let main = base.join("profile");
    let marker = main.join(".engine-version");
    let current = engine_version();
    let written = std::fs::read_to_string(&marker).ok().and_then(|t| t.trim().parse::<u32>().ok());
    match written {
        Some(w) if w > current => base.join(format!("profile-webkit-{}.{}", current / 1000, current % 1000)),
        _ => {
            let _ = std::fs::create_dir_all(&main);
            if written.map(|w| w < current).unwrap_or(true) {
                let _ = std::fs::write(&marker, current.to_string());
            }
            main
        }
    }
}

fn settings_mtime() -> Option<SystemTime> {
    std::fs::metadata(config::config_dir().join("settings.json")).and_then(|m| m.modified()).ok()
}

pub fn run(select: Option<u32>, screenshot: Option<PathBuf>, hidden: bool) -> Result<(), Box<dyn std::error::Error>> {
    let demo = screenshot.is_some();
    if !demo && config::instance_running("main") {
        // Already running: bring it forward (on the asked-for account) instead.
        match select {
            Some(id) => config::send_command(id, "show"),
            None => config::send_instance("main", "present"),
        }
        return Ok(());
    }
    let (mut settings, demo_unread) = if demo {
        demo_settings()
    } else {
        let s = Settings::load();
        (s, HashMap::new())
    };
    if settings.accounts.is_empty() {
        settings.accounts.push(Account::default());
    }
    if !demo && !config::config_dir().join("settings.json").exists() {
        settings.save();
    }
    if let Some(id) = select
        && settings.account(id).is_some() {
            settings.selected = id;
        }
    if settings.account(settings.selected).is_none() {
        settings.selected = settings.accounts[0].id;
    }
    if !demo {
        config::claim_instance("main");
        web::apply_proxy(&settings);
        let _ = std::fs::remove_file(config::instance_command_path("main"));
    }
    if !settings.hardware_acceleration {
        // SAFETY: set before the browser engine starts.
        unsafe { std::env::set_var("WEBKIT_DISABLE_COMPOSITING_MODE", "1") };
    }
    let pal = palette_for(&settings);

    // The app's own name for the desktop (taskbar, window switcher) instead of the program file's.
    gtk::glib::set_prgname(Some(config::APP_ID));
    gtk::glib::set_application_name(config::APP_NAME);
    let event_loop = EventLoopBuilder::<Ev>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let start_hidden = !demo && hidden && settings.tray_icon;
    // Development check: pictures at other window sizes (DARKHUB_SHOT_SIZE=640x480).
    let shot_size = std::env::var("DARKHUB_SHOT_SIZE").ok().filter(|_| cfg!(debug_assertions)).and_then(|s| {
        let (a, b) = s.split_once('x')?;
        Some((a.parse::<f64>().ok()?, b.parse::<f64>().ok()?))
    });
    let (w, h) = if demo { shot_size.unwrap_or((1280.0, 820.0)) } else { (settings.window_width.clamp(560.0, 7680.0), settings.window_height.clamp(460.0, 4320.0)) };
    let window = WindowBuilder::new()
        .with_window_icon(crate::appicon::window_icon())
        .with_title(config::APP_NAME)
        .with_inner_size(LogicalSize::new(w, h))
        .with_maximized(!demo && settings.window_maximized)
        .with_min_inner_size(LogicalSize::new(if settings.unified && !demo { MIN_W_UNIFIED } else { MIN_W }, MIN_H))
        .with_focused(!demo)
        .with_visible(!start_hidden)
        .build(&event_loop)?;

    let vbox = window.default_vbox().ok_or("no window box")?;
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    vbox.pack_start(&row, true, true, 0);
    let rail_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    rail_box.set_size_request(RAIL_W, -1);
    row.pack_start(&rail_box, false, false, 0);
    // Unified chat ("All"): a resizable split view so the chat list NEVER stretches over the open chat.
    let paned = gtk::Paned::new(gtk::Orientation::Horizontal);
    paned.set_hexpand(true);
    paned.set_vexpand(true);
    paned.set_position(unified_width(w as i32, RAIL_W));
    let unified_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    unified_box.set_size_request(UNIFIED_MIN_W, -1);
    paned.pack1(&unified_box, false, true);
    let stack = gtk::Stack::new();
    // Instant switching avoids WebKitGTK crossfade repaint glitches when opening a chat from the unified inbox.
    stack.set_transition_type(gtk::StackTransitionType::None);
    let css = gtk::CssProvider::new();
    let _ = css.load_from_data(popover_css(&pal).as_bytes());
    if let Some(screen) = gtk::gdk::Screen::default() {
        gtk::StyleContext::add_provider_for_screen(&screen, &css, gtk::STYLE_PROVIDER_PRIORITY_USER);
    }
    stack.set_hexpand(true);
    stack.set_vexpand(true);
    paned.pack2(&stack, true, false);
    row.pack_start(&paned, true, true, 0);
    row.show_all();

    let bg = pal.window;
    let p_rail = proxy.clone();
    let rail = WebViewBuilder::new()
        .with_background_color((bg.r(), bg.g(), bg.b(), 255))
        .with_html(rail_html("{\"accounts\":[],\"colors\":{}}"))
        .with_ipc_handler(move |req| {
            let _ = p_rail.send_event(Ev::Rail(req.body().clone()));
        })
        .build_gtk(&rail_box)?;
    rail_box.show_all();

    let empty_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    stack.add_named(&empty_box, "empty");
    let p_empty = proxy.clone();
    let empty = WebViewBuilder::new()
        .with_background_color((bg.r(), bg.g(), bg.b(), 255))
        .with_html(placeholder_html(&pal, None, "", ""))
        .with_navigation_handler(own_page)
        // The lock screen and the unified inbox are drawn here too.
        .with_ipc_handler(move |req| {
            let _ = p_empty.send_event(Ev::Menu(0, format!("page:{}", req.body())));
        })
        // The inbox's profile pictures: zdi://a<account>/<file>, from that account's media folder.
        .with_custom_protocol("zdi".into(), |_, req| inbox_media(&req.uri().to_string()))
        .build_gtk(&empty_box)?;
    empty_box.show_all();

    let p_uni = proxy.clone();
    let unified = WebViewBuilder::new()
        .with_background_color((bg.r(), bg.g(), bg.b(), 255))
        .with_html(unified_html(&pal))
        .with_navigation_handler(own_page)
        .with_ipc_handler(move |req| {
            let _ = p_uni.send_event(Ev::Menu(0, format!("page:{}", req.body())));
        })
        .with_custom_protocol("zdi".into(), |_, req| inbox_media(&req.uri().to_string()))
        .build_gtk(&unified_box)?;
    unified_box.show_all();
    unified_box.set_visible(settings.unified);

    let settings_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    stack.add_named(&settings_box, "settings");
    let p_set = proxy.clone();
    let settings_view = WebViewBuilder::new()
        .with_background_color((bg.r(), bg.g(), bg.b(), 255))
        .with_html(include_str!("settings.html"))
        .with_navigation_handler(own_page)
        .with_ipc_handler(move |req| {
            let _ = p_set.send_event(Ev::Settings(req.body().clone()));
        })
        .build_gtk(&settings_box)?;
    let _ = settings_view.zoom(settings.scale.clamp(0.5, 3.0) as f64);
    settings_box.show_all();
    let live = Arc::new(RwLock::new(settings.clone()));

    let all_mode = settings.unified;
    let mut shell = Shell {
        settings,
        pal,
        window,
        stack,
        rail,
        empty,
        settings_view,
        rail_box: rail_box.clone(),
        in_settings: false,
        pending_load: Vec::new(),
        exit_at: None,
        restart: false,
        css,
        menu_y: 0,
        live,
        dicts: find_dictionaries(),
        views: HashMap::new(),
        proxy: proxy.clone(),
        demo,
        demo_unread,
        tray: None,
        tray_shared: SharedTray::default(),
        tray_sig: (Vec::new(), u32::MAX, false),
        settings_mtime: settings_mtime(),
        last_poll: Instant::now(),
        rail_state: String::new(),
        shot: screenshot,
        shot_parts: Rc::new(RefCell::new((None, None, None))),
        shot_pane: Rc::new(RefCell::new(None)),
        shot_requested: false,
        started: Instant::now(),
        locked: false,
        last_active: Instant::now(),
        in_inbox: false,
        inbox_loaded: false,
        native_chats: HashMap::new(),
        unified,
        unified_box: unified_box.clone(),
        paned,
        all_mode,
        backup_password: HashMap::new(),
        pending_open: HashMap::new(),
    };
    // Load the selected account first so its chats appear soonest, then the rest.
    if let Some(acc) = shell.settings.account(shell.settings.selected).cloned() {
        shell.load_account(&acc);
    }
    if shell.settings.lock_on_start && !shell.settings.lock_hash.is_empty() && !demo {
        shell.lock();
    }
    // Development check: a picture of the inbox with sample chats (DARKHUB_DEMO_INBOX=1), or of the
    // list beside the chat (with DARKHUB_DEMO_UNIFIED=1).
    if cfg!(debug_assertions) && demo && (std::env::var_os("DARKHUB_DEMO_INBOX").is_some() || shell.settings.unified) {
        let now = config::now_secs() as i64;
        let names = ["Maya", "Weekend hike", "Jonas", "Lena Fischer", "Book club", "Omar", "Grandma", "Football Tuesday", "Priya", "Landlord"];
        let last = ["See you at seven?", "I'll bring the map", "Thanks!", "", "Chapter 4 by Friday", "On my way", "Call me when you can", "Who has the ball?", "Photo", "The plumber comes at 9"];
        let chats: Vec<serde_json::Value> = (0..600usize).map(|i| serde_json::json!({
            "id": format!("{i}@{}", if [1, 4, 7].contains(&(i % 10)) { "g.us" } else { "s.whatsapp.net" }),
            "name": if i < 10 { names[i].to_string() } else { format!("{} {}", names[i % 10], i / 10 + 1) },
            "ts": now - 120 - (i as i64) * 5400, "unread": if i % 7 == 0 { i % 4 + 1 } else { 0 }, "last": last[i % 10], "empty": last[i % 10].is_empty(),
            "last_me": i % 3 == 1, "pinned": i == 0, "muted": i % 10 == 7,
        })).collect();
        shell.native_chats.insert(6, serde_json::Value::Array(chats));
        shell.settings.favorites = vec!["6|0@s.whatsapp.net".into(), "6|4@g.us".into(), "6|6@s.whatsapp.net".into()];
        shell.in_inbox = std::env::var_os("DARKHUB_DEMO_INBOX").is_some();
        shell.show_selected();
    }
    // Development check: a picture of a settings page (DARKHUB_DEMO_SETTINGS=network).
    if let Some(page) = std::env::var("DARKHUB_DEMO_SETTINGS").ok().filter(|_| cfg!(debug_assertions) && demo) {
        shell.open_settings_page(&page);
    }
    if shell.settings.open_on_start || shell.settings.unified {
        for acc in shell.settings.accounts.clone() {
            if shell.settings.open_on_start || acc.is_native() {
                shell.load_account(&acc);
            }
        }
    }
    if shell.settings.tray_icon {
        shell.start_tray();
    }
    shell.apply_bar_size();
    shell.show_selected();
    // The account bar may finish loading after the first render; render again shortly.
    let mut rerender_at = Some(Instant::now() + Duration::from_millis(700));

    // The desktop asks programs to quit (logging off, shutting down): save logins first.
    {
        let p = proxy.clone();
        if let Ok(mut signals) = signal_hook::iterator::Signals::new([signal_hook::consts::SIGTERM, signal_hook::consts::SIGINT, signal_hook::consts::SIGHUP]) {
            std::thread::spawn(move || {
                if signals.forever().next().is_some() {
                    let _ = p.send_event(Ev::Quit);
                }
            });
        }
    }

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(400));
        if let Some(at) = shell.exit_at {
            if Instant::now() >= at {
                if shell.restart {
                    // Start the new copy once this one has fully gone.
                    let exe = config::program_path();
                    let _ = std::process::Command::new("sh").arg("-c").arg("sleep 1; exec \"$0\"").arg(exe).spawn();
                }
                // Chromium pages save their cookies and storage before DarkHub goes.
                chromium::shutdown();
                *control_flow = ControlFlow::Exit;
                return;
            }
            *control_flow = ControlFlow::WaitUntil(at);
        }
        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                if !shell.demo && shell.settings.close_behavior == CloseBehavior::Background && shell.tray.is_some() {
                    shell.save_window();
                    shell.window.set_visible(false);
                } else {
                    shell.begin_exit(false);
                }
            }
            Event::UserEvent(Ev::Notify { id, nid, title, body, sound: chat_sound }) => {
                if let Some(acc) = shell.settings.account(id)
                    && acc.notifications {
                        let name = acc.name.clone();
                        let native = acc.is_native();
                        let sound = if chat_sound.is_empty() { acc.sound.clone() } else { chat_sound };
                        // While locked, notifications don't show who wrote or what.
                        let mut s = shell.settings.clone();
                        if shell.locked {
                            s.notify_name = false;
                            s.notify_preview = false;
                        }
                        let actions: &[(&str, &str)] = if shell.locked { &[] } else if native { &[("reply", "Reply"), ("read", "Mark as read")] } else { &[("reply", "Reply")] };
                        if let Some(handle) = web::notify(&s, &name, &title, &body, &sound, actions) {
                            // Clicking the notification opens that account and the chat it is about.
                            let p = shell.proxy.clone();
                            std::thread::spawn(move || {
                                handle.wait_for_action(|action| {
                                    if action == "default" || action == "__default" {
                                        let _ = p.send_event(Ev::NotifyClick { id, nid });
                                    } else if action == "reply" || action == "read" {
                                        let _ = p.send_event(Ev::Menu(id, format!("notify:{action}:{nid}")));
                                    }
                                });
                            });
                        }
                    }
            }
            Event::UserEvent(Ev::NotifyClick { id, nid }) => {
                if shell.locked {
                    shell.present();
                    return;
                }
                shell.select(id);
                shell.present();
                if let Some(v) = shell.views.get(&id) {
                    let _ = v.webview.evaluate_script(&format!("window.__zdNotifyClick && window.__zdNotifyClick({nid})"));
                }
            }
            Event::UserEvent(Ev::PageLoaded(id)) => {
                if cfg!(debug_assertions) && std::env::var_os("DARKHUB_PROBE").is_some() {
                    // Development check: which calling features does the page see?
                    if let Some(v) = shell.views.get(&id) {
                        let _ = v.webview.evaluate_script(r#"setTimeout(async () => { const r = { rtc: typeof RTCPeerConnection, gum: !!(navigator.mediaDevices && navigator.mediaDevices.getUserMedia),
                          gdm: !!(navigator.mediaDevices && navigator.mediaDevices.getDisplayMedia), enum: !!(navigator.mediaDevices && navigator.mediaDevices.enumerateDevices),
                          ms: typeof MediaSource, ac: typeof AudioContext, aw: typeof AudioWorkletNode, st: typeof RTCRtpScriptTransform, ua: navigator.userAgent.slice(0, 60) };
                          try { const pc = new RTCPeerConnection(); pc.addTransceiver("audio"); pc.addTransceiver("video"); const o = await pc.createOffer(); r.offer = o.sdp.length; r.codecs = (o.sdp.match(/a=rtpmap:\d+ ([A-Za-z0-9]+)/g) || []).map((x) => x.split(" ")[1]).filter((v, i, a) => a.indexOf(v) === i).join(","); pc.close(); } catch (e) { r.offerErr = String(e); }
                          try { const d = await navigator.mediaDevices.enumerateDevices(); r.devices = d.map((x) => x.kind).join(","); } catch (e) { r.devErr = String(e); }
                          document.title = "PROBE " + JSON.stringify(r);
                          const d = document.createElement("div"); d.setAttribute("role", "dialog");
                          d.innerHTML = "<h2>Something went wrong</h2><p>You can't receive or make calls right now. Please try again by restarting the app.</p><button>Cancel</button><button>Restart</button>";
                          let cancelled = false; d.querySelector("button").onclick = () => { cancelled = true; d.remove(); };
                          document.body.appendChild(d);
                          setTimeout(() => { document.title = "PROBE " + JSON.stringify({ dialogGone: !document.body.contains(d), cancelled, note: !!document.getElementById("zd-calls-note") }); }, 1500);
                          }, 500)"#);
                    }
                }
                if shell.settings.custom_js && !shell.demo
                    && let Some(v) = shell.views.get_mut(&id) {
                        v.js_due = Some(Instant::now() + Duration::from_secs(3));
                    }
            }
            Event::UserEvent(Ev::Title { id, title }) => {
                if cfg!(debug_assertions) && std::env::var_os("DARKHUB_CEF_PASTE_TEST").is_some() && title == "paste" {
                    // Development check: paste from the desktop clipboard into a field, then copy it back.
                    gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD).set_text("hello-paste-123");
                    if let Some(Page::Chromium(c)) = shell.views.get(&id).map(|v| &v.webview) {
                        c.run_script("document.getElementById('f').focus()");
                    }
                    let p = shell.proxy.clone();
                    gtk::glib::timeout_add_local_once(Duration::from_millis(800), move || { let _ = p.send_event(Ev::Menu(id, "debugpaste".into())); });
                }

                if cfg!(debug_assertions) && std::env::var_os("DARKHUB_TRACE").is_some() {
                    eprintln!("title {id}: {title}");
                }
                if cfg!(debug_assertions) && title.starts_with("PROBE ") {
                    eprintln!("probe {id}: {title}");
                }
                let demo = shell.demo;
                if let Some(v) = shell.views.get_mut(&id) {
                    v.status.unread = web::unread_from_title(&title);
                    v.status.title = title;
                    v.status.updated = config::now_secs();
                    if !demo {
                        v.status.save(id);
                    }
                }
                shell.render_rail();
            }
            Event::UserEvent(Ev::DownloadDone(path, ok)) => {
                if let (true, Some(p)) = (ok, path) {
                    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                    let is_img = matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif");
                    if (ext == "pdf" && shell.settings.open_pdfs) || (is_img && shell.settings.open_images) {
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
            Event::UserEvent(Ev::Rail(body)) => {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) {
                    match v["t"].as_str() {
                        Some("all") => {
                            shell.enter_all();
                        }
                        Some("select") => {
                            if let Some(id) = v["id"].as_u64() {
                                shell.all_mode = false;
                                shell.apply_unified();
                                shell.select(id as u32);
                            }
                        }
                        Some("ctx") => {
                            if let Some(id) = v["id"].as_u64() {
                                let y = v["y"].as_i64().unwrap_or(30) as i32;
                                shell.account_menu(id as u32, y);
                            }
                        }
                        Some("settings") => {
                            let page = v["page"].as_str().unwrap_or("appearance").to_string();
                            if shell.in_settings && page == "appearance" {
                                shell.close_settings();
                            } else {
                                shell.open_settings_page(&page);
                            }
                        }
                        Some("reload") => {
                            if let Some(v) = shell.views.get(&shell.settings.selected)
                                && !shell.demo {
                                    let _ = v.webview.reload();
                                }
                        }
                        Some("key") => {
                            let k = v["k"].as_str().unwrap_or("").to_string();
                            let _ = shell.proxy.send_event(Ev::Key(k));
                        }
                        Some("phone") => {
                            shell.open_settings_page("chat");
                        }
                        Some("inbox")
                            if !shell.locked => {
                                if shell.all_mode && !shell.in_settings {
                                    shell.all_mode = false;
                                    shell.apply_unified();
                                    shell.show_selected();
                                } else {
                                    shell.enter_all();
                                }
                            }
                        _ => {}
                    }
                }
            }
            Event::UserEvent(Ev::Key(k)) => shell.handle_key(&k),
            Event::UserEvent(Ev::Settings(body)) => shell.handle_settings_msg(&body),
            Event::UserEvent(Ev::Menu(id, act)) => shell.menu_action(id, &act),
            Event::UserEvent(Ev::Login { id, needed }) => {
                let demo = shell.demo;
                if let Some(v) = shell.views.get_mut(&id) {
                    v.status.needs_login = needed;
                    if !demo {
                        v.status.save(id);
                    }
                }
                shell.render_rail();
                shell.push_settings_state();
                if shell.in_inbox || shell.all_mode {
                    shell.hub_login();
                }
            }
            Event::UserEvent(Ev::NativeJs(id, js)) => {
                if cfg!(debug_assertions) && std::env::var_os("DARKHUB_TRACE").is_some() {
                    eprintln!("native {id}: {}", js.chars().take(110).collect::<String>());
                }
                if let Some(v) = shell.views.get(&id) {
                    let _ = v.webview.evaluate_script(&js);
                }
            }
            Event::UserEvent(Ev::Unread { id, count }) => {
                let demo = shell.demo;
                if let Some(v) = shell.views.get_mut(&id) {
                    v.status.unread = count;
                    v.status.updated = config::now_secs();
                    if !demo {
                        v.status.save(id);
                    }
                }
                shell.render_rail();
                if shell.in_inbox || shell.all_mode {
                    shell.hub_accounts();
                }
            }
            Event::UserEvent(Ev::Quit) => shell.begin_exit(false),
            Event::UserEvent(Ev::Restart) => shell.begin_exit(true),
            Event::UserEvent(Ev::Wake) => {
                if shell.poll() {
                    shell.begin_exit(false);
                }
            }
            Event::NewEvents(_) => {
                if rerender_at.map(|t| Instant::now() >= t).unwrap_or(false) {
                    rerender_at = None;
                    shell.rail_state.clear();
                    shell.render_rail();
                }
                if shell.poll() {
                    shell.begin_exit(false);
                    return;
                }
                if let Some(path) = shell.shot.clone() {
                    let t = shell.started.elapsed();
                    if !shell.shot_requested && t > Duration::from_millis(2000) {
                        // A window in the background may not run animations: show their end state.
                        let still = "(() => { const s = document.createElement('style'); s.textContent = '*,*::before,*::after{animation:none!important;transition:none!important}'; document.documentElement.appendChild(s); })()";
                        let _ = shell.rail.evaluate_script(still);
                        let _ = shell.empty.evaluate_script(still);
                        let _ = shell.settings_view.evaluate_script(still);
                        for v in shell.views.values() {
                            let _ = v.webview.evaluate_script(still);
                        }
                    }
                    if !shell.shot_requested && t > Duration::from_millis(2600) {
                        shell.shot_requested = true;
                        shell.take_screenshot();
                    }
                    let (done, failed) = {
                        let p = shell.shot_parts.borrow();
                        let pane_ready = !shell.unified_box.is_visible() || shell.shot_pane.borrow().is_some();
                        (p.0.is_some() && p.1.is_some() && pane_ready, p.2.clone())
                    };
                    if done {
                        match shell.save_screenshot(&path) {
                            Ok(()) => {
                                eprintln!("saved {}", path.display());
                                std::process::exit(0);
                            }
                            Err(e) => {
                                eprintln!("couldn't save screenshot: {e}");
                                std::process::exit(1);
                            }
                        }
                    }
                    if let Some(e) = failed {
                        eprintln!("couldn't take screenshot: {e}");
                        std::process::exit(1);
                    }
                    if t > Duration::from_secs(30) {
                        eprintln!("screenshot timed out");
                        std::process::exit(1);
                    }
                    *control_flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(100));
                }
            }
            _ => {}
        }
    });
}

/// DarkHub's own pages (the inbox, the lock screen, settings) never go to an address.
fn own_page(url: String) -> bool {
    url.starts_with("about:")
}

fn find_dictionaries() -> Vec<String> {
    let mut out = Vec::new();
    for dir in ["/usr/share/hunspell", "/usr/share/myspell", "/usr/share/myspell/dicts"] {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().and_then(|e| e.to_str()) == Some("dic")
                    && let Some(st) = p.file_stem().and_then(|x| x.to_str())
                        && !out.contains(&st.to_string()) {
                            out.push(st.to_string());
                        }
            }
        }
    }
    out.sort();
    out
}

/// The inbox page (shared with the phone app), in this window's colours. `pane`: the narrow
/// unified chat list beside the open chat, instead of the full-page inbox.
fn unified_html(p: &Palette) -> String {
    hub_page(p, true)
}

/// The inbox's profile pictures: zdi://a<account>/<file>, from that account's media folder.
fn inbox_media(uri: &str) -> wry::http::Response<std::borrow::Cow<'static, [u8]>> {
    let acct = uri.strip_prefix("zdi://a").and_then(|r| r.split('/').next()).and_then(|n| n.parse::<u32>().ok());
    let (status, headers, body) = match acct {
        Some(id) => native::serve_media(&config::account_dir(id).join("native").join("media"), uri, None),
        None => (404, vec![], vec![]),
    };
    let mut res = wry::http::Response::builder().status(status);
    for (k, v) in headers {
        res = res.header(k, v);
    }
    res.body(std::borrow::Cow::Owned(body)).unwrap_or_else(|_| wry::http::Response::new(std::borrow::Cow::Borrowed(&[][..])))
}

/// Packs an account's native WhatsApp folder into `file`, locked with `password` when there is one.
fn save_backup(dir: &std::path::Path, file: &str, password: &str) -> Result<(), String> {
    let tmp = dir.join("backup.tmp.tar.gz");
    // Made first with the person's eyes only: tar then fills the same file.
    config::write_private(&tmp, b"").map_err(|e| format!("The backup didn't work: {e}"))?;
    let packed = std::process::Command::new("tar").arg("-czf").arg(&tmp).arg("-C").arg(dir).arg("native").status().map(|s| s.success()).unwrap_or(false);
    let result = if !packed {
        Err("The backup didn't work.".to_string())
    } else if password.is_empty() {
        // Not locked with a password: at least other users of this computer can't read it.
        std::fs::read(&tmp).and_then(|plain| config::write_private(std::path::Path::new(file), &plain)).map_err(|e| format!("The backup couldn't be saved: {e}"))
    } else {
        std::fs::read(&tmp)
            .map_err(|e| e.to_string())
            .and_then(|plain| crate::vault::seal(password, &plain))
            .and_then(|sealed| std::fs::write(file, sealed).map_err(|e| format!("The backup couldn't be saved: {e}")))
    };
    let _ = std::fs::remove_file(&tmp);
    result
}

/// Whether a folder holds only ordinary files and folders. A backup someone else made could hold a
/// link to another place on this computer, which DarkHub would then read or write as if it were its own.
fn only_plain_files(dir: &std::path::Path) -> bool {
    let plain = |p: &std::path::Path| std::fs::symlink_metadata(p).map(|m| m.file_type()).ok();
    if !plain(dir).is_some_and(|t| t.is_dir()) {
        return false;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return false };
    rd.into_iter().all(|e| {
        let Ok(e) = e else { return false };
        match plain(&e.path()) {
            Some(t) if t.is_dir() => only_plain_files(&e.path()),
            Some(t) => t.is_file(),
            None => false,
        }
    })
}

/// Restores an account's native WhatsApp folder from `file`. It's unpacked beside the current
/// one first; only a good unpack replaces it, so a wrong file or password changes nothing.
fn restore_backup(dir: &std::path::Path, file: &str, password: &str) -> Result<(), String> {
    let data = std::fs::read(file).map_err(|e| format!("That file couldn't be read: {e}"))?;
    let tmp = dir.join("restore.tmp.tar.gz");
    if crate::vault::is_sealed(&data) {
        if password.is_empty() {
            return Err("This backup is locked with a password: type it in, then choose the file again.".into());
        }
        config::write_private(&tmp, &crate::vault::open(password, &data)?).map_err(|e| e.to_string())?;
    } else {
        config::write_private(&tmp, &data).map_err(|e| e.to_string())?;
    }
    let staging = dir.join("restore.tmp");
    let _ = std::fs::remove_dir_all(&staging);
    let _ = std::fs::create_dir_all(&staging);
    let unpacked = std::process::Command::new("tar").arg("-xzf").arg(&tmp).arg("-C").arg(&staging).arg("native").status().map(|s| s.success()).unwrap_or(false);
    let _ = std::fs::remove_file(&tmp);
    if !unpacked || !only_plain_files(&staging.join("native")) {
        let _ = std::fs::remove_dir_all(&staging);
        return Err("That file couldn't be restored (it must be a DarkHub native WhatsApp backup). Nothing was changed.".into());
    }
    let old = dir.join("native.old");
    let _ = std::fs::remove_dir_all(&old);
    let _ = std::fs::rename(dir.join("native"), &old);
    let moved = std::fs::rename(staging.join("native"), dir.join("native"));
    let _ = std::fs::remove_dir_all(&staging);
    match moved {
        Ok(()) => {
            let _ = std::fs::remove_dir_all(&old);
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::rename(&old, dir.join("native"));
            Err(format!("The backup couldn't be put in place: {e}. Nothing was changed."))
        }
    }
}

#[cfg(test)]
mod backup_tests {
    #[test]
    fn locked_backup_round_trip_and_wrong_password_changes_nothing() {
        let dir = std::env::temp_dir().join(format!("darkhub-backup-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("native")).unwrap();
        std::fs::write(dir.join("native/store.json"), b"original").unwrap();
        let file = dir.join("b.darkhub-backup");
        let file = file.to_str().unwrap();
        super::save_backup(&dir, file, "s3cret").unwrap();
        assert!(crate::vault::is_sealed(&std::fs::read(file).unwrap()));

        std::fs::write(dir.join("native/store.json"), b"changed since").unwrap();
        assert!(super::restore_backup(&dir, file, "").is_err());
        assert!(super::restore_backup(&dir, file, "wrong").is_err());
        assert_eq!(std::fs::read(dir.join("native/store.json")).unwrap(), b"changed since");

        super::restore_backup(&dir, file, "s3cret").unwrap();
        assert_eq!(std::fs::read(dir.join("native/store.json")).unwrap(), b"original");
        assert!(!dir.join("restore.tmp").exists() && !dir.join("native.old").exists());

        // A plain backup (no password) and a file that isn't a backup.
        let plain = dir.join("p.tar.gz");
        super::save_backup(&dir, plain.to_str().unwrap(), "").unwrap();
        super::restore_backup(&dir, plain.to_str().unwrap(), "").unwrap();
        std::fs::write(dir.join("junk"), b"not a backup").unwrap();
        assert!(super::restore_backup(&dir, dir.join("junk").to_str().unwrap(), "").is_err());
        // A backup with a link to another place on the computer inside.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&plain).unwrap().permissions().mode() & 0o777, 0o600);
            let evil = dir.join("evil");
            std::fs::create_dir_all(evil.join("native")).unwrap();
            std::os::unix::fs::symlink("/etc/passwd", evil.join("native/store.json")).unwrap();
            super::save_backup(&evil, evil.join("e.tar.gz").to_str().unwrap(), "").unwrap();
            assert!(super::restore_backup(&dir, evil.join("e.tar.gz").to_str().unwrap(), "").is_err());
        }
        assert_eq!(std::fs::read(dir.join("native/store.json")).unwrap(), b"original");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
