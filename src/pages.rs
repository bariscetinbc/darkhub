// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 DarkHub contributors
//! The pages DarkHub draws itself, shared by the Linux window and the Windows and macOS inbox: a
//! native WhatsApp account's chats, and the inbox (every account's chats in one list, favourites on top).

use crate::config::Account;
use crate::theme::{self, Palette};

pub fn hex(c: theme::Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

/// Gives a page's own scripts the random number its Content-Security-Policy asks for, new each time:
/// text that came in a message can't know it, so it can never run.
fn with_nonce(html: String) -> String {
    use std::hash::{BuildHasher, Hasher};
    // The standard library's hash keys are random (from the system), which is all this needs.
    let part = || std::collections::hash_map::RandomState::new().build_hasher().finish();
    html.replace("__NONCE__", &format!("{:016x}{:016x}", part(), part()))
}

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Colours of a native WhatsApp account's page, as CSS variables.
pub fn native_vars(p: &Palette) -> serde_json::Value {
    serde_json::json!({
        "--window": hex(p.window), "--panel": hex(p.panel), "--surface": hex(p.surface),
        "--surface-hover": hex(p.surface_hover), "--surface-active": hex(p.surface_active),
        "--outline": hex(p.outline), "--text": hex(p.text), "--secondary": hex(p.secondary), "--dim": hex(p.dim),
        "--accent": hex(p.accent), "--on": hex(p.on_accent), "--danger": hex(p.danger), "--warning": hex(p.warning),
        "--chat": hex(p.chat), "--bubble-out": hex(p.bubble_out),
    })
}

/// A native WhatsApp account's page: linking (QR code or phone code), chats and messages.
pub fn native_html(pal: &Palette, acc: &Account) -> String {
    let vars: String = native_vars(pal)
        .as_object()
        .map(|o| o.iter().map(|(k, v)| format!("{k}:{};", v.as_str().unwrap_or(""))).collect())
        .unwrap_or_default();
    with_nonce(include_str!("native.html").to_string())
        .replacen("/*VARS*/", &vars, 1)
        .replacen("<span id=\"acctName\">WhatsApp</span>", &format!("<span id=\"acctName\">{}</span>", escape(&acc.name)), 1)
}

/// The inbox page (the phone's, in its desktop look); `pane`: the narrow list beside a chat.
pub fn hub_page(p: &Palette, pane: bool) -> String {
    let vars = format!(
        ":root{{--bg:{};--panel:{};--surface:{};--hover:{};--active:{};--line:{};--text:{};--sec:{};--dim:{};--accent:{};--on:{};--danger:{}}}",
        hex(p.window), hex(p.panel), hex(p.surface), hex(p.surface_hover), hex(p.surface_active), hex(p.outline),
        hex(p.text), hex(p.secondary), hex(p.dim), hex(p.accent), hex(p.on_accent), hex(p.danger)
    );
    let desktop = r#"html,body{font-family:Inter,"Noto Sans",Ubuntu,sans-serif,"Noto Color Emoji"}nav{display:none!important}
#app{max-width:860px;margin:0 auto}header{padding-top:22px}.row{cursor:pointer}.row:hover{background:var(--hover)}
#sheet .panel{max-width:520px;margin:0 auto}main{padding-bottom:28px}.row.sel{background:var(--active)}"#;
    let pane_css = if pane {
        r#"html,body{background:var(--panel)}#app{max-width:none}header{padding:16px 14px 4px}header h1{font-size:20px}
#search{margin:4px 12px 8px;height:40px;padding:0 14px 0 40px;font-size:14px;background-position:12px center;background-size:18px}#chips{padding:0 12px 8px}main{padding:0 6px 12px}
.row{padding:8px;gap:10px}.av{flex-basis:44px;height:44px;font-size:17px}body{border-right:1px solid var(--line)}"#
    } else {
        ""
    };
    let bridge = format!(
        "<script nonce=\"__NONCE__\">window.hubBridge={{post:(s)=>window.ipc.postMessage('hub:'+s)}};window.zdDesktop=true;window.zdPane={pane};</script>"
    );
    with_nonce(include_str!("../android/app/src/main/assets/shell.html").replacen("</style>", &format!("{vars}{desktop}{pane_css}</style>{bridge}"), 1))
}

/// One account's favourite chats, out of everyone's ("account|chat", in the order they were added).
pub fn account_favorites(all: &[String], id: u32) -> Vec<String> {
    let prefix = format!("{id}|");
    all.iter().filter_map(|k| k.strip_prefix(&prefix).map(str::to_string)).collect()
}

/// Everyone's favourites after one account's own chat list changed its: the other accounts' stay,
/// the ones taken away go, new ones come last.
pub fn merge_favorites(all: &[String], id: u32, chats: &[String]) -> Vec<String> {
    let prefix = format!("{id}|");
    let mut out: Vec<String> = all.iter().filter(|k| k.strip_prefix(&prefix).is_none_or(|c| chats.iter().any(|x| x == c))).cloned().collect();
    for c in chats {
        let k = format!("{prefix}{c}");
        if !out.contains(&k) {
            out.push(k);
        }
    }
    out.truncate(200);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favourites_of_one_account_change_alone() {
        let all: Vec<String> = ["1|a", "2|x", "1|b"].iter().map(|s| s.to_string()).collect();
        assert_eq!(account_favorites(&all, 1), vec!["a", "b"]);
        // Account 1 drops "a" and adds "c": account 2's stays where it was.
        let merged = merge_favorites(&all, 1, &["b".to_string(), "c".to_string()]);
        assert_eq!(merged, vec!["2|x", "1|b", "1|c"]);
        assert_eq!(merge_favorites(&all, 3, &[]), all);
    }
}
