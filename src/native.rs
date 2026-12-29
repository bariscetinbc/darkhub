// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 DarkHub contributors
//! Native WhatsApp inside DarkHub: the whatsapp-rust library (MIT,
//! https://github.com/oxidezap/whatsapp-rust) speaks WhatsApp's own protocol, with no web page.
//! Each native account runs one session on a background thread: it links the account (QR code
//! or phone-number code), keeps the chats on this computer, and sends and receives text.
//! The account's page (native.html) draws it; this module talks to that page through JavaScript
//! calls (`zdNative.*`) handed to the main window.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use whatsapp_rust::pair_code::PairCodeOptions;
use whatsapp_rust::prelude::*;
use whatsapp_rust::{AppStateResyncMode, ChatActivity, GroupDescription, GroupSubject, PreviousDescription, RevokeType, WAPatchName};
use whatsapp_rust::wacore::types::presence::ReceiptType;

/// What a session tells the main window.
pub enum Update {
    /// JavaScript to run in the account's page.
    Js(String),
    /// Unread chats, for the badge, and the unread chats themselves (for "All unread").
    Unread(u32),
    UnreadChats(#[cfg_attr(not(target_os = "android"), allow(dead_code))] serde_json::Value),
    /// The whole chat list (for a unified inbox across accounts, like on Android).
    Chats(serde_json::Value),
    /// Whether the account still has to be linked.
    NeedsLogin(bool),
    /// A new message for a desktop notification.
    /// `nid` lets a click on it open the chat (`window.__zdNotifyClick`).
    /// `chat`: which chat it's about, so a phone keeps one notification per chat (never per name:
    /// two chats can show the same name, like two "Unknown number"s).
    Notify {
        #[cfg_attr(not(target_os = "linux"), allow(dead_code))] // clicks open the chat on Linux
        nid: u64,
        #[allow(dead_code)] // read by the phone app only
        chat: String,
        title: String,
        body: String,
        /// Per-chat desktop notification sound override ("" uses account default, "none" is silent).
        #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
        sound: String,
    },
}

pub type Sink = Arc<dyn Fn(Update) + Send + Sync>;

/// What the page (or the main window) asks of a session.
#[derive(Debug)]
pub enum Cmd {
    /// The page has loaded: send it everything.
    Ready,
    Open(String),
    /// Send text, optionally as a reply to message `reply`.
    /// `tmp`: the page's id for the message it shows while sending (empty: none).
    Send { chat: String, text: String, reply: Option<String>, mentions: Vec<(String, String)>, tmp: String },
    Vote { chat: String, id: String, options: Vec<String> },
    CreatePoll { chat: String, question: String, options: Vec<String>, multi: bool },
    Star { chat: String, id: String, on: bool },
    SearchAll(String),
    Starred,
    GroupInfo(String),
    /// Change a group's name (subject).
    GroupSubject { chat: String, subject: String },
    /// Change (or clear when empty) a group's description.
    GroupDescription { chat: String, desc: String },
    /// Change (base64 image) or remove (empty data) a group's picture.
    GroupPicture { chat: String, data: String },
    /// Group membership action: "add", "remove", "promote", or "demote".
    GroupMembers { chat: String, action: String, members: Vec<String> },
    /// Leave a group.
    GroupLeave(String),
    /// Disappearing messages: seconds (0 turns them off).
    SetTimer { chat: String, secs: u32 },
    Status,
    Schedule { chat: String, text: String, at: i64 },
    Unschedule(u64),
    Info { chat: String, id: String },
    Avatars(Vec<String>),
    Stickers,
    SendSticker { chat: String, from: String, id: String },
    /// The person is looking at the chat: tell the phone it has been read.
    Seen(String),
    /// Show a picture or sticker (download it when needed).
    Media { chat: String, id: String },
    /// Open a file, video or voice message with the system's app, or save it to Downloads.
    File { chat: String, id: String, save: bool },
    SendFile { chat: String, name: String, mime: String, data: String, caption: String },
    React { chat: String, id: String, emoji: String },
    Edit { chat: String, id: String, text: String },
    Delete { chat: String, id: String },
    Typing { chat: String, on: bool },
    /// Ask the phone for older messages of a chat.
    Older(String),
    /// Save the chat as a text file in Downloads.
    Export(String),
    /// Remember a small page setting (a draft, recently used emoji); an empty value forgets it.
    Pref { key: String, value: String },
    /// pin, unpin, mute (`hours`, 0 for always), unmute, archive, unarchive, unread, read.
    ChatAction { chat: String, action: String, hours: i64 },
    ReadAll,
    /// WhatsApp's own "Read receipts" privacy setting: asked for (None) or changed (Some(on)).
    ReadReceipts(Option<bool>),
    Forward { chat: String, id: String, to: Vec<String> },
    RecordStart(String),
    /// Stop recording; send it or throw it away.
    RecordStop { send: bool },
    PairPhone(String),
    UseQr,
    /// The link is open on another device: take it back here.
    UseHere,
    /// Whether others see you online (and typing) while DarkHub is open.
    ShowOnline(bool),
    /// The phone's whole contact list for the page; `true` fetches it from the phone again first.
    Contacts(bool),
    /// Get every older message from the phone: one chat, or all chats when empty; or stop.
    Backfill { chat: String, stop: bool },
    #[cfg_attr(not(any(target_os = "linux", target_os = "android")), allow(dead_code))]
    Logout,
    /// Log out and stop: the account is being removed.
    #[cfg_attr(not(any(target_os = "linux", target_os = "android")), allow(dead_code))]
    Forget,
    Shutdown,
}

/// The command a message from the chat page asks for (shared by the desktop and Android apps).
pub fn command(v: &serde_json::Value) -> Option<Cmd> {
    let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    Some(match (v["t"].as_str(), v["a"].as_str()) {
            (Some("ready"), _) => Cmd::Ready,
            (_, Some("open")) => Cmd::Open(s("chat")),
            (_, Some("send")) => Cmd::Send {
                tmp: s("tmp"),
                chat: s("chat"),
                text: s("text"),
                reply: v["reply"].as_str().map(String::from),
                mentions: v["mentions"].as_array().map(|a| a.iter().filter_map(|m| Some((m["id"].as_str()?.to_string(), m["name"].as_str()?.to_string()))).collect()).unwrap_or_default(),
            },
            (_, Some("vote")) => Cmd::Vote { chat: s("chat"), id: s("id"), options: v["options"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default() },
            (_, Some("poll")) => Cmd::CreatePoll {
                chat: s("chat"),
                question: s("question"),
                options: v["options"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
                multi: v["multi"].as_bool().unwrap_or(false),
            },
            (_, Some("star")) => Cmd::Star { chat: s("chat"), id: s("id"), on: v["on"].as_bool().unwrap_or(true) },
            (_, Some("searchall")) => Cmd::SearchAll(s("q")),
            (_, Some("starred")) => Cmd::Starred,
            (_, Some("groupinfo")) => Cmd::GroupInfo(s("chat")),
            (_, Some("groupsubject")) => Cmd::GroupSubject { chat: s("chat"), subject: s("subject") },
            (_, Some("groupdesc")) => Cmd::GroupDescription { chat: s("chat"), desc: s("desc") },
            (_, Some("grouppic")) => Cmd::GroupPicture { chat: s("chat"), data: s("data") },
            (_, Some("groupmembers")) => Cmd::GroupMembers {
                chat: s("chat"),
                action: s("action"),
                members: v["members"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
            },
            (_, Some("groupleave")) => Cmd::GroupLeave(s("chat")),
            (_, Some("timer")) => Cmd::SetTimer { chat: s("chat"), secs: v["secs"].as_u64().unwrap_or(0) as u32 },
            (_, Some("status")) => Cmd::Status,
            (_, Some("schedule")) => Cmd::Schedule { chat: s("chat"), text: s("text"), at: v["at"].as_i64().unwrap_or(0) },
            (_, Some("unschedule")) => Cmd::Unschedule(v["id"].as_u64().unwrap_or(0)),
            (_, Some("info")) => Cmd::Info { chat: s("chat"), id: s("id") },
            (_, Some("avatars")) => Cmd::Avatars(v["ids"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()),
            (_, Some("stickers")) => Cmd::Stickers,
            (_, Some("sendsticker")) => Cmd::SendSticker { chat: s("chat"), from: s("from"), id: s("id") },
            (_, Some("seen")) => Cmd::Seen(s("chat")),
            (_, Some("media")) => Cmd::Media { chat: s("chat"), id: s("id") },
            (_, Some("file")) => Cmd::File { chat: s("chat"), id: s("id"), save: v["save"].as_bool().unwrap_or(false) },
            (_, Some("sendfile")) => Cmd::SendFile { chat: s("chat"), name: s("name"), mime: s("mime"), data: s("data"), caption: s("caption") },
            (_, Some("react")) => Cmd::React { chat: s("chat"), id: s("id"), emoji: s("emoji") },
            (_, Some("edit")) => Cmd::Edit { chat: s("chat"), id: s("id"), text: s("text") },
            (_, Some("delete")) => Cmd::Delete { chat: s("chat"), id: s("id") },
            (_, Some("typing")) => Cmd::Typing { chat: s("chat"), on: v["on"].as_bool().unwrap_or(false) },
            (_, Some("older")) => Cmd::Older(s("chat")),
            (_, Some("export")) => Cmd::Export(s("chat")),
            (_, Some("pref")) => Cmd::Pref { key: s("key"), value: s("value") },
            (_, Some("chat")) => Cmd::ChatAction { chat: s("chat"), action: s("action"), hours: v["hours"].as_i64().unwrap_or(0) },
            (_, Some("readall")) => Cmd::ReadAll,
            (_, Some("readreceipts")) => Cmd::ReadReceipts(v["on"].as_bool()),
            (_, Some("forward")) => Cmd::Forward {
                chat: s("chat"),
                id: s("id"),
                to: v["to"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
            },
            (_, Some("record")) => Cmd::RecordStart(s("chat")),
            (_, Some("recordstop")) => Cmd::RecordStop { send: v["send"].as_bool().unwrap_or(false) },
            (_, Some("phone")) => Cmd::PairPhone(s("phone")),
            (_, Some("qr")) => Cmd::UseQr,
            (_, Some("usehere")) => Cmd::UseHere,
            (_, Some("online")) => Cmd::ShowOnline(v["show"].as_bool().unwrap_or(true)),
            (_, Some("contacts")) => Cmd::Contacts(v["sync"].as_bool().unwrap_or(false)),
            (_, Some("backfill")) => Cmd::Backfill { chat: s("chat"), stop: v["stop"].as_bool().unwrap_or(false) },
                        _ => return None,
    })
}

/// Messages kept per chat on this computer (enough for a chat's whole history from the phone).
const KEEP_PER_CHAT: usize = 30_000;
/// Older messages asked from the phone at a time (what WhatsApp's own apps ask for).
const HISTORY_STEP: i32 = 50;
/// Messages shown when a chat opens; "Show older messages" adds this many more from the phone's copy.
const PAGE: usize = 150;

/// The message a reply quotes.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Quote {
    id: String,
    sender: String,
    text: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Msg {
    id: String,
    from_me: bool,
    sender: String,
    text: String,
    ts: i64,
    /// People @mentioned in the text (their addresses), shown by name.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    mentions: Vec<String>,
    /// image, sticker, video, audio or document; empty for text.
    #[serde(skip_serializing_if = "String::is_empty")]
    kind: String,
    /// The media's download reference (the protocol message, base64), for kinds above.
    #[serde(skip_serializing_if = "String::is_empty")]
    media: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    file: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    mime: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    quote: Option<Quote>,
    /// Reactions by sender (`me` for this account).
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    reactions: std::collections::BTreeMap<String, String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    edited: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    deleted: bool,
    /// Own messages: 1 sent, 2 delivered, 3 read.
    #[serde(skip_serializing_if = "is_zero")]
    status: u8,
    /// Kind-specific details: link preview, location, contact cards, poll (with votes).
    #[serde(skip_serializing_if = "serde_json::Value::is_null")]
    extra: serde_json::Value,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    starred: bool,
    /// Own messages: who received (2), read (3) or played (4, voice messages) it, and when.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    receipts: std::collections::BTreeMap<String, (u8, i64)>,
    /// Own messages: the state WhatsApp itself reported in the chat history (2 delivered, 3 read,
    /// 4 played; for a group, by everyone). Ticks never show less than this.
    #[serde(default, skip_serializing_if = "is_zero")]
    wa_status: u8,
    /// Own messages: when each person got, read and played it (0: not yet), for "Message info".
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    times: std::collections::BTreeMap<String, (i64, i64, i64)>,
    /// Own voice messages: played (by everyone in a group); the microphone turns blue.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    played: bool,
    /// Disappears after this many seconds (0: kept).
    #[serde(skip_serializing_if = "is_zero32")]
    expires: u32,
}

fn is_zero32(n: &u32) -> bool {
    *n == 0
}

fn is_zero(n: &u8) -> bool {
    *n == 0
}

fn b64(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn unb64(text: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.decode(text.trim()).ok()
}

/// A search typed in "Search all messages": words to find plus filters —
/// `from:me` / `from:anna`, `in:family`, `has:photo|video|voice|file|link|poll|location|sticker|contact`
/// and `is:starred`. Names with spaces go in quotes: `from:"anna maria"`.
#[derive(Debug, Default, PartialEq)]
struct SearchQuery {
    words: String,
    from: Option<String>,
    chat: Option<String>,
    has: Vec<String>,
    starred: bool,
}

impl SearchQuery {
    fn parse(q: &str) -> Self {
        // Splits on spaces, keeping "quoted parts" together.
        let mut parts: Vec<String> = Vec::new();
        let (mut cur, mut quoted) = (String::new(), false);
        for ch in q.to_lowercase().chars() {
            match ch {
                '"' => quoted = !quoted,
                c if c.is_whitespace() && !quoted => {
                    if !cur.is_empty() { parts.push(std::mem::take(&mut cur)) }
                }
                c => cur.push(c),
            }
        }
        if !cur.is_empty() { parts.push(cur) }
        let mut out = SearchQuery::default();
        let mut words = Vec::new();
        for p in parts {
            let val = |pre: &str| p.strip_prefix(pre).map(str::trim).filter(|v| !v.is_empty()).map(String::from);
            if let Some(v) = val("from:") { out.from = Some(v) }
            else if let Some(v) = val("in:") { out.chat = Some(v) }
            else if let Some(v) = val("has:") {
                let kind = match v.as_str() {
                    "photo" | "photos" | "image" | "images" | "picture" | "pic" => "image",
                    "video" | "videos" => "video",
                    "voice" | "audio" => "audio",
                    "file" | "files" | "document" | "doc" | "docs" => "document",
                    "link" | "links" | "url" => "link",
                    "poll" | "polls" => "poll",
                    "location" | "map" => "location",
                    "sticker" | "stickers" => "sticker",
                    "contact" | "contacts" => "contact",
                    _ => { words.push(p.clone()); continue }
                };
                out.has.push(kind.into());
            }
            else if p == "is:starred" || p == "is:star" { out.starred = true }
            else { words.push(p.clone()) }
        }
        out.words = words.join(" ");
        out
    }

    /// Enough to search: two letters, or any filter.
    fn ready(&self) -> bool {
        self.words.chars().count() >= 2 || self.from.is_some() || self.chat.is_some() || !self.has.is_empty() || self.starred
    }

    /// `who` gives the sender's name (empty for this account's own messages); only asked for with `from:`.
    fn matches(&self, m: &Msg, who: impl Fn() -> String) -> bool {
        if self.starred && !m.starred { return false }
        for h in &self.has {
            let ok = if h == "link" {
                let t = m.text.to_lowercase();
                t.contains("http://") || t.contains("https://") || t.contains("www.")
            } else { m.kind == *h };
            if !ok { return false }
        }
        if let Some(f) = &self.from {
            let me = matches!(f.as_str(), "me" | "you" | "myself");
            if me != m.from_me { return false }
            if !me && !who().to_lowercase().contains(f.as_str()) { return false }
        }
        self.words.is_empty() || m.text.to_lowercase().contains(&self.words) || m.file.to_lowercase().contains(&self.words)
    }
}

/// What the chat list and notifications say about a message.
fn label(m: &Msg) -> String {
    if m.deleted {
        return "🚫 This message was deleted".into();
    }
    let with = |icon: &str, what: &str| if m.text.trim().is_empty() { format!("{icon} {what}") } else { format!("{icon} {}", m.text) };
    match m.kind.as_str() {
        "image" => with("📷", "Photo"),
        "location" => with("📍", "Location"),
        "contact" => with("👤", "Contact"),
        "poll" => format!("📊 {}", if m.text.is_empty() { "Poll" } else { &m.text }),
        "video" => with("🎥", "Video"),
        "audio" => "🎤 Voice message".into(),
        "sticker" => "Sticker".into(),
        "document" => format!("📄 {}", if m.file.is_empty() { "Document" } else { &m.file }),
        _ => m.text.clone(),
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Chat {
    id: String,
    name: String,
    group: bool,
    ts: i64,
    unread: u32,
    messages: Vec<Msg>,
    /// When it was pinned (ms), 0 when it isn't.
    pinned: i64,
    /// Muted until (ms since 1970); -1 for always, 0 when not muted.
    mute_until: i64,
    archived: bool,
    /// "Mark as unread" from here or the phone.
    marked_unread: bool,
    /// Disappearing messages timer in seconds (0: off).
    ephemeral: u32,
}

impl Chat {
    fn muted(&self) -> bool {
        self.mute_until == -1 || self.mute_until > chrono_now() * 1000
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Store {
    /// This link was taken over by another copy of it (a DarkHub on another device with the same
    /// link): this one waits until you choose "Use it here", so the two never keep pushing each other
    /// off (WhatsApp lets a linked device connect from one place at a time).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    elsewhere: bool,
    chats: HashMap<String, Chat>,
    /// The names people gave themselves in WhatsApp (push names), by address.
    names: HashMap<String, String>,
    /// Names saved in the phone's address book, by address.
    #[serde(default)]
    contacts: HashMap<String, String>,
    /// WhatsApp's hidden ids (`…@lid`) and phone numbers (`…@s.whatsapp.net`) of the same person,
    /// both ways round.
    #[serde(default)]
    links: HashMap<String, String>,
    /// The address book has been fetched once for this link.
    #[serde(default)]
    contacts_synced: bool,
    /// The whole address book has been fetched again from the phone for this link (lists from
    /// before could miss people).
    #[serde(default)]
    contacts_full: bool,
    /// This account's own addresses (phone number and hidden id).
    #[serde(default)]
    me: Vec<String>,
    /// The page's small settings: drafts per chat, recently used emoji.
    #[serde(default)]
    prefs: HashMap<String, String>,
    /// People blocked in WhatsApp (fetched from WhatsApp): their chats stay hidden, like on the phone.
    #[serde(default)]
    blocked: Vec<String>,
    /// Group members (address, admin), fetched when a group opens.
    #[serde(default)]
    members: HashMap<String, Vec<(String, bool)>>,
    /// Profile pictures: address → (file in the media folder, "" when there's none; when looked up).
    #[serde(default)]
    avatars: HashMap<String, (String, i64)>,
    /// Messages to send later.
    #[serde(default)]
    scheduled: Vec<Scheduled>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Scheduled {
    id: u64,
    chat: String,
    text: String,
    at: i64,
}

/// An address without its device part: `4915…:12@s.whatsapp.net` → `4915…@s.whatsapp.net`.
fn bare(id: &str) -> String {
    match id.split_once('@') {
        Some((user, server)) => {
            let user = user.split(':').next().unwrap_or(user);
            let server = if server == "c.us" { "s.whatsapp.net" } else { server };
            format!("{user}@{server}")
        }
        None => id.to_string(),
    }
}

impl Store {
    fn load(path: &Path) -> Self {
        std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    /// Saved readable only by the person (it holds message text).
    fn save(&self, path: &Path) {
        let Ok(text) = serde_json::to_string(self) else { return };
        let tmp = path.with_extension("tmp");
        let written = {
            use std::io::Write;
            create_private(&tmp).and_then(|mut f| f.write_all(text.as_bytes()))
        };
        if written.is_ok() {
            let _ = std::fs::rename(tmp, path);
        }
    }

    /// The phone-number address for a hidden id, when known (else the address itself).
    fn canonical(&self, id: &str) -> String {
        let id = bare(id);
        if id.ends_with("@lid")
            && let Some(pn) = self.links.get(&id) {
                return pn.clone();
            }
        id
    }

    /// Remembers that a hidden id and a phone number are the same person. True when it's new.
    fn link(&mut self, a: &str, b: &str) -> bool {
        let (a, b) = (bare(a), bare(b));
        let (lid, pn) = match (a.ends_with("@lid"), b.ends_with("@s.whatsapp.net")) {
            (true, true) => (a, b),
            _ if b.ends_with("@lid") && a.ends_with("@s.whatsapp.net") => (b, a),
            _ => return false,
        };
        if self.links.get(&lid) == Some(&pn) {
            return false;
        }
        self.links.insert(lid.clone(), pn.clone());
        self.links.insert(pn, lid);
        true
    }

    /// "Hide that I'm online" is on for this account.
    fn hides_online(&self) -> bool {
        self.prefs.get("online").map(|v| v == "hidden").unwrap_or(false)
    }

    /// Joins a person's chat under a hidden id into their chat under their phone number.
    fn merge_links(&mut self) {
        let lids: Vec<String> = self.chats.keys().filter(|k| k.ends_with("@lid") && self.links.contains_key(*k)).cloned().collect();
        for lid in lids {
            let pn = self.links[&lid].clone();
            let Some(old) = self.chats.remove(&lid) else { continue };
            let unread = old.unread;
            let name = old.name.clone();
            for m in old.messages {
                self.add(&pn, false, m, false);
            }
            let c = self.chats.entry(pn.clone()).or_insert_with(|| Chat { id: pn.clone(), ..Default::default() });
            c.unread = c.unread.max(unread);
            c.ts = c.ts.max(old.ts);
            if c.name.is_empty() {
                c.name = name;
            }
        }
    }

    fn display_name(&self, id: &str) -> String {
        let id = bare(id);
        let alt = self.links.get(&id);
        let pick = |m: &HashMap<String, String>| {
            m.get(&id).or_else(|| alt.and_then(|a| m.get(a))).filter(|n| !n.trim().is_empty()).cloned()
        };
        // 1. The name saved in the phone's contacts.
        if let Some(n) = pick(&self.contacts) {
            return n;
        }
        // 2. A group's name, or the name WhatsApp gave the chat.
        if let Some(c) = self.chats.get(&id).filter(|c| !c.name.trim().is_empty()) {
            return c.name.clone();
        }
        // 3. The name they gave themselves, marked like WhatsApp does for people not in contacts.
        if let Some(n) = pick(&self.names) {
            return format!("~ {n}");
        }
        // 4. Their phone number.
        let pn = if id.ends_with("@s.whatsapp.net") { Some(id.as_str()) } else { alt.map(|a| a.as_str()) };
        if let Some(pn) = pn.filter(|p| p.ends_with("@s.whatsapp.net")) {
            return format!("+{}", pn.split('@').next().unwrap_or(pn));
        }
        if id.ends_with("@g.us") {
            // A group without a name: its members, like WhatsApp shows it.
            let names: Vec<String> = self.members.get(&id).map(|m| m.iter().filter(|(x, _)| !self.is_me(x)).take(3)
                .map(|(x, _)| self.display_name(x).trim_start_matches("~ ").to_string()).collect()).unwrap_or_default();
            match self.members.get(&id).map(|m| m.len()).unwrap_or(0) {
                _ if names.is_empty() => "Group".into(),
                n if n > names.len() + 1 => format!("{}…", names.join(", ")),
                _ => names.join(", "),
            }
        } else if id.ends_with("@lid") {
            "Unknown number".into()
        } else {
            id.split('@').next().unwrap_or(&id).to_string()
        }
    }

    fn add(&mut self, chat_id: &str, group: bool, msg: Msg, count_unread: bool) -> bool {
        let chat_id = self.canonical(chat_id);
        let chat = self.chats.entry(chat_id.clone()).or_insert_with(|| Chat {
            id: chat_id.clone(),
            group,
            ..Default::default()
        });
        if chat.messages.iter().any(|m| m.id == msg.id && !msg.id.is_empty()) {
            return false;
        }
        // WhatsApp can deliver the same picture/video/sticker twice with different stanza IDs
        // (e.g. HD upgrade or linked-device sync). Deduplicate by the media's SHA-256 fingerprint.
        if let Some(fp) = media_fingerprint(&msg) {
            if chat.messages.iter().rev().take(40).any(|m| {
                m.kind == msg.kind
                    && m.from_me == msg.from_me
                    && (m.ts - msg.ts).abs() <= 60
                    && media_fingerprint(m).as_deref() == Some(fp.as_slice())
            }) {
                return false;
            }
        }
        chat.ts = chat.ts.max(msg.ts);
        if count_unread && !msg.from_me {
            chat.unread += 1;
        }
        if msg.from_me {
            chat.unread = 0;
        }
        let pos = chat.messages.partition_point(|m| m.ts <= msg.ts);
        chat.messages.insert(pos, msg);
        if chat.messages.len() > KEEP_PER_CHAT {
            let extra = chat.messages.len() - KEEP_PER_CHAT;
            chat.messages.drain(..extra);
        }
        true
    }

    /// Hidden ids of chats and senders whose phone number isn't known yet.
    fn unlinked_lids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.chats.keys().cloned().collect();
        ids.extend(self.chats.values().flat_map(|c| c.messages.iter().map(|m| bare(&m.sender))));
        ids.extend(self.names.keys().cloned());
        ids.sort();
        ids.dedup();
        ids.retain(|i| i.ends_with("@lid") && !self.links.contains_key(i));
        ids
    }

    /// Unread chats for the badge: muted and archived chats don't count, like on the phone.
    fn unread_total(&self) -> u32 {
        self.chats.values().filter(|c| c.id != STATUS && !self.hidden(&c.id) && (c.unread > 0 || c.marked_unread) && !c.muted() && !c.archived).count() as u32
    }

    /// Someone blocked in WhatsApp, by either of their addresses (phone number or hidden id).
    fn is_blocked(&self, id: &str) -> bool {
        if self.blocked.is_empty() {
            return false;
        }
        let id = bare(id);
        let other = self.links.get(&id).cloned().unwrap_or_default();
        self.blocked.iter().any(|b| *b == id || (!other.is_empty() && *b == other))
    }

    /// Chats WhatsApp doesn't show in its chat list: blocked people, and channels (in its Updates tab).
    fn hidden(&self, id: &str) -> bool {
        id.ends_with("@newsletter") || self.is_blocked(id)
    }

    /// A chat the phone has in its list: it holds messages, or the phone gave it a name, a date, unread
    /// messages or a pin even if none of its messages came over. What's left are people DarkHub only
    /// knows the address of.
    fn listed(&self, c: &Chat) -> bool {
        c.id != STATUS && !self.hidden(&c.id)
            && (!c.messages.is_empty() || !c.name.trim().is_empty() || c.ts > 0 || c.unread > 0 || c.marked_unread || c.pinned != 0)
    }

    fn list_json(&self) -> serde_json::Value {
        let mut chats: Vec<&Chat> = self.chats.values().filter(|c| self.listed(c)).collect();
        // Pinned chats first (most recently pinned on top), then the newest.
        chats.sort_by(|a, b| b.pinned.cmp(&a.pinned).then(b.ts.cmp(&a.ts)));
        serde_json::Value::Array(
            chats
                .iter()
                .take(3000)
                .map(|c| {
                    let last = c.messages.last();
                    serde_json::json!({
                        "id": c.id, "name": self.display_name(&c.id), "group": c.group, "ts": c.ts, "unread": c.unread,
                        "last": last.map(|m| { let mut l = m.clone(); l.text = self.render_text(m); label(&l) }).unwrap_or_default(),
                        "last_me": last.map(|m| m.from_me).unwrap_or(false), "empty": last.is_none(),
                        "pinned": c.pinned != 0, "muted": c.muted(), "archived": c.archived, "marked": c.marked_unread,
                        "ephemeral": c.ephemeral, "avatar": self.avatar_url(&c.id),
                    })
                })
                .collect(),
        )
    }

    /// Everyone saved in the phone's contacts, by name: one entry per person.
    fn contacts_json(&self) -> serde_json::Value {
        let mut people: HashMap<String, String> = HashMap::new();
        for (addr, name) in &self.contacts {
            let id = self.canonical(addr);
            if id == STATUS || self.is_me(&id) || self.hidden(&id) || name.trim().is_empty() {
                continue;
            }
            people.entry(id).or_insert_with(|| name.trim().to_string());
        }
        let mut list: Vec<(String, String)> = people.into_iter().collect();
        list.sort_by_cached_key(|(id, n)| (n.to_lowercase(), id.clone()));
        serde_json::Value::Array(
            list.into_iter()
                .map(|(id, name)| {
                    let phone = id.strip_suffix("@s.whatsapp.net").map(|n| format!("+{n}")).unwrap_or_default();
                    let chat = self.chats.get(&id).is_some_and(|c| !c.messages.is_empty());
                    serde_json::json!({ "id": id, "name": name, "phone": phone, "chat": chat, "avatar": self.avatar_url(&id) })
                })
                .collect(),
        )
    }

    /// The newest `limit` messages of a chat (a long chat isn't drawn all at once).
    fn messages_json(&self, id: &str, limit: usize) -> serde_json::Value {
        let Some(c) = self.chats.get(id) else { return serde_json::json!([]) };
        let skip = c.messages.len().saturating_sub(limit);
        serde_json::Value::Array(c.messages[skip..].iter().map(|m| self.msg_json(c.group, m)).collect())
    }

    /// Whether a chat has more stored messages than `limit`.
    fn has_more(&self, id: &str, limit: usize) -> bool {
        self.chats.get(id).map(|c| c.messages.len() > limit).unwrap_or(false)
    }

    fn msg_json(&self, group: bool, m: &Msg) -> serde_json::Value {
        let sender = if group && !m.from_me { self.display_name(&m.sender) } else { String::new() };
        let quote = m.quote.as_ref().map(|q| {
            let who = if q.sender.is_empty() || self.is_me(&q.sender) { "You".to_string() } else { self.display_name(&q.sender) };
            serde_json::json!({ "id": q.id, "name": who, "text": q.text })
        });
        // Reactions grouped by emoji, with who chose each (for the tooltip).
        let mut counts: Vec<(String, u32, bool, Vec<String>)> = Vec::new();
        for (who, e) in &m.reactions {
            let name = if who == "me" { "You".to_string() } else { self.display_name(who).trim_start_matches("~ ").to_string() };
            match counts.iter_mut().find(|c| &c.0 == e) {
                Some(c) => {
                    c.1 += 1;
                    c.2 |= who == "me";
                    c.3.push(name);
                }
                None => counts.push((e.clone(), 1, who == "me", vec![name])),
            }
        }
        serde_json::json!({
            "id": m.id, "me": m.from_me, "text": if m.deleted { String::new() } else { self.render_text(m) }, "ts": m.ts,
            "sender": sender, "kind": m.kind, "file": m.file, "mime": m.mime, "quote": quote, "edited": m.edited,
            "deleted": m.deleted, "status": m.status, "played": m.played, "thumb": thumb_of(m), "secs": seconds_of(m),
            "extra": self.extra_json(m), "starred": m.starred, "expires": m.expires,
            "reactions": counts.iter().map(|(e, n, mine, who)| serde_json::json!({ "e": e, "n": n, "mine": mine, "who": who })).collect::<Vec<_>>(),
        })
    }

    /// A profile picture for the page, when one was found.
    fn avatar_url(&self, id: &str) -> Option<String> {
        let (file, _) = self.avatars.get(id)?;
        (!file.is_empty()).then(|| format!("zdm://media/{file}"))
    }

    /// Details for the page: poll results with names, the rest as stored.
    fn extra_json(&self, m: &Msg) -> serde_json::Value {
        if m.kind != "poll" {
            return m.extra.clone();
        }
        let options: Vec<String> = m.extra["options"].as_array().map(|a| a.iter().filter_map(|o| o.as_str().map(String::from)).collect()).unwrap_or_default();
        let votes = m.extra["votes"].as_object().cloned().unwrap_or_default();
        let results: Vec<serde_json::Value> = options
            .iter()
            .map(|o| {
                let who: Vec<String> = votes
                    .iter()
                    .filter(|(_, v)| v.as_array().map(|a| a.iter().any(|x| x.as_str() == Some(o))).unwrap_or(false))
                    .map(|(voter, _)| if voter == "me" { "You".to_string() } else { self.display_name(voter).trim_start_matches("~ ").to_string() })
                    .collect();
                let mine = votes.get("me").and_then(|v| v.as_array()).map(|a| a.iter().any(|x| x.as_str() == Some(o))).unwrap_or(false);
                serde_json::json!({ "name": o, "n": who.len(), "who": who, "mine": mine })
            })
            .collect();
        serde_json::json!({ "options": results, "multi": m.extra["multi"], "voters": votes.len(), "can_vote": !m.extra["secret"].is_null() })
    }

    /// Whether a group's own name is known (not only its number).
    fn group_named(&self, id: &str) -> bool {
        self.chats.get(id).is_some_and(|c| !c.name.trim().is_empty() && !c.name.trim().chars().all(|ch| ch.is_ascii_digit() || "+-@. ".contains(ch)))
    }

    /// Who wrote a group message, for its notification: the name in your contacts, else the name they
    /// gave themselves, else their number.
    fn sender_name(&self, sender: &str, push: &str) -> String {
        let id = self.canonical(sender);
        let saved = self.contacts.contains_key(&id) || self.links.get(&id).is_some_and(|a| self.contacts.contains_key(a));
        if saved || push.trim().is_empty() { self.display_name(&id).trim_start_matches("~ ").to_string() } else { push.trim().to_string() }
    }

    /// The other members of a group (not this account), as canonical addresses; empty when not known yet.
    fn others_in(&self, chat: &str) -> Vec<String> {
        let mut v: Vec<String> = self.members.get(chat).map(|m| m.iter().map(|(id, _)| self.canonical(id)).filter(|id| !self.is_me(id)).collect()).unwrap_or_default();
        v.sort();
        v.dedup();
        v
    }

    /// The ticks for one of your messages — 1 sent, 2 delivered, 3 read — and whether a voice message
    /// was played. In a group, like on the phone, it's delivered only once everyone else has it, and read
    /// (blue) only once everyone has read it.
    fn ticks_for(&self, chat: &str, m: &Msg) -> (u8, bool) {
        let wa = m.wa_status;
        let mut best: HashMap<String, u8> = HashMap::new();
        for (who, (lvl, _)) in &m.receipts {
            let who = self.canonical(who);
            if self.is_me(&who) { continue }
            let e = best.entry(who).or_insert(0);
            *e = (*e).max(*lvl);
        }
        let others = if chat.ends_with("@g.us") { self.others_in(chat) } else { Vec::new() };
        let (computed, played) = if !chat.ends_with("@g.us") {
            let top = best.values().copied().max().unwrap_or(0);
            (m.status.max(top.min(3)), m.played || top >= 4)
        } else if others.is_empty() || best.is_empty() {
            // Members not known yet, or no receipts recorded here: nothing to count against.
            (m.status, m.played)
        } else {
            let lowest = others.iter().map(|o| best.get(o).copied().unwrap_or(1)).min().unwrap_or(1);
            (lowest.clamp(1, 3), lowest >= 4)
        };
        (computed.max(wa.min(3)), played || wa >= 4)
    }

    /// One person's receipt for one of your messages: who got, read or played it and when, then the
    /// ticks again. None when that message isn't here (yet); otherwise whether the ticks changed.
    fn apply_receipt(&mut self, chat: &str, id: &str, level: u8, reader: &str, at: i64) -> Option<bool> {
        let m = self.find_mut(chat, id).filter(|m| m.from_me)?;
        if !reader.is_empty() {
            if m.receipts.get(reader).map(|r| r.0 < level).unwrap_or(true) {
                m.receipts.insert(reader.to_string(), (level, at));
            }
            // Played means read, read means delivered: each step keeps the first time it happened.
            let t = m.times.entry(reader.to_string()).or_insert((0, 0, 0));
            if level >= 2 && t.0 == 0 { t.0 = at; }
            if level >= 3 && t.1 == 0 { t.1 = at; }
            if level >= 4 && t.2 == 0 { t.2 = at; }
        }
        Some(self.retick(chat, id))
    }

    /// Works out the ticks again; true when they changed.
    fn retick(&mut self, chat: &str, id: &str) -> bool {
        let Some(m) = self.find(chat, id) else { return false };
        let (st, played) = self.ticks_for(chat, m);
        let Some(m) = self.find_mut(chat, id) else { return false };
        let changed = m.status != st || m.played != played;
        m.status = st;
        m.played = played;
        changed
    }

    /// Whether this person sees blue ticks when you read their messages. Set one person at a time
    /// (`read:<person>` = on/off, which also counts in groups), then for a whole group (`read:<group>`),
    /// then the default for everyone (`readmode` = off sends none). Otherwise they get grey ticks only.
    fn sends_read(&self, chat: &str, sender: &str) -> bool {
        let group = chat.ends_with("@g.us");
        let person = if group { self.canonical(sender) } else { chat.to_string() };
        if let Some(v) = self.prefs.get(&format!("read:{person}")).filter(|_| !person.is_empty()) {
            return v == "on";
        }
        // A group member known only by a hidden id (not matched to a number yet) could be someone you
        // chose grey ticks for: while anyone is on grey ticks, such a sender gets grey ones too.
        if group && person.ends_with("@lid") && self.prefs.iter().any(|(k, v)| k.starts_with("read:") && !k.ends_with("@g.us") && v == "off") {
            return false;
        }
        if group && let Some(v) = self.prefs.get(&format!("read:{chat}")) {
            return v == "on";
        }
        self.prefs.get("readmode").map(|v| v != "off").unwrap_or(true)
    }

    /// Per-chat notification sound override ("" uses the account's default sound).
    fn chat_sound(&self, chat: &str) -> String {
        let key = format!("sound:{}", self.canonical(chat));
        self.prefs.get(&key).cloned().unwrap_or_default()
    }

    fn is_me(&self, id: &str) -> bool {
        let id = bare(id);
        !self.me.is_empty() && self.me.contains(&id)
    }

    fn find(&self, chat: &str, id: &str) -> Option<&Msg> {
        self.chats.get(chat)?.messages.iter().rev().find(|m| m.id == id)
    }

    fn find_mut(&mut self, chat: &str, id: &str) -> Option<&mut Msg> {
        self.chats.get_mut(chat)?.messages.iter_mut().rev().find(|m| m.id == id)
    }

    /// The message text with "@4915…" mentions turned into "@Maya".
    fn render_text(&self, m: &Msg) -> String {
        if !m.text.contains('@') {
            return m.text.clone();
        }
        let mut out = String::with_capacity(m.text.len());
        let mut rest = m.text.as_str();
        while let Some(at) = rest.find('@') {
            out.push_str(&rest[..at]);
            let after = &rest[at + 1..];
            let digits = after.len() - after.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            let user = &after[..digits];
            let jid = (digits >= 5)
                .then(|| {
                    // Older messages don't list their mentions: match the number against people we know.
                    m.mentions.iter().find(|j| j.split(['@', ':']).next() == Some(user)).cloned().or_else(|| {
                        [format!("{user}@s.whatsapp.net"), format!("{user}@lid")]
                            .into_iter()
                            .find(|j| self.contacts.contains_key(j) || self.links.contains_key(j) || self.names.contains_key(j))
                    })
                })
                .flatten();
            match jid {
                Some(j) => {
                    let name = self.display_name(&j);
                    out.push('@');
                    out.push_str(name.strip_prefix("~ ").unwrap_or(&name));
                    rest = &after[digits..];
                }
                None => {
                    out.push('@');
                    rest = after;
                }
            }
        }
        out.push_str(rest);
        out
    }
}

/// The addresses of the people a message @mentions.
fn mentions(m: &wa::Message) -> Vec<String> {
    m.get_base_message().context_info().map(|c| c.mentioned_jid.clone()).unwrap_or_default()
}

/// A message's content: text, or a picture/file with its download reference, and the message
/// it replies to. None for messages that aren't shown (reactions, edits, deletions, system).
fn content(m: &wa::Message) -> Option<Msg> {
    use whatsapp_rust::protobuf::Message as _;
    let m = m.get_base_message();
    let mut out = Msg { mentions: mentions(m), ..Default::default() };
    if let Some(ci) = m.context_info()
        && let Some(id) = ci.stanza_id.clone().filter(|s| !s.is_empty()) {
            let text = ci.quoted_message.as_option().and_then(content).map(|q| label(&q)).unwrap_or_default();
            out.quote = Some(Quote { id, sender: ci.participant.clone().unwrap_or_default(), text });
        }
    let text = |c: &Option<String>| c.clone().unwrap_or_default();
    if let Some(i) = m.image_message.as_option() {
        (out.kind, out.media, out.mime, out.text) = ("image".into(), b64(&i.encode_to_vec()), text(&i.mimetype), text(&i.caption));
    } else if let Some(v) = m.video_message.as_option() {
        (out.kind, out.media, out.mime, out.text) = ("video".into(), b64(&v.encode_to_vec()), text(&v.mimetype), text(&v.caption));
    } else if let Some(a) = m.audio_message.as_option() {
        (out.kind, out.media, out.mime) = ("audio".into(), b64(&a.encode_to_vec()), text(&a.mimetype));
    } else if let Some(d) = m.document_message.as_option() {
        (out.kind, out.media, out.mime, out.text) = ("document".into(), b64(&d.encode_to_vec()), text(&d.mimetype), text(&d.caption));
        out.file = d.file_name.clone().or_else(|| d.title.clone()).unwrap_or_else(|| "Document".into());
    } else if let Some(st) = m.sticker_message.as_option() {
        (out.kind, out.media, out.mime) = ("sticker".into(), b64(&st.encode_to_vec()), text(&st.mimetype));
    } else if let Some(l) = m.location_message.as_option() {
        out.kind = "location".into();
        out.text = l.name.clone().or_else(|| l.address.clone()).unwrap_or_default();
        out.extra = serde_json::json!({ "lat": l.degrees_latitude, "lon": l.degrees_longitude, "name": l.name, "address": l.address });
    } else if let Some(l) = m.live_location_message.as_option() {
        out.kind = "location".into();
        out.text = l.caption.clone().unwrap_or_default();
        out.extra = serde_json::json!({ "lat": l.degrees_latitude, "lon": l.degrees_longitude, "live": true });
    } else if let Some(c) = m.contact_message.as_option() {
        out.kind = "contact".into();
        let card = contact_card(c.display_name.as_deref().unwrap_or(""), c.vcard.as_deref().unwrap_or(""));
        out.text = card["name"].as_str().unwrap_or("").to_string();
        out.extra = serde_json::json!({ "contacts": [card] });
    } else if let Some(cs) = m.contacts_array_message.as_option() {
        out.kind = "contact".into();
        let cards: Vec<serde_json::Value> = cs.contacts.iter().map(|c| contact_card(c.display_name.as_deref().unwrap_or(""), c.vcard.as_deref().unwrap_or(""))).collect();
        out.text = cs.display_name.clone().unwrap_or_else(|| format!("{} contacts", cards.len()));
        out.extra = serde_json::json!({ "contacts": cards });
    } else if let Some(p) = m.poll_creation_message.as_option().or(m.poll_creation_message_v2.as_option()).or(m.poll_creation_message_v3.as_option()) {
        out.kind = "poll".into();
        out.text = p.name.clone().unwrap_or_default();
        let options: Vec<String> = p.options.iter().filter_map(|o| o.option_name.clone()).collect();
        out.extra = serde_json::json!({ "options": options, "multi": p.selectable_options_count.unwrap_or(0) != 1, "votes": {} });
    } else {
        out.text = describe(m)?;
        // A link preview the sender's app made (nothing is fetched here).
        if let Some(et) = m.extended_text_message.as_option() {
            let url = et.matched_text.clone().unwrap_or_default();
            if !url.is_empty() && (et.title.is_some() || et.description.is_some()) {
                out.extra = serde_json::json!({ "preview": {
                    "url": url, "title": et.title, "desc": et.description,
                    "thumb": et.jpeg_thumbnail.as_ref().filter(|t| !t.is_empty()).map(|t| format!("data:image/jpeg;base64,{}", b64(t))),
                } });
            }
        }
    }
    out.expires = m.context_info().and_then(|c| c.expiration).unwrap_or(0);
    Some(out)
}

/// A shared contact: its name and phone numbers (from the vCard).
fn contact_card(display: &str, vcard: &str) -> serde_json::Value {
    let mut name = display.to_string();
    let mut phones = Vec::new();
    for line in vcard.lines() {
        let line = line.trim();
        if name.is_empty()
            && let Some(n) = line.strip_prefix("FN:") {
                name = n.to_string();
            }
        if line.to_ascii_uppercase().starts_with("TEL") {
            // "TEL;type=CELL;waid=491701234567:+49 170 1234567"
            let waid = line.split(';').find_map(|p| p.strip_prefix("waid=")).map(|w| w.split(':').next().unwrap_or(w).to_string());
            let shown = line.rsplit(':').next().unwrap_or("").trim().to_string();
            phones.push(serde_json::json!({ "shown": shown, "wa": waid }));
        }
    }
    serde_json::json!({ "name": name, "phones": phones })
}

/// SHA-256 fingerprint of a received or sent media item, used to drop duplicate deliveries.
fn media_fingerprint(m: &Msg) -> Option<Vec<u8>> {
    use whatsapp_rust::protobuf::Message as _;
    if m.deleted || m.media.is_empty() || !matches!(m.kind.as_str(), "image" | "video" | "sticker" | "audio" | "document") {
        return None;
    }
    let bytes = unb64(&m.media)?;
    let fp = match m.kind.as_str() {
        "image" => wa::message::ImageMessage::decode_from_slice(&bytes)
            .ok()
            .and_then(|i| i.file_sha256.filter(|v| !v.is_empty()).or(i.file_enc_sha256)),
        "video" => wa::message::VideoMessage::decode_from_slice(&bytes)
            .ok()
            .and_then(|v| v.file_sha256.filter(|x| !x.is_empty()).or(v.file_enc_sha256)),
        "sticker" => wa::message::StickerMessage::decode_from_slice(&bytes)
            .ok()
            .and_then(|s| s.file_sha256.filter(|x| !x.is_empty()).or(s.file_enc_sha256)),
        "audio" => wa::message::AudioMessage::decode_from_slice(&bytes)
            .ok()
            .and_then(|a| a.file_sha256.filter(|x| !x.is_empty()).or(a.file_enc_sha256)),
        "document" => wa::message::DocumentMessage::decode_from_slice(&bytes)
            .ok()
            .and_then(|d| d.file_sha256.filter(|x| !x.is_empty()).or(d.file_enc_sha256)),
        _ => None,
    };
    fp.filter(|v| !v.is_empty())
}

/// The small preview picture WhatsApp sends with photos and videos, as a data address.
fn thumb_of(m: &Msg) -> String {
    use whatsapp_rust::protobuf::Message as _;
    if m.deleted || !matches!(m.kind.as_str(), "image" | "video") {
        return String::new();
    }
    let Some(bytes) = unb64(&m.media) else { return String::new() };
    let thumb = match m.kind.as_str() {
        "image" => wa::message::ImageMessage::decode_from_slice(&bytes).ok().and_then(|i| i.jpeg_thumbnail),
        _ => wa::message::VideoMessage::decode_from_slice(&bytes).ok().and_then(|v| v.jpeg_thumbnail),
    };
    thumb.filter(|t| !t.is_empty()).map(|t| format!("data:image/jpeg;base64,{}", b64(&t))).unwrap_or_default()
}

/// How long a voice message or video lasts, in seconds.
fn seconds_of(m: &Msg) -> u32 {
    use whatsapp_rust::protobuf::Message as _;
    let Some(bytes) = unb64(&m.media) else { return 0 };
    match m.kind.as_str() {
        "audio" => wa::message::AudioMessage::decode_from_slice(&bytes).ok().and_then(|a| a.seconds).unwrap_or(0),
        "video" => wa::message::VideoMessage::decode_from_slice(&bytes).ok().and_then(|v| v.seconds).unwrap_or(0),
        _ => 0,
    }
}

/// Answers the chat page's zdm://media/<file> requests from an account's media folder, with
/// byte ranges so videos and voice messages can seek. Only files directly in that folder are served.
pub fn serve_media(media_dir: &Path, uri: &str, range: Option<&str>) -> (u16, Vec<(&'static str, String)>, Vec<u8>) {
    use std::io::{Read, Seek, SeekFrom};
    let name = uri.split(['?', '#']).next().unwrap_or("").rsplit('/').next().unwrap_or("");
    let name = name.replace("%20", " ");
    if name.is_empty() || name.starts_with('.') || name.contains(['/', '\\']) || name != safe_name(&name) {
        return (404, vec![], vec![]);
    }
    let path = media_dir.join(&name);
    let Ok(mut f) = std::fs::File::open(&path) else { return (404, vec![], vec![]) };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let mime = match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "3gp" => "video/3gpp",
        "ogg" | "opus" => "audio/ogg",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "wav" => "audio/wav",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    };
    let mut headers = vec![
        ("Content-Type", mime.to_string()),
        ("Accept-Ranges", "bytes".to_string()),
        ("Cache-Control", "no-store".to_string()),
        ("Access-Control-Allow-Origin", "*".to_string()),
    ];
    // "bytes=start-end" or "bytes=start-"; open ranges come in 4 MiB pieces.
    let wanted = range.and_then(|r| r.trim().strip_prefix("bytes=")).and_then(|r| {
        let (a, b) = r.split_once('-')?;
        let start: u64 = a.trim().parse().ok()?;
        let end: u64 = if b.trim().is_empty() { (start + (4 << 20)).min(len).saturating_sub(1) } else { b.trim().parse::<u64>().ok()?.min(len.saturating_sub(1)) };
        (start <= end && start < len).then_some((start, end))
    });
    match wanted {
        Some((start, end)) => {
            let mut buf = vec![0u8; (end - start + 1) as usize];
            if f.seek(SeekFrom::Start(start)).is_err() || f.read_exact(&mut buf).is_err() {
                return (416, vec![], vec![]);
            }
            headers.push(("Content-Range", format!("bytes {start}-{end}/{len}")));
            (206, headers, buf)
        }
        None if range.is_some() && len > 0 => (416, vec![("Content-Range", format!("bytes */{len}"))], vec![]),
        None => {
            let mut buf = Vec::with_capacity(len as usize);
            let _ = f.read_to_end(&mut buf);
            (200, headers, buf)
        }
    }
}

/// Downloads a message's picture or file.
async fn fetch_media(client: &Client, m: &Msg) -> Result<Vec<u8>, String> {
    use whatsapp_rust::protobuf::Message as _;
    let bytes = unb64(&m.media).ok_or("This message has no file.")?;
    let limits = whatsapp_rust::download::DownloadLimits::default();
    let bad = |e: whatsapp_rust::protobuf::DecodeError| e.to_string();
    let got = match m.kind.as_str() {
        "image" => client.download(&wa::message::ImageMessage::decode_from_slice(&bytes).map_err(bad)?, limits).await,
        "video" => client.download(&wa::message::VideoMessage::decode_from_slice(&bytes).map_err(bad)?, limits).await,
        "audio" => client.download(&wa::message::AudioMessage::decode_from_slice(&bytes).map_err(bad)?, limits).await,
        "document" => client.download(&wa::message::DocumentMessage::decode_from_slice(&bytes).map_err(bad)?, limits).await,
        "sticker" => client.download(&wa::message::StickerMessage::decode_from_slice(&bytes).map_err(bad)?, limits).await,
        _ => return Err("This message has no file.".into()),
    };
    got.map_err(|e| format!("Couldn't download it: {e}"))
}

fn ext_for(m: &Msg) -> String {
    if let Some((_, e)) = m.file.rsplit_once('.').filter(|(a, e)| !a.is_empty() && e.len() <= 5) {
        return e.to_ascii_lowercase();
    }
    let mime = m.mime.split(';').next().unwrap_or("");
    match mime {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "video/mp4" => "mp4",
        "audio/ogg" => "ogg",
        "audio/mpeg" => "mp3",
        "audio/mp4" => "m4a",
        "application/pdf" => "pdf",
        _ => match m.kind.as_str() {
            "image" => "jpg",
            "sticker" => "webp",
            "video" => "mp4",
            "audio" => "ogg",
            _ => "bin",
        },
    }
    .into()
}

/// A file name that is safe on any system.
fn safe_name(name: &str) -> String {
    let n: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let n = n.trim().trim_start_matches('.').to_string();
    if n.is_empty() { "file".into() } else { n.chars().take(120).collect() }
}

/// Files that can start a program when opened (on any system DarkHub runs on).
fn runs_code(name: &str) -> bool {
    const KINDS: &[&str] = &[
        "exe", "msi", "msix", "appx", "bat", "cmd", "com", "scr", "pif", "cpl", "msc", "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf", "wsh",
        "hta", "lnk", "url", "reg", "inf", "scf", "chm", "jar", "jnlp", "iso", "img", "vhd", "vhdx", "app", "command", "dmg", "pkg", "workflow", "terminal",
        "scpt", "webloc", "desktop", "sh", "bash", "zsh", "run", "appimage", "deb", "rpm", "flatpakref", "py", "pyw", "rb", "pl", "apk", "xapk", "aab",
        "docm", "xlsm", "pptm", "xll", "library-ms", "search-ms", "settingcontent-ms",
    ];
    let name = name.trim_end_matches([' ', '.']);
    name.rsplit_once('.').is_some_and(|(_, e)| KINDS.contains(&e.to_ascii_lowercase().as_str()))
}

/// The message's file in this account's media folder, downloaded the first time.
async fn media_file(client: &Client, dir: &Path, m: &Msg) -> Result<PathBuf, String> {
    let folder = dir.join("media");
    let path = folder.join(format!("{}.{}", safe_name(&m.id), ext_for(m)));
    if path.is_file() {
        return Ok(path);
    }
    let data = fetch_media(client, m).await?;
    let _ = std::fs::create_dir_all(&folder);
    write_private(&path, &data).map_err(|e| e.to_string())?;
    Ok(path)
}

fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension("part");
    create_private(&tmp)?.write_all(data)?;
    std::fs::rename(tmp, path)
}

/// A new (or emptied) file only the person can read. Windows keeps files in the person's own
/// profile folder private already.
fn create_private(path: &Path) -> std::io::Result<std::fs::File> {
    let mut o = std::fs::OpenOptions::new();
    o.create(true).write(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(path)
}

/// Text for a message, or a short label for the kinds this view doesn't draw.
fn describe(m: &wa::Message) -> Option<String> {
    // Disappearing, view-once and edited messages wrap the real one.
    let m = m.get_base_message();
    if let Some(t) = m.text_content()
        && !t.trim().is_empty() {
            return Some(t.to_string());
        }
    let caption = |c: &Option<String>| c.as_deref().filter(|c| !c.is_empty()).map(|c| format!(" {c}")).unwrap_or_default();
    if let Some(i) = m.image_message.as_option() {
        return Some(format!("📷 Photo{}", caption(&i.caption)));
    }
    if let Some(v) = m.video_message.as_option() {
        return Some(format!("🎥 Video{}", caption(&v.caption)));
    }
    if m.audio_message.is_set() {
        return Some("🎤 Voice message".into());
    }
    if let Some(d) = m.document_message.as_option() {
        return Some(format!("📄 {}", d.file_name.clone().unwrap_or_else(|| "Document".into())));
    }
    if m.sticker_message.is_set() {
        return Some("Sticker".into());
    }
    if m.location_message.is_set() || m.live_location_message.is_set() {
        return Some("📍 Location".into());
    }
    if m.contact_message.is_set() || m.contacts_array_message.is_set() {
        return Some("👤 Contact".into());
    }
    if m.poll_creation_message.is_set() || m.poll_creation_message_v3.is_set() {
        return Some("📊 Poll".into());
    }
    None
}

enum BotEv {
    Qr(String),
    PairCode(String),
    Connected,
    /// The people blocked in WhatsApp.
    Blocked(Vec<String>),
    LoggedOut,
    /// Another device connected with this same link (WhatsApp keeps only the newest connection).
    Elsewhere,
    Disconnected,
    PairError(String),
    Message { chat: String, group: bool, push: String, msg: Msg },
    /// Old messages from the phone; `counts` is how many each chat's part held (before anything
    /// DarkHub can't show was left out), which tells when the phone has nothing older.
    History { chats: Vec<Chat>, names: Vec<(String, String)>, links: Vec<(String, String)>, counts: Vec<(String, usize)> },
    /// A saved contact: address, name, and its hidden id / phone number when given.
    Contact { jid: String, name: String, lid: Option<String>, pn: Option<String> },
    Groups(Vec<(String, String)>),
    Links(Vec<(String, String)>),
    /// The address book was fetched again from the phone (false: it couldn't be).
    ContactsSynced(bool),
    CheckContacts,
    /// A message's sender seen under both a hidden id and a phone number.
    SeenAs(String, String),
    /// Someone reacted to a message (an empty emoji takes the reaction back).
    Reaction { chat: String, target: String, sender: String, emoji: String },
    Edited { chat: String, target: String, text: String },
    Deleted { chat: String, target: String },
    /// Own messages delivered (2) or read (3).
    /// `at`: when it happened, by the receipt itself (offline receipts arrive later).
    Receipt { chat: String, ids: Vec<String>, level: u8, reader: String, at: i64 },
    PollVote { chat: String, poll: String, voter: String, voter_jid: String, payload: Vec<u8>, iv: Vec<u8> },
    PollResult { chat: String, poll: String, voter: String, names: Vec<String> },
    Starred { chat: String, id: String, on: bool },
    Group { chat: String, subject: Option<String>, desc: Option<String>, members: Vec<(String, bool)>, ephemeral: u32 },
    /// A profile picture's file ("" when there's none); None to try again later.
    Avatar { jid: String, file: Option<String> },
    /// The chat was read on another of this account's devices.
    ReadElsewhere(String),
    Typing { chat: String, sender: String, on: bool },
    /// Someone's online status: online now, or when they were last seen (0: not shared).
    Presence { from: String, online: bool, last: i64 },
    /// Something this computer sent (a file), to add to the chat.
    Sent { chat: String, msg: Msg },
    /// A typed message went out: `tmp` is the page's id for it while it was sending.
    SentText { chat: String, msg: Msg, tmp: String },
    SendFailed { chat: String, tmp: String, text: String },
    /// Pinned / muted / archived / read state changed on the phone (None leaves it).
    ChatState { chat: String, pinned: Option<i64>, mute_until: Option<i64>, archived: Option<bool>, read: Option<bool> },
    Toast(String),
}

fn history_from(hs: &wa::HistorySync) -> BotEv {
    let mut chats = Vec::new();
    let mut names: Vec<(String, String)> = Vec::new();
    let mut counts = Vec::new();
    for conv in &hs.conversations {
        let id = conv.id.clone();
        counts.push((id.clone(), conv.messages.len()));
        let group = id.ends_with("@g.us");
        let name = conv.name.clone().or_else(|| conv.display_name.clone()).unwrap_or_default();
        let mut chat = Chat {
            id: id.clone(),
            name,
            group,
            unread: conv.unread_count.unwrap_or(0),
            archived: conv.archived.unwrap_or(false),
            marked_unread: conv.marked_as_unread.unwrap_or(false),
            pinned: conv.pinned.map(|p| p as i64 * 1000).unwrap_or(0),
            mute_until: conv.mute_end_time.map(|m| m as i64).filter(|m| *m != 0).map(|m| if !(0..=4_000_000_000_000).contains(&m) { -1 } else if m < 100_000_000_000 { m * 1000 } else { m }).unwrap_or(0),
            ..Default::default()
        };
        for hm in &conv.messages {
            let Some(w) = hm.message.as_option() else { continue };
            let key = &w.key;
            let from_me = key.from_me.unwrap_or(false);
            let sender = key.participant.clone().or_else(|| w.participant.clone()).unwrap_or_else(|| id.clone());
            // Each old message carries the name its sender had then: the only name WhatsApp
            // has for group members who aren't in your contacts.
            if let Some(p) = w.push_name.as_ref().filter(|p| !from_me && !p.trim().is_empty()) {
                names.push((sender.clone(), p.clone()));
            }
            let Some(inner) = w.message.as_option() else { continue };
            let Some(mut msg) = content(inner) else { continue };
            msg.id = key.id.clone().unwrap_or_default();
            msg.from_me = from_me;
            msg.sender = sender;
            msg.ts = w.message_timestamp.unwrap_or(0) as i64;
            msg.status = if from_me { 2 } else { 0 };
            if from_me {
                use wa::web_message_info::Status as S;
                msg.wa_status = match w.status {
                    Some(S::SERVER_ACK) => 1,
                    Some(S::DELIVERY_ACK) => 2,
                    Some(S::READ) => 3,
                    Some(S::PLAYED) => 4,
                    _ => 0,
                };
                if msg.wa_status > 0 { msg.status = msg.wa_status.min(3); msg.played = msg.wa_status == 4; }
                for r in &w.user_receipt {
                    let (lvl, at) = if let Some(t) = r.played_timestamp { (4, t) } else if let Some(t) = r.read_timestamp { (3, t) } else if let Some(t) = r.receipt_timestamp { (2, t) } else { continue };
                    msg.receipts.insert(bare(&r.user_jid), (lvl, at));
                    // Played means read, read means delivered: a missing earlier time takes the later one.
                    let t = |x: Option<i64>| x.unwrap_or(0).max(0);
                    let (p, rd) = (t(r.played_timestamp), t(r.read_timestamp));
                    let rd = if rd > 0 { rd } else { p };
                    let d = t(r.receipt_timestamp);
                    msg.times.insert(bare(&r.user_jid), (if d > 0 { d } else { rd }, rd, p));
                }
            }
            if msg.kind == "poll" {
                let secret = inner.message_context_info.as_option().and_then(|c| c.message_secret.clone());
                msg.extra["secret"] = secret.map(|s| serde_json::json!(b64(&s))).unwrap_or(serde_json::Value::Null);
                msg.extra["creator"] = serde_json::json!(bare(&msg.sender));
            }
            for r in &w.reactions {
                if let (Some(k), Some(e)) = (r.key.as_option(), r.text.clone().filter(|e| !e.is_empty())) {
                    let who = if k.from_me.unwrap_or(false) { "me".to_string() } else { bare(&k.participant.clone().or_else(|| k.remote_jid.clone()).unwrap_or_default()) };
                    msg.reactions.insert(who, e);
                }
            }
            chat.messages.push(msg);
        }
        chat.messages.sort_by_key(|m| m.ts);
        chat.ts = chat.messages.last().map(|m| m.ts).unwrap_or(conv.conversation_timestamp.unwrap_or(0) as i64);
        chats.push(chat);
    }
    // The address book's latest names come after (and win over) the ones on old messages.
    names.extend(hs.pushnames.iter().filter_map(|p| Some((p.id.clone()?, p.pushname.clone()?))));
    let mut links: Vec<(String, String)> = hs
        .phone_number_to_lid_mappings
        .iter()
        .filter_map(|m| Some((m.lid_jid.clone()?, m.pn_jid.clone()?)))
        .collect();
    for conv in &hs.conversations {
        if let (Some(l), Some(p)) = (&conv.lid_jid, &conv.pn_jid) {
            links.push((l.clone(), p.clone()));
        } else if let Some(other) = conv.lid_jid.as_ref().or(conv.pn_jid.as_ref()) {
            links.push((conv.id.clone(), other.clone()));
        }
    }
    BotEv::History { chats, names, links, counts }
}

/// One native account's connection.
pub struct Session {
    tx: UnboundedSender<Cmd>,
}

impl Session {
    /// `name` is what the phone lists under Linked devices.
    pub fn start(dir: PathBuf, name: String, sink: Sink) -> Self {
        let (tx, rx) = unbounded_channel();
        std::thread::Builder::new()
            .name("native-whatsapp".into())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build() else {
                    sink(Update::Js("zdNative.status({state:'error', text:'Could not start the WhatsApp connection.'})".into()));
                    return;
                };
                rt.block_on(run(dir, name, sink, rx));
            })
            .expect("native WhatsApp thread");
        Self { tx }
    }

    pub fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Shutdown);
    }
}

fn js(sink: &Sink, call: &str, arg: serde_json::Value) {
    if call == "chats" {
        sink(Update::Chats(arg.clone()));
    }
    sink(Update::Js(format!("window.zdNative && zdNative.{call}({arg})")));
}

async fn run(dir: PathBuf, name: String, sink: Sink, mut rx: UnboundedReceiver<Cmd>) {
    let _ = std::fs::create_dir_all(&dir);
    // The link keys and messages are for this person only.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    let store_path = dir.join("chats.json");
    let db_path = dir.join("whatsapp.db");
    let mut store = Store::load(&store_path);
    // Earlier versions saved failed picture lookups as "no picture" for a week: forget those once.
    if !store.prefs.contains_key("avatars-v2") {
        store.avatars.retain(|_, (file, _)| !file.is_empty());
        store.prefs.insert("avatars-v2".into(), "1".into());
    }
    let mut phone: Option<String> = None;
    let mut open: Option<String> = None;
    let mut status = serde_json::json!({ "state": "connecting" });
    let mut dirty_since: Option<Instant> = None;
    // Notification numbers never repeat, even after a restart: an old notification tapped later can't
    // open (or answer) a newer, different chat that happened to get the same number.
    let mut next_note: u64 = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(1);
    // Messages that arrived in the open chat and haven't been seen yet, per chat.
    let mut unseen: HashMap<String, usize> = HashMap::new();
    // A voice message being recorded: its chat and the recorder.
    let mut recording: Option<(String, crate::host::Recorder)> = None;

    loop {
        // The link is in use on another device: chats stay readable here, nothing connects until
        // you choose to use it here (which moves it from the other device to this one).
        if store.elsewhere {
            status = serde_json::json!({ "state": "elsewhere" });
            js(&sink, "status", status.clone());
            js(&sink, "chats", store.list_json());
            loop {
                match rx.recv().await {
                    None | Some(Cmd::Shutdown) | Some(Cmd::Forget) => return,
                    Some(Cmd::UseHere) => break,
                    Some(Cmd::Ready) => {
                        js(&sink, "prefs", serde_json::json!(store.prefs));
                        js(&sink, "status", status.clone());
                        js(&sink, "chats", store.list_json());
                    }
                    Some(Cmd::Open(chat)) => {
                        let chat = store.canonical(&chat);
                        js(&sink, "messages", serde_json::json!({ "chat": chat, "name": store.display_name(&chat), "messages": store.messages_json(&chat, 60), "more": false }));
                    }
                    Some(Cmd::Contacts(_)) => js(&sink, "contacts", serde_json::json!({ "list": store.contacts_json(), "syncing": false })),
                    Some(_) => js(&sink, "toast", serde_json::json!("This WhatsApp link is in use on another device. Tap “Use it here” first.")),
                }
            }
            store.elsewhere = false;
            store.save(&store_path);
            status = serde_json::json!({ "state": "connecting" });
            js(&sink, "status", status.clone());
        }
        let (etx, mut erx) = unbounded_channel::<BotEv>();
        let backend = match SqliteStore::open(db_path.to_string_lossy().as_ref()).await {
            Ok(b) => b,
            Err(e) => {
                js(&sink, "status", serde_json::json!({ "state": "error", "text": format!("Couldn't open the account's storage: {e}") }));
                while let Some(c) = rx.recv().await {
                    if matches!(c, Cmd::Shutdown) {
                        return;
                    }
                }
                return;
            }
        };
        let t = etx.clone();
        let t2 = etx.clone();
        let t3 = etx.clone();
        let t4 = etx.clone();
        let t5 = etx.clone();
        let t6 = etx.clone();
        let mut builder = Bot::builder()
            .with_backend(backend)
            .with_device_props(full_history_props(&name))
            .on_qr_code(move |code, _timeout| {
                let _ = t.send(BotEv::Qr(code));
                async {}
            })
            .on_pair_code(move |code, _timeout| {
                let _ = t2.send(BotEv::PairCode(code));
                async {}
            })
            .on_connected(move |_client| {
                let _ = t3.send(BotEv::Connected);
                async {}
            })
            .on_logged_out(move |_info| {
                let _ = t4.send(BotEv::LoggedOut);
                async {}
            })
            .on_message(move |ctx| {
                let info = &ctx.info;
                for (a, b) in [(&info.source.sender, &info.source.sender_alt), (&info.source.chat, &info.source.recipient_alt)] {
                    if let Some(b) = b {
                        let _ = t5.send(BotEv::SeenAs(a.to_string(), b.to_string()));
                    }
                }
                let chat = info.source.chat.to_string();
                let base = ctx.message.get_base_message();
                let me = info.source.is_from_me;
                let sender = if me { "me".to_string() } else { bare(&info.source.sender.to_string()) };
                let ev = if let Some(pu) = base.poll_update_message.as_option() {
                    let poll = pu.poll_creation_message_key.as_option().and_then(|k| k.id.clone()).unwrap_or_default();
                    let enc = pu.vote.as_option();
                    match (poll.is_empty(), enc.and_then(|v| v.enc_payload.clone()), enc.and_then(|v| v.enc_iv.clone())) {
                        (false, Some(payload), Some(iv)) => Some(BotEv::PollVote { chat, poll, voter: sender, voter_jid: info.source.sender.to_string(), payload, iv }),
                        _ => None,
                    }
                } else if let Some(r) = base.reaction_message.as_option() {
                    r.key.as_option().and_then(|k| k.id.clone()).map(|target| BotEv::Reaction { chat, target, sender, emoji: r.text.clone().unwrap_or_default() })
                } else if let Some(pm) = base.protocol_message.as_option() {
                    let target = pm.key.as_option().and_then(|k| k.id.clone()).unwrap_or_default();
                    if let Some(new) = pm.edited_message.as_option() {
                        content(new).map(|c| BotEv::Edited { chat, target, text: c.text })
                    } else if pm.r#type == Some(wa::message::protocol_message::Type::REVOKE) && !target.is_empty() {
                        Some(BotEv::Deleted { chat, target })
                    } else {
                        None
                    }
                } else {
                    content(&ctx.message).map(|mut msg| {
                        msg.id = info.id.to_string();
                        msg.from_me = me;
                        msg.sender = info.source.sender.to_string();
                        msg.ts = info.timestamp.as_secs();
                        msg.status = if me { 1 } else { 0 };
                        if msg.kind == "poll" {
                            let secret = ctx.message.message_context_info.as_option().and_then(|c| c.message_secret.clone());
                            msg.extra["secret"] = secret.map(|s| serde_json::json!(b64(&s))).unwrap_or(serde_json::Value::Null);
                            msg.extra["creator"] = serde_json::json!(bare(&info.source.sender.to_string()));
                        }
                        BotEv::Message { chat, group: info.source.is_group, push: info.push_name.to_string(), msg }
                    })
                };
                if let Some(ev) = ev {
                    let _ = t5.send(ev);
                }
                async {}
            })
            .on_event_for(
                &[
                    EventKind::HistorySync,
                    EventKind::Disconnected,
                    EventKind::PairError,
                    EventKind::PairingCodeError,
                    EventKind::ContactUpdate,
                    EventKind::Receipt,
                    EventKind::ChatPresence,
                    EventKind::PinUpdate,
                    EventKind::StarUpdate,
                    EventKind::MuteUpdate,
                    EventKind::ArchiveUpdate,
                    EventKind::MarkChatAsReadUpdate,
                    EventKind::Presence,
                ],
                move |event, _client| {
                    let ev = match &*event {
                        Event::Receipt(r) => {
                            // Their other address (the phone number behind a hidden id) is matched first,
                            // so the receipt counts for the right person and chat.
                            for (a, b) in [(&r.source.sender, &r.source.sender_alt), (&r.source.chat, &r.source.recipient_alt)] {
                                if let Some(b) = b {
                                    let _ = t6.send(BotEv::SeenAs(a.to_string(), b.to_string()));
                                }
                            }
                            let chat = r.source.chat.to_string();
                            let ids = r.message_ids.iter().map(|i| i.to_string()).collect();
                            let (reader, at) = (r.source.sender.to_string(), r.timestamp.as_secs());
                            match r.r#type {
                                ReceiptType::Delivered => Some(BotEv::Receipt { chat, ids, level: 2, reader, at }),
                                ReceiptType::Read => Some(BotEv::Receipt { chat, ids, level: 3, reader, at }),
                                ReceiptType::Played => Some(BotEv::Receipt { chat, ids, level: 4, reader, at }),
                                // You read it (or played it) on another device, your phone say.
                                ReceiptType::ReadSelf | ReceiptType::PlayedSelf => Some(BotEv::ReadElsewhere(chat)),
                                _ => None,
                            }
                        }
                        Event::StarUpdate(u) => Some(BotEv::Starred {
                            chat: u.chat_jid.to_string(),
                            id: u.message_id.clone(),
                            on: u.action.starred.unwrap_or(false),
                        }),
                        Event::PinUpdate(u) => Some(BotEv::ChatState {
                            chat: u.jid.to_string(),
                            pinned: Some(if u.action.pinned.unwrap_or(false) { u.timestamp.as_millis().max(1) } else { 0 }),
                            mute_until: None,
                            archived: None,
                            read: None,
                        }),
                        Event::MuteUpdate(u) => Some(BotEv::ChatState {
                            chat: u.jid.to_string(),
                            pinned: None,
                            mute_until: Some(if u.action.muted.unwrap_or(false) { u.action.mute_end_timestamp.filter(|t| *t > 0).unwrap_or(-1) } else { 0 }),
                            archived: None,
                            read: None,
                        }),
                        Event::ArchiveUpdate(u) => Some(BotEv::ChatState {
                            chat: u.jid.to_string(),
                            pinned: None,
                            mute_until: None,
                            archived: Some(u.action.archived.unwrap_or(false)),
                            read: None,
                        }),
                        Event::MarkChatAsReadUpdate(u) => Some(BotEv::ChatState {
                            chat: u.jid.to_string(),
                            pinned: None,
                            mute_until: None,
                            archived: None,
                            read: Some(u.action.read.unwrap_or(true)),
                        }),
                        Event::Presence(p) => Some(BotEv::Presence {
                            from: p.from.to_string(),
                            online: p.status == whatsapp_rust::PresenceStatus::Available,
                            last: p.last_seen.map(|t| t.as_secs()).unwrap_or(0),
                        }),
                        Event::ChatPresence(p) => Some(BotEv::Typing {
                            chat: p.source.chat.to_string(),
                            sender: p.source.sender.to_string(),
                            on: !matches!(p.state, ChatActivity::Idle),
                        }),
                        Event::HistorySync(h) => h.get().map(history_from),
                        Event::ContactUpdate(c) => {
                            let a = &c.action;
                            let name = a.full_name.clone().filter(|n| !n.trim().is_empty()).or_else(|| a.first_name.clone()).unwrap_or_default();
                            Some(BotEv::Contact { jid: c.jid.to_string(), name, lid: a.lid_jid.clone(), pn: a.pn_jid.clone() })
                        }
                        Event::Disconnected(_) => Some(BotEv::Disconnected),
                        Event::StreamReplaced(_) => Some(BotEv::Elsewhere),
                        Event::PairError(e) => Some(BotEv::PairError(format!("{e:?}"))),
                        Event::PairingCodeError(e) => Some(BotEv::PairError(format!("{e:?}"))),
                        _ => None,
                    };
                    if let Some(ev) = ev {
                        let _ = t6.send(ev);
                    }
                    async {}
                },
            );
        if let Some(p) = &phone {
            builder = builder.with_pair_code(PairCodeOptions { phone_number: p.clone(), ..Default::default() });
        }
        let bot = match builder.build().await {
            Ok(b) => b,
            Err(e) => {
                js(&sink, "status", serde_json::json!({ "state": "error", "text": format!("Couldn't start: {e}") }));
                return;
            }
        };
        // For work done on the side (group names, address book, hidden-id lookups).
        let side = etx;
        let client = bot.client();
        // Profile pictures are looked up one at a time, gently: asking for many at once gets refused.
        let (avatar_q, mut avatar_rx) = unbounded_channel::<String>();
        {
            let (c, tx, dir) = (client.clone(), side.clone(), dir.clone());
            tokio::spawn(async move {
                while let Some(j) = avatar_rx.recv().await {
                    let r = fetch_avatar(&c, &dir, &j).await;
                    if cfg!(debug_assertions) && std::env::var_os("DARKHUB_TRACE").is_some() {
                        eprintln!("avatar {}: {:?}", j.split('@').nth(1).unwrap_or(""), r.as_ref().map(|f| f.is_some()));
                    }
                    let _ = tx.send(BotEv::Avatar { jid: j, file: r.ok().map(|f| f.unwrap_or_default()) });
                    tokio::time::sleep(Duration::from_millis(350)).await;
                }
            });
        }
        // Typed messages go out one at a time, in order, without holding up everything else.
        let (send_q, mut send_rx) = unbounded_channel::<(String, Jid, wa::Message, u32, Msg, String)>();
        {
            let (c, tx) = (client.clone(), side.clone());
            tokio::spawn(async move {
                while let Some((chat, jid, message, timer, mut msg, tmp)) = send_rx.recv().await {
                    let mut last_err = String::new();
                    let mut sent_ok = None;
                    for attempt in 0..3u8 {
                        if attempt > 0 {
                            let delay_ms = if attempt == 1 { 1500 } else { 3500 };
                            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                        }
                        match send_with_timer(&c, &jid, message.clone(), timer).await {
                            Ok(sent) => {
                                sent_ok = Some(sent);
                                break;
                            }
                            Err(e) => {
                                let retryable = !matches!(
                                    e,
                                    whatsapp_rust::SendError::InvalidRequest(_)
                                        | whatsapp_rust::SendError::MessageRef(_)
                                        | whatsapp_rust::SendError::InvalidSecret(_)
                                        | whatsapp_rust::SendError::RecipientNoLid(_)
                                );
                                last_err = e.to_string();
                                if !retryable {
                                    break;
                                }
                            }
                        }
                    }
                    match sent_ok {
                        Some(sent) => {
                            msg.id = sent.message_id.to_string();
                            msg.ts = chrono_now();
                            let _ = tx.send(BotEv::SentText { chat, msg, tmp });
                        }
                        None => {
                            let _ = tx.send(BotEv::SendFailed { chat, tmp, text: format!("Not sent: {last_err}") });
                        }
                    }
                }
            });
        }
        // "Hide that I'm online": DarkHub never announces you as available (WhatsApp would otherwise
        // show you online whenever it's connected, around the clock, and stop the phone's notifications).
        let hidden = store.hides_online();
        client.set_presence_policy(if hidden { whatsapp_rust::PresencePolicy::Manual } else { whatsapp_rust::PresencePolicy::Automatic });
        let mut handle = Some(bot.spawn());
        let mut restart = false;
        let mut wipe = false;
        let mut tick = tokio::time::interval(Duration::from_secs(2));
        // The chat list is rebuilt at most four times a second, not after every single change.
        let mut fast = tokio::time::interval(Duration::from_millis(250));
        let mut list_dirty = false;
        // How many of the open chat's newest messages are shown.
        let mut shown = PAGE;
        // The store is written at most every 20 seconds (it holds every chat; writing it is the
        // costliest thing the engine does) and always when the engine stops.
        let mut last_save = Instant::now();
        let mut blocklist_at: Option<Instant> = None;
        // Names changed: redraw the list on the next tick (contacts arrive by the hundred).
        let mut refresh_names = false;
        // Groups whose members were asked for this session (their ticks count them).
        let mut members_asked: std::collections::HashSet<String> = std::collections::HashSet::new();
        // Group notifications waiting a moment for the group's name: (chat, nid, body, since).
        let mut waiting_notes: Vec<(String, u64, String, Instant)> = Vec::new();
        // Receipts that came before their message: (chat, id, level, reader, at, since).
        let mut early_receipts: Vec<(String, String, u8, String, i64, Instant)> = Vec::new();
        // People's online status (online now, last seen) and whose is being watched on this connection.
        let mut seen: HashMap<String, (bool, i64)> = HashMap::new();
        let mut watched: std::collections::HashSet<String> = std::collections::HashSet::new();
        // "Get all history from the phone", while it runs.
        let mut backfill: Option<Backfill> = None;
        // The contact list is being fetched from the phone again.
        let mut contacts_syncing = false;

        loop {
            tokio::select! {
                cmd = rx.recv() => {
                    let Some(cmd) = cmd else { break };
                    match cmd {
                        Cmd::Shutdown => {
                            store.save(&store_path);
                            if let Some(h) = handle.take() {
                                let _ = tokio::time::timeout(Duration::from_secs(3), h.shutdown()).await;
                            }
                            return;
                        }
                        Cmd::Ready => {
                            js(&sink, "prefs", serde_json::json!(store.prefs));
                            js(&sink, "scheduled", scheduled_json(&store));
                            js(&sink, "status", status.clone());
                            list_dirty = true;
                            if let Some(o) = &open {
                                js(&sink, "messages", serde_json::json!({ "chat": o, "name": store.display_name(o), "messages": store.messages_json(o, shown), "more": store.has_more(o, shown) }));
                            }
                        }
                        Cmd::Open(raw) => {
                            let chat = store.canonical(&raw);
                            let waiting = store.chats.get(&chat).map(|c| c.unread as usize).unwrap_or(0) + unseen.remove(&chat).unwrap_or(0);
                            let held = send_read(&client, &store, &chat, waiting);
                            if let Some(c) = store.chats.get_mut(&chat) {
                                c.unread = 0;
                                // Marking it read on the phone too, but not when blue ticks were held back:
                                // the phone is left to show it unread rather than risk it telling them.
                                if std::mem::take(&mut c.marked_unread) && !held {
                                    chat_action(&client, &sink, &chat, "read", 0);
                                }
                            }
                            shown = PAGE;
                            js(&sink, "messages", serde_json::json!({ "chat": chat, "requested": raw, "name": store.display_name(&chat), "messages": store.messages_json(&chat, shown), "more": store.has_more(&chat, shown) }));
                            // Online / last seen, for one-to-one chats: what's known now, then live.
                            js(&sink, "presence", presence_json(&chat, seen.get(&chat)));
                            watch_presence(&client, &mut watched, &chat);
                            open = Some(chat);
                            list_dirty = true;
                            send_unread(&sink, &store);
                            dirty_since.get_or_insert_with(Instant::now);
                        }
                        Cmd::Contacts(sync) => {
                            if sync && !contacts_syncing {
                                contacts_syncing = true;
                                sync_contacts(&client, &side);
                            }
                            js(&sink, "contacts", serde_json::json!({ "list": store.contacts_json(), "syncing": contacts_syncing }));
                        }
                        Cmd::Backfill { chat, stop } => {
                            if stop {
                                if let Some(b) = backfill.take() {
                                    js(&sink, "toast", serde_json::json!(format!("Stopped. {} older messages came from your phone.", b.got)));
                                }
                                js(&sink, "backfill", serde_json::json!({ "active": false }));
                                continue;
                            }
                            let mut queue: Vec<&Chat> = store.chats.values().filter(|c| c.id != STATUS && !store.hidden(&c.id) && !c.messages.is_empty() && (chat.is_empty() || c.id == store.canonical(&chat))).collect();
                            // The newest chats first: those are the ones people scroll back in.
                            queue.sort_by_key(|c| std::cmp::Reverse(c.ts));
                            let queue: std::collections::VecDeque<String> = queue.into_iter().map(|c| c.id.clone()).collect();
                            if queue.is_empty() {
                                js(&sink, "toast", serde_json::json!("No chats to fill in yet."));
                                continue;
                            }
                            backfill = Some(Backfill { total: queue.len(), queue, ..Default::default() });
                            if status["state"] == "ready" {
                                next_backfill(&mut backfill, &store, &client, &sink);
                            } else {
                                // The next tick after connecting starts it.
                                js(&sink, "toast", serde_json::json!("Waiting for the connection: history starts coming as soon as DarkHub is connected (keep your phone online)."));
                            }
                        }
                        Cmd::ShowOnline(show) => {
                            if show { store.prefs.remove("online"); } else { store.prefs.insert("online".into(), "hidden".into()); }
                            dirty_since.get_or_insert_with(Instant::now);
                            client.set_presence_policy(if show { whatsapp_rust::PresencePolicy::Automatic } else { whatsapp_rust::PresencePolicy::Manual });
                            let c = client.clone();
                            tokio::spawn(async move { let _ = if show { c.presence().set_available().await } else { c.presence().set_unavailable().await }; });
                            js(&sink, "prefs", serde_json::json!(store.prefs));
                        }
                        Cmd::ChatAction { chat, action, hours } => {
                            let chat = store.canonical(&chat);
                            let mut held = false;
                            if let Some(c) = store.chats.get_mut(&chat) {
                                match action.as_str() {
                                    "pin" => c.pinned = chrono_now() * 1000,
                                    "unpin" => c.pinned = 0,
                                    "mute" => c.mute_until = if hours > 0 { (chrono_now() + hours * 3600) * 1000 } else { -1 },
                                    "unmute" => c.mute_until = 0,
                                    "archive" => c.archived = true,
                                    "unarchive" => c.archived = false,
                                    "unread" => c.marked_unread = true,
                                    "read" => {
                                        c.marked_unread = false;
                                        let n = c.unread as usize;
                                        c.unread = 0;
                                        held = send_read(&client, &store, &chat, n);
                                    }
                                    _ => continue,
                                }
                            }
                            if !held { chat_action(&client, &sink, &chat, &action, hours); }
                            list_dirty = true;
                            send_unread(&sink, &store);
                            dirty_since.get_or_insert_with(Instant::now);
                        }
                        Cmd::ReadAll => {
                            let ids: Vec<String> = store.chats.values().filter(|c| c.unread > 0 || c.marked_unread).map(|c| c.id.clone()).collect();
                            for id in &ids {
                                let n = store.chats.get(id).map(|c| c.unread as usize).unwrap_or(0);
                                let held = send_read(&client, &store, id, n);
                                if let Some(c) = store.chats.get_mut(id) {
                                    c.unread = 0;
                                    c.marked_unread = false;
                                }
                                if !held { chat_action(&client, &sink, id, "read", 0); }
                            }
                            list_dirty = true;
                            send_unread(&sink, &store);
                            js(&sink, "toast", serde_json::json!(if ids.is_empty() { "Nothing unread.".to_string() } else { format!("Marked {} chat{} as read.", ids.len(), if ids.len() == 1 { "" } else { "s" }) }));
                            dirty_since.get_or_insert_with(Instant::now);
                        }
                        Cmd::Forward { chat, id, to } => {
                            let chat = store.canonical(&chat);
                            let Some(m) = store.find(&chat, &id).cloned() else { continue };
                            let Some(message) = forward_message(&m) else {
                                js(&sink, "toast", serde_json::json!("This message can't be forwarded."));
                                continue;
                            };
                            let targets: Vec<String> = to.iter().map(|t| store.canonical(t)).take(5).collect();
                            js(&sink, "toast", serde_json::json!(format!("Forwarding to {}…", targets.iter().map(|t| store.display_name(t)).collect::<Vec<_>>().join(", "))));
                            let (c, tx) = (client.clone(), side.clone());
                            tokio::spawn(async move {
                                for target in targets {
                                    let Ok(jid) = target.parse::<Jid>() else { continue };
                                    match c.send_message(jid, message.clone()).await {
                                        Ok(sent) => {
                                            let mut copy = m.clone();
                                            copy.id = sent.message_id.to_string();
                                            copy.from_me = true;
                                            copy.sender = String::new();
                                            copy.ts = chrono_now();
                                            copy.status = 1;
                                            copy.quote = None;
                                            copy.reactions.clear();
                                            copy.edited = false;
                                            let _ = tx.send(BotEv::Sent { chat: target, msg: copy });
                                        }
                                        Err(e) => { let _ = tx.send(BotEv::Toast(format!("Couldn't forward it: {e}"))); }
                                    }
                                }
                            });
                        }
                        Cmd::RecordStart(chat) => {
                            let chat = store.canonical(&chat);
                            match crate::host::Recorder::start(&dir.join("media")) {
                                Ok(r) => {
                                    recording = Some((chat, r));
                                    js(&sink, "recording", serde_json::json!({ "on": true }));
                                }
                                Err(e) => js(&sink, "recording", serde_json::json!({ "on": false, "error": e })),
                            }
                        }
                        Cmd::RecordStop { send } => {
                            let Some((chat, r)) = recording.take() else { continue };
                            js(&sink, "recording", serde_json::json!({ "on": false }));
                            let (c, tx, dir) = (client.clone(), side.clone(), dir.clone());
                            tokio::spawn(async move {
                                let done = tokio::task::spawn_blocking(move || r.finish()).await;
                                let Ok(Ok((data, secs))) = done else {
                                    let _ = tx.send(BotEv::Toast("The recording didn't work.".into()));
                                    return;
                                };
                                if !send || secs < 1 {
                                    return;
                                }
                                match send_voice(&c, &dir, &chat, data, secs).await {
                                    Ok(msg) => { let _ = tx.send(BotEv::Sent { chat, msg }); }
                                    Err(e) => { let _ = tx.send(BotEv::Toast(e)); }
                                }
                            });
                        }
                        Cmd::Vote { chat, id, options } => {
                            let chat = store.canonical(&chat);
                            let Some(m) = store.find(&chat, &id).cloned() else { continue };
                            let (Some(secret), Some(creator)) = (m.extra["secret"].as_str().and_then(unb64), m.extra["creator"].as_str().map(String::from)) else {
                                js(&sink, "toast", serde_json::json!("This poll can only be answered on your phone."));
                                continue;
                            };
                            let Ok(jid) = chat.parse::<Jid>() else { continue };
                            let Ok(creator_jid) = (if creator.is_empty() || m.from_me { store.me.first().cloned().unwrap_or_default() } else { creator }).parse::<Jid>() else { continue };
                            match client.polls().vote_raw(jid, &id, &creator_jid, &secret, &options).await {
                                Ok(_) => {
                                    if let Some(t) = store.find_mut(&chat, &id) {
                                        t.extra["votes"]["me"] = serde_json::json!(options);
                                    }
                                    update_msg(&sink, &store, &chat, &id);
                                    dirty_since.get_or_insert_with(Instant::now);
                                }
                                Err(e) => js(&sink, "toast", serde_json::json!(format!("Couldn't vote: {e}"))),
                            }
                        }
                        Cmd::CreatePoll { chat, question, options, multi } => {
                            let chat = store.canonical(&chat);
                            let options: Vec<String> = options.into_iter().map(|o| o.trim().to_string()).filter(|o| !o.is_empty()).take(12).collect();
                            if question.trim().is_empty() || options.len() < 2 {
                                js(&sink, "toast", serde_json::json!("A poll needs a question and at least two options."));
                                continue;
                            }
                            let Ok(jid) = chat.parse::<Jid>() else { continue };
                            let (c, tx) = (client.clone(), side.clone());
                            tokio::spawn(async move {
                                // 1: one answer; 0: as many as people like.
                                match c.polls().create(jid, question.trim(), &options, if multi { 0 } else { 1 }).await {
                                    Ok(created) => {
                                        let msg = Msg {
                                            id: created.send_result().message_id.to_string(),
                                            from_me: true,
                                            ts: chrono_now(),
                                            status: 1,
                                            kind: "poll".into(),
                                            text: question.trim().to_string(),
                                            extra: serde_json::json!({
                                                "options": options, "multi": multi, "votes": {},
                                                "secret": b64(created.secret().as_bytes()), "creator": bare(&created.creator().to_string()),
                                            }),
                                            ..Default::default()
                                        };
                                        let _ = tx.send(BotEv::Sent { chat, msg });
                                    }
                                    Err(e) => { let _ = tx.send(BotEv::Toast(format!("Couldn't create the poll: {e}"))); }
                                }
                            });
                        }
                        Cmd::Star { chat, id, on } => {
                            let chat = store.canonical(&chat);
                            let Some(m) = store.find(&chat, &id).cloned() else { continue };
                            if let Some(t) = store.find_mut(&chat, &id) { t.starred = on; }
                            update_msg(&sink, &store, &chat, &id);
                            dirty_since.get_or_insert_with(Instant::now);
                            let (c, sink2) = (client.clone(), sink.clone());
                            let group = chat.ends_with("@g.us");
                            tokio::spawn(async move {
                                let (Ok(cj), Ok(mid)) = (chat.parse::<Jid>(), whatsapp_rust::MessageId::new(&m.id)) else { return };
                                let sender: Option<Jid> = if group && !m.from_me { m.sender.parse().ok() } else { None };
                                let Ok(r) = whatsapp_rust::MessageRef::new(&cj, mid, sender.as_ref(), m.from_me) else { return };
                                let done = if on { c.chat_actions().star_message(&r).await } else { c.chat_actions().unstar_message(&r).await };
                                if let Err(e) = done {
                                    js(&sink2, "toast", serde_json::json!(format!("Your phone didn't get the star: {e}")));
                                }
                            });
                        }
                        Cmd::SearchAll(q) => {
                            let sq = SearchQuery::parse(&q);
                            let q = sq.words.clone();
                            let mut hits: Vec<(&Chat, &Msg)> = Vec::new();
                            if sq.ready() {
                                for c in store.chats.values().filter(|c| c.id != STATUS) {
                                    if let Some(want) = &sq.chat
                                        && !store.display_name(&c.id).to_lowercase().contains(want.as_str()) { continue }
                                    let group = c.id.ends_with("@g.us");
                                    for m in c.messages.iter().filter(|m| !m.deleted) {
                                        let who = || if m.from_me { String::new() } else if group { store.display_name(&m.sender) } else { store.display_name(&c.id) };
                                        if sq.matches(m, who) {
                                            hits.push((c, m));
                                        }
                                    }
                                }
                            }
                            hits.sort_by_key(|h| std::cmp::Reverse(h.1.ts));
                            let results: Vec<serde_json::Value> = hits.iter().take(100).map(|(c, m)| {
                                let mut shown = (*m).clone();
                                shown.text = store.render_text(m);
                                serde_json::json!({ "chat": c.id, "name": store.display_name(&c.id), "id": m.id, "text": label(&shown), "ts": m.ts, "me": m.from_me })
                            }).collect();
                            js(&sink, "searchResults", serde_json::json!({ "q": q, "ready": sq.ready(), "results": results, "more": hits.len() > 100 }));
                        }
                        Cmd::ReadReceipts(change) => {
                            // Your account's setting decides whether you see others' blue ticks at all
                            // (WhatsApp's rule: off means nobody's, both ways). DarkHub's own choices only
                            // hold back yours, so with this on you keep seeing theirs.
                            let (c, sink2) = (client.clone(), sink.clone());
                            tokio::spawn(async move {
                                use whatsapp_rust::wacore::iq::privacy::{PrivacyCategory, PrivacyValue};
                                if let Some(on) = change {
                                    let value = if on { PrivacyValue::All } else { PrivacyValue::None };
                                    match c.set_privacy_setting(PrivacyCategory::ReadReceipts, value).await {
                                        // The connection reads the setting only when it connects: told now, so
                                        // blue ticks go out (or stop) at once rather than after the next reconnect.
                                        Ok(_) => {
                                            let pm = c.persistence_manager();
                                            pm.process_command(whatsapp_rust::wacore::store::commands::DeviceCommand::SetReadReceiptsDisabled(!on)).await;
                                            let _ = pm.flush().await;
                                        }
                                        Err(e) => js(&sink2, "toast", serde_json::json!(format!("WhatsApp didn't take the change: {e}"))),
                                    }
                                }
                                let state = match c.fetch_privacy_settings().await {
                                    Ok(r) => match r.get_value(&PrivacyCategory::ReadReceipts) {
                                        Some(PrivacyValue::None) => "off",
                                        Some(_) => "on",
                                        None => "unknown",
                                    },
                                    Err(_) => "unknown",
                                };
                                js(&sink2, "readReceipts", serde_json::json!({ "state": state, "changed": change.is_some() }));
                            });
                        }
                        Cmd::Starred => {
                            let mut all: Vec<(&Chat, &Msg)> = store.chats.values().flat_map(|c| c.messages.iter().filter(|m| m.starred && !m.deleted).map(move |m| (c, m))).collect();
                            all.sort_by_key(|h| std::cmp::Reverse(h.1.ts));
                            let list: Vec<serde_json::Value> = all.iter().take(300).map(|(c, m)| {
                                let mut shown = (*m).clone();
                                shown.text = store.render_text(m);
                                serde_json::json!({ "chat": c.id, "name": store.display_name(&c.id), "id": m.id, "text": label(&shown), "ts": m.ts, "me": m.from_me })
                            }).collect();
                            js(&sink, "starredList", serde_json::json!(list));
                        }
                        Cmd::GroupInfo(chat) => {
                            let chat = store.canonical(&chat);
                            if !chat.ends_with("@g.us") {
                                let c = store.chats.get(&chat);
                                js(&sink, "groupInfo", serde_json::json!({ "chat": chat, "group": false, "name": store.display_name(&chat),
                                    "number": chat.split('@').next(), "ephemeral": c.map(|c| c.ephemeral).unwrap_or(0) }));
                                continue;
                            }
                            send_group_info(&sink, &store, &chat);
                            members_asked.insert(chat.clone());
                            fetch_group(&client, &side, chat);
                        }
                        Cmd::GroupSubject { chat, subject } => {
                            let chat = store.canonical(&chat);
                            let trimmed = subject.trim().to_string();
                            let Ok(jid) = chat.parse::<Jid>() else { continue };
                            let valid = match GroupSubject::new(&trimmed) {
                                Ok(v) => v,
                                Err(e) => {
                                    js(&sink, "toast", serde_json::json!(format!("Group name not valid: {e}")));
                                    continue;
                                }
                            };
                            match client.groups().set_subject(jid, valid).await {
                                Ok(()) => {
                                    if let Some(c) = store.chats.get_mut(&chat) {
                                        c.name = trimmed;
                                    }
                                    list_dirty = true;
                                    send_group_info(&sink, &store, &chat);
                                    js(&sink, "toast", serde_json::json!("Group name updated."));
                                    dirty_since.get_or_insert_with(Instant::now);
                                }
                                Err(e) => js(&sink, "toast", serde_json::json!(format!("Couldn't rename group: {e}"))),
                            }
                        }
                        Cmd::GroupDescription { chat, desc } => {
                            let chat = store.canonical(&chat);
                            let trimmed = desc.trim().to_string();
                            let Ok(jid) = chat.parse::<Jid>() else { continue };
                            let parsed = if trimmed.is_empty() {
                                None
                            } else {
                                match GroupDescription::new(&trimmed) {
                                    Ok(v) => Some(v),
                                    Err(e) => {
                                        js(&sink, "toast", serde_json::json!(format!("Description not valid: {e}")));
                                        continue;
                                    }
                                }
                            };
                            match client.groups().set_description(jid, parsed, PreviousDescription::Resolve).await {
                                Ok(()) => {
                                    let key = format!("desc:{chat}");
                                    if trimmed.is_empty() {
                                        store.prefs.remove(&key);
                                    } else {
                                        store.prefs.insert(key, trimmed);
                                    }
                                    send_group_info(&sink, &store, &chat);
                                    js(&sink, "toast", serde_json::json!("Group description updated."));
                                    dirty_since.get_or_insert_with(Instant::now);
                                }
                                Err(e) => js(&sink, "toast", serde_json::json!(format!("Couldn't update description: {e}"))),
                            }
                        }
                        Cmd::GroupPicture { chat, data } => {
                            let chat = store.canonical(&chat);
                            let Ok(jid) = chat.parse::<Jid>() else { continue };
                            if data.is_empty() {
                                match client.groups().remove_profile_picture(jid).await {
                                    Ok(_) => {
                                        store.avatars.insert(chat.clone(), (String::new(), chrono_now()));
                                        send_group_info(&sink, &store, &chat);
                                        list_dirty = true;
                                        js(&sink, "toast", serde_json::json!("Group photo removed."));
                                        dirty_since.get_or_insert_with(Instant::now);
                                    }
                                    Err(e) => js(&sink, "toast", serde_json::json!(format!("Couldn't remove group photo: {e}"))),
                                }
                            } else {
                                let Some(raw) = unb64(&data) else {
                                    js(&sink, "toast", serde_json::json!("Couldn't read that picture."));
                                    continue;
                                };
                                let jpeg = match image::load_from_memory(&raw) {
                                    Ok(img) => {
                                        let resized = if img.width() > 640 || img.height() > 640 {
                                            img.resize(640, 640, image::imageops::FilterType::Triangle)
                                        } else {
                                            img
                                        };
                                        let mut buf = std::io::Cursor::new(Vec::new());
                                        if resized.to_rgb8().write_to(&mut buf, image::ImageFormat::Jpeg).is_ok() {
                                            buf.into_inner()
                                        } else {
                                            Vec::new()
                                        }
                                    }
                                    Err(_) => Vec::new(),
                                };
                                if jpeg.is_empty() {
                                    js(&sink, "toast", serde_json::json!("Couldn't process that image file."));
                                    continue;
                                }
                                match client.groups().set_profile_picture(jid, jpeg).await {
                                    Ok(_) => {
                                        store.avatars.remove(&chat);
                                        let _ = avatar_q.send(chat.clone());
                                        js(&sink, "toast", serde_json::json!("Group photo updated."));
                                        dirty_since.get_or_insert_with(Instant::now);
                                    }
                                    Err(e) => js(&sink, "toast", serde_json::json!(format!("Couldn't update group photo: {e}"))),
                                }
                            }
                        }
                        Cmd::GroupMembers { chat, action, members } => {
                            let chat = store.canonical(&chat);
                            let Ok(jid) = chat.parse::<Jid>() else { continue };
                            let jids: Vec<Jid> = members
                                .iter()
                                .filter_map(|m| {
                                    let s = m.trim();
                                    if s.contains('@') {
                                        s.parse::<Jid>().ok()
                                    } else {
                                        let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
                                        if digits.len() >= 6 { format!("{digits}@s.whatsapp.net").parse::<Jid>().ok() } else { None }
                                    }
                                })
                                .collect();
                            if jids.is_empty() {
                                js(&sink, "toast", serde_json::json!("Enter a valid contact or phone number."));
                                continue;
                            }
                            let res = match action.as_str() {
                                "add" => client.groups().add_participants(&jid, &jids).await.map(|_| "Added to the group."),
                                "remove" => client.groups().remove_participants(&jid, &jids).await.map(|_| "Removed from the group."),
                                "promote" => client.groups().promote_participants(&jid, &jids).await.map(|_| "Made group admin."),
                                "demote" => client.groups().demote_participants(&jid, &jids).await.map(|_| "Removed admin role."),
                                _ => continue,
                            };
                            match res {
                                Ok(msg) => {
                                    js(&sink, "toast", serde_json::json!(msg));
                                    fetch_group(&client, &side, chat);
                                }
                                Err(e) => js(&sink, "toast", serde_json::json!(format!("Group change failed: {e}"))),
                            }
                        }
                        Cmd::GroupLeave(chat) => {
                            let chat = store.canonical(&chat);
                            let Ok(jid) = chat.parse::<Jid>() else { continue };
                            match client.groups().leave(jid).await {
                                Ok(()) => {
                                    if let Some(ms) = store.members.get_mut(&chat) {
                                        let me = store.me.clone();
                                        ms.retain(|(id, _)| !me.contains(&bare(id)));
                                    }
                                    send_group_info(&sink, &store, &chat);
                                    js(&sink, "toast", serde_json::json!("You left the group."));
                                    dirty_since.get_or_insert_with(Instant::now);
                                }
                                Err(e) => js(&sink, "toast", serde_json::json!(format!("Couldn't leave group: {e}"))),
                            }
                        }
                        Cmd::SetTimer { chat, secs } => {
                            let chat = store.canonical(&chat);
                            let Ok(jid) = chat.parse::<Jid>() else { continue };
                            let done = if chat.ends_with("@g.us") {
                                client.groups().set_ephemeral(jid, secs).await.map_err(|e| e.to_string())
                            } else {
                                client.set_chat_disappearing_timer(jid, secs).await.map(|_| ()).map_err(|e| e.to_string())
                            };
                            match done {
                                Ok(()) => {
                                    if let Some(c) = store.chats.get_mut(&chat) { c.ephemeral = secs; }
                                    js(&sink, "timer", serde_json::json!({ "chat": chat, "secs": secs }));
                                    js(&sink, "toast", serde_json::json!(if secs == 0 { "Disappearing messages off.".to_string() } else { format!("New messages disappear after {}.", timer_label(secs)) }));
                                    dirty_since.get_or_insert_with(Instant::now);
                                }
                                Err(e) => js(&sink, "toast", serde_json::json!(format!("Couldn't change the timer: {e}"))),
                            }
                        }
                        Cmd::Status => {
                            let cutoff = chrono_now() - 48 * 3600;
                            let list: Vec<serde_json::Value> = store.chats.get(STATUS).map(|c| c.messages.iter().rev().filter(|m| m.ts >= cutoff && !m.deleted).take(100).map(|m| {
                                serde_json::json!({ "id": m.id, "who": if m.from_me { "You".to_string() } else { store.display_name(&m.sender).trim_start_matches("~ ").to_string() },
                                    "sender": bare(&m.sender), "kind": m.kind, "text": store.render_text(m), "ts": m.ts, "thumb": thumb_of(m) })
                            }).collect()).unwrap_or_default();
                            js(&sink, "statusList", serde_json::json!(list));
                        }
                        Cmd::Schedule { chat, text, at } => {
                            let chat = store.canonical(&chat);
                            if text.trim().is_empty() || at <= chrono_now() { continue; }
                            let id = (chrono_now() as u64) * 1000 + store.scheduled.len() as u64;
                            store.scheduled.push(Scheduled { id, chat, text, at });
                            js(&sink, "scheduled", scheduled_json(&store));
                            js(&sink, "toast", serde_json::json!("Scheduled. DarkHub sends it at that time if it's running then."));
                            dirty_since.get_or_insert_with(Instant::now);
                        }
                        Cmd::Unschedule(id) => {
                            store.scheduled.retain(|s| s.id != id);
                            js(&sink, "scheduled", scheduled_json(&store));
                            dirty_since.get_or_insert_with(Instant::now);
                        }
                        Cmd::Info { chat, id } => {
                            let chat = store.canonical(&chat);
                            let Some(m) = store.find(&chat, &id) else { continue };
                            let list = |level: u8| -> Vec<serde_json::Value> {
                                // The time of that step (read time in "Read by"), else the latest receipt's.
                                let step = |who: &String, ts: i64| m.times.get(who).map(|t| match level { 2 => t.0, 3 => t.1, _ => t.2 }).filter(|t| *t > 0).unwrap_or(ts);
                                let mut v: Vec<(&String, i64)> = m.receipts.iter().filter(|(who, (l, _))| *l == level && !store.is_me(&store.canonical(who))).map(|(who, (_, ts))| (who, step(who, *ts))).collect();
                                v.sort_by_key(|x| std::cmp::Reverse(x.1));
                                v.into_iter().map(|(who, ts)| serde_json::json!({ "name": store.display_name(&store.canonical(who)).trim_start_matches("~ ").to_string(), "ts": ts })).collect()
                            };
                            // In a group: how many haven't got it, or read it, yet.
                            let others = store.others_in(&chat);
                            let reached = |level: u8| others.iter().filter(|o| m.receipts.iter().any(|(w, (l, _))| *l >= level && store.canonical(w) == **o)).count();
                            let (left_read, left_delivered) = if others.is_empty() { (0, 0) } else { (others.len() - reached(3), others.len() - reached(2)) };
                            // One-to-one: when it was delivered, read and played, like the phone shows it.
                            let mut one = (0i64, 0i64, 0i64);
                            for (who, t) in &m.times {
                                if store.is_me(&store.canonical(who)) { continue }
                                let later = |a: i64, b: i64| a.max(b);
                                one = (later(one.0, t.0), later(one.1, t.1), later(one.2, t.2));
                            }
                            js(&sink, "info", serde_json::json!({ "chat": chat, "id": id, "status": m.status, "played_flag": m.played, "voice": m.kind == "audio",
                                "times": { "delivered": one.0, "read": one.1, "played": one.2 },
                                "played": list(4), "read": list(3), "delivered": list(2), "group": chat.ends_with("@g.us"),
                                "members": others.len(), "left_read": left_read, "left_delivered": left_delivered }));
                        }
                        Cmd::Avatars(jids) => {
                            let now = chrono_now();
                            // Pictures are checked again after a week; "none" after a day (people add one).
                            let stale = |file: &str, t: i64| now - t > if file.is_empty() { 86400 } else { 7 * 86400 };
                            let want: Vec<String> = jids.iter().map(|j| store.canonical(j)).filter(|j| store.avatars.get(j).map(|(f, t)| stale(f, *t)).unwrap_or(true)).take(60).collect();
                            for j in want {
                                // Asked now: don't queue it again while the answer is on its way.
                                let old = store.avatars.get(&j).map(|a| a.0.clone()).unwrap_or_default();
                                store.avatars.insert(j.clone(), (old, now));
                                let _ = avatar_q.send(j);
                            }
                        }
                        Cmd::Stickers => {
                            let mut seen = std::collections::HashSet::new();
                            let mut all: Vec<(&Chat, &Msg)> = store.chats.values().flat_map(|c| c.messages.iter().filter(|m| m.kind == "sticker" && !m.media.is_empty()).map(move |m| (c, m))).collect();
                            all.sort_by_key(|h| std::cmp::Reverse(h.1.ts));
                            let list: Vec<serde_json::Value> = all.iter().filter(|(_, m)| seen.insert(m.media.clone())).take(48).map(|(c, m)| serde_json::json!({ "chat": c.id, "id": m.id })).collect();
                            js(&sink, "stickers", serde_json::json!(list));
                        }
                        Cmd::SendSticker { chat, from, id } => {
                            let chat = store.canonical(&chat);
                            let from = store.canonical(&from);
                            let Some(m) = store.find(&from, &id).cloned() else { continue };
                            let Some(mut message) = forward_message(&m) else { continue };
                            if let Some(st) = message.sticker_message.as_option_mut() {
                                st.context_info = MessageField::none();
                            }
                            let (c, tx) = (client.clone(), side.clone());
                            tokio::spawn(async move {
                                let Ok(jid) = chat.parse::<Jid>() else { return };
                                match c.send_message(jid, message).await {
                                    Ok(sent) => {
                                        let mut copy = m.clone();
                                        copy.id = sent.message_id.to_string();
                                        copy.from_me = true;
                                        copy.sender = String::new();
                                        copy.ts = chrono_now();
                                        copy.status = 1;
                                        copy.quote = None;
                                        copy.reactions.clear();
                                        let _ = tx.send(BotEv::Sent { chat, msg: copy });
                                    }
                                    Err(e) => { let _ = tx.send(BotEv::Toast(format!("Couldn't send the sticker: {e}"))); }
                                }
                            });
                        }
                        Cmd::Pref { key, value } => {
                            if value.is_empty() {
                                store.prefs.remove(&key);
                            } else if key.len() <= 200 && (store.prefs.len() < 500 || store.prefs.contains_key(&key)) {
                                store.prefs.insert(key, value.chars().take(8000).collect());
                            }
                            dirty_since.get_or_insert_with(Instant::now);
                        }
                        Cmd::Seen(chat) => {
                            let chat = store.canonical(&chat);
                            if let Some(n) = unseen.remove(&chat) {
                                send_read(&client, &store, &chat, n);
                            }
                        }
                        Cmd::Media { chat, id } => {
                            let chat = store.canonical(&chat);
                            let Some(m) = store.find(&chat, &id).cloned() else { continue };
                            let (c, sink, dir) = (client.clone(), sink.clone(), dir.clone());
                            tokio::spawn(async move {
                                // The page reads the file through DarkHub's private zdm:// address (see
                                // `serve_media`), so even long videos play and seek inside the chat.
                                match media_file(&c, &dir, &m).await {
                                    Ok(path) => {
                                        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                                        js(&sink, "media", serde_json::json!({ "chat": chat, "id": m.id, "src": format!("zdm://media/{name}") }));
                                    }
                                    Err(e) => js(&sink, "media", serde_json::json!({ "chat": chat, "id": m.id, "error": e })),
                                }
                            });
                        }
                        Cmd::File { chat, id, save } => {
                            let chat = store.canonical(&chat);
                            let Some(m) = store.find(&chat, &id).cloned() else { continue };
                            let (c, sink, dir) = (client.clone(), sink.clone(), dir.clone());
                            tokio::spawn(async move {
                                match media_file(&c, &dir, &m).await {
                                    Ok(path) if save => {
                                        let folder = crate::host::download_folder();
                                        let _ = std::fs::create_dir_all(&folder);
                                        let name = if m.file.is_empty() { format!("WhatsApp {} {}.{}", m.kind, m.ts, ext_for(&m)) } else { m.file.clone() };
                                        let target = unique_path(&folder, &safe_name(&name));
                                        match std::fs::copy(&path, &target) {
                                            Ok(_) => js(&sink, "toast", serde_json::json!(format!("Saved to {}", target.display()))),
                                            Err(e) => js(&sink, "toast", serde_json::json!(format!("Couldn't save it: {e}"))),
                                        }
                                    }
                                    // A file that could run a program never starts from one click on a message.
                                    Ok(path) if runs_code(&path.to_string_lossy()) || runs_code(&m.file) => js(&sink, "toast", serde_json::json!(
                                        "This kind of file can run a program, so DarkHub doesn't open it. If you trust who sent it, choose Save and open it yourself."
                                    )),
                                    Ok(path) => crate::host::open_external(&path.display().to_string()),
                                    Err(e) => js(&sink, "toast", serde_json::json!(e)),
                                }
                            });
                        }
                        Cmd::SendFile { chat, name, mime, data, caption } => {
                            let chat = store.canonical(&chat);
                            let Some(bytes) = unb64(&data) else { continue };
                            js(&sink, "toast", serde_json::json!(format!("Sending {}…", name)));
                            let (c, tx, dir) = (client.clone(), side.clone(), dir.clone());
                            tokio::spawn(async move {
                                match send_file(&c, &dir, &chat, &name, &mime, bytes, &caption).await {
                                    Ok(msg) => { let _ = tx.send(BotEv::Sent { chat, msg }); }
                                    Err(e) => { let _ = tx.send(BotEv::Toast(e)); }
                                }
                            });
                        }
                        Cmd::React { chat, id, emoji } => {
                            let chat = store.canonical(&chat);
                            let Some(m) = store.find(&chat, &id).cloned() else { continue };
                            let Ok(jid) = chat.parse::<Jid>() else { continue };
                            let mine = m.reactions.get("me").cloned().unwrap_or_default();
                            // Choosing your current reaction again takes it back.
                            let emoji = if mine == emoji { String::new() } else { emoji };
                            let mut key = wa::MessageKey::default();
                            key.remote_jid = Some(chat.clone());
                            key.from_me = Some(m.from_me);
                            key.id = Some(m.id.clone());
                            if chat.ends_with("@g.us") && !m.from_me {
                                key.participant = Some(m.sender.clone());
                            }
                            match client.send_reaction_raw(jid, key, &emoji).await {
                                Ok(_) => {
                                    if let Some(t) = store.find_mut(&chat, &id) {
                                        if emoji.is_empty() { t.reactions.remove("me"); } else { t.reactions.insert("me".into(), emoji); }
                                    }
                                    update_msg(&sink, &store, &chat, &id);
                                    dirty_since.get_or_insert_with(Instant::now);
                                }
                                Err(e) => js(&sink, "toast", serde_json::json!(format!("Couldn't react: {e}"))),
                            }
                        }
                        Cmd::Edit { chat, id, text } => {
                            let chat = store.canonical(&chat);
                            let text = text.trim().to_string();
                            let Ok(jid) = chat.parse::<Jid>() else { continue };
                            if text.is_empty() || !store.find(&chat, &id).map(|m| m.from_me && m.kind.is_empty()).unwrap_or(false) { continue; }
                            // WhatsApp takes edits for 15 minutes; a later one would show as edited only here.
                            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
                            if store.find(&chat, &id).is_some_and(|m| now - m.ts > 15 * 60 + 60) {
                                js(&sink, "toast", serde_json::json!("Messages can only be edited for 15 minutes after sending."));
                                continue;
                            }
                            match client.edit_message_raw(jid, id.clone(), wa::Message::text(text.clone()), EditOptions::default()).await {
                                Ok(_) => {
                                    if let Some(t) = store.find_mut(&chat, &id) { t.text = text; t.edited = true; }
                                    update_msg(&sink, &store, &chat, &id);
                                    list_dirty = true;
                                    dirty_since.get_or_insert_with(Instant::now);
                                }
                                Err(e) => js(&sink, "toast", serde_json::json!(format!("Couldn't edit it: {e}"))),
                            }
                        }
                        Cmd::Delete { chat, id } => {
                            let chat = store.canonical(&chat);
                            let Ok(jid) = chat.parse::<Jid>() else { continue };
                            if !store.find(&chat, &id).map(|m| m.from_me).unwrap_or(false) { continue; }
                            match client.revoke_message_raw(jid, id.clone(), RevokeType::Sender).await {
                                Ok(_) => {
                                    mark_deleted(&mut store, &chat, &id);
                                    update_msg(&sink, &store, &chat, &id);
                                    list_dirty = true;
                                    dirty_since.get_or_insert_with(Instant::now);
                                }
                                Err(e) => js(&sink, "toast", serde_json::json!(format!("Couldn't delete it: {e}"))),
                            }
                        }
                        Cmd::Typing { chat, on } => {
                            // "typing…" would show you're there: not sent while you're hidden.
                            if store.hides_online() { continue }
                            let chat = store.canonical(&chat);
                            let Ok(jid) = chat.parse::<Jid>() else { continue };
                            let c = client.clone();
                            tokio::spawn(async move {
                                let _ = if on { c.chatstate().send_composing(&jid).await } else { c.chatstate().send_paused(&jid).await };
                            });
                        }
                        Cmd::Older(chat) => {
                            let chat = store.canonical(&chat);
                            // Older messages already here are shown first; only then is the phone asked.
                            if open.as_deref() == Some(chat.as_str()) && store.has_more(&chat, shown) {
                                shown += PAGE;
                                js(&sink, "messages", serde_json::json!({ "chat": chat, "name": store.display_name(&chat), "messages": store.messages_json(&chat, shown), "more": store.has_more(&chat, shown), "keep": true }));
                                continue;
                            }
                            let Ok(jid) = chat.parse::<Jid>() else { continue };
                            let Some(first) = store.chats.get(&chat).and_then(|c| c.messages.first()).cloned() else {
                                js(&sink, "toast", serde_json::json!("No messages to start from yet."));
                                continue;
                            };
                            let (c, sink) = (client.clone(), sink.clone());
                            tokio::spawn(async move {
                                let asked = c.fetch_message_history(&jid, &first.id, first.from_me, first.ts * 1000, 50).await;
                                let text = match asked {
                                    Ok(_) => "Asked your phone for older messages: they appear in a moment (the phone must be online).".to_string(),
                                    Err(e) => format!("Couldn't ask for older messages: {e}"),
                                };
                                js(&sink, "toast", serde_json::json!(text));
                            });
                        }
                        Cmd::Export(chat) => {
                            let chat = store.canonical(&chat);
                            let text = export_text(&store, &chat);
                            let folder = crate::host::download_folder();
                            let _ = std::fs::create_dir_all(&folder);
                            let target = unique_path(&folder, &safe_name(&format!("WhatsApp chat - {}.txt", store.display_name(&chat))));
                            match write_private(&target, text.as_bytes()) {
                                Ok(()) => js(&sink, "toast", serde_json::json!(format!("Chat saved to {}", target.display()))),
                                Err(e) => js(&sink, "toast", serde_json::json!(format!("Couldn't save the chat: {e}"))),
                            }
                        }
                        Cmd::Send { chat, text, reply, mentions, tmp } => {
                            let chat = store.canonical(&chat);
                            let mut text = text.trim().to_string();
                            if text.is_empty() { continue; }
                            let Ok(jid) = chat.parse::<Jid>() else { continue };
                            // "@Maya" picked from the list becomes "@4915…" on the wire, as WhatsApp sends it.
                            let mut mentioned = Vec::new();
                            for (who, name) in &mentions {
                                let user = who.split('@').next().unwrap_or(who).to_string();
                                if text.contains(&format!("@{name}")) {
                                    text = text.replacen(&format!("@{name}"), &format!("@{user}"), 1);
                                    mentioned.push(who.clone());
                                }
                            }
                            let quoted = reply.and_then(|r| store.find(&chat, &r).cloned());
                            let mut message = match &quoted {
                                Some(q) => {
                                    let who = if q.from_me { store.me.first().cloned().unwrap_or_default() } else if chat.ends_with("@g.us") { bare(&q.sender) } else { chat.clone() };
                                    reply_message(&text, q, who)
                                }
                                None if !mentioned.is_empty() => reply_message_plain(&text),
                                None => wa::Message::text(text.clone()),
                            };
                            if !mentioned.is_empty()
                                && let Some(et) = message.extended_text_message.as_option_mut() {
                                    let mut ci = et.context_info.as_option().cloned().unwrap_or_default();
                                    ci.mentioned_jid = mentioned.clone();
                                    et.context_info = MessageField::some(ci);
                                }
                            let timer = store.chats.get(&chat).map(|c| c.ephemeral).unwrap_or(0);
                            let quote = quoted.map(|q| Quote { id: q.id.clone(), sender: if q.from_me { String::new() } else { q.sender.clone() }, text: label(&q) });
                            let msg = Msg { from_me: true, text, status: 1, quote, mentions: mentioned, expires: timer, ..Default::default() };
                            let _ = send_q.send((chat, jid, message, timer, msg, tmp));
                        }
                        Cmd::PairPhone(p) => {
                            let digits: String = p.chars().filter(|c| c.is_ascii_digit()).collect();
                            if digits.len() >= 7 {
                                phone = Some(digits);
                                restart = true;
                                break;
                            }
                        }
                        // Already connected here.
                        Cmd::UseHere => {}
                        Cmd::UseQr => {
                            phone = None;
                            restart = true;
                            break;
                        }
                        Cmd::Forget => {
                            let _ = tokio::time::timeout(Duration::from_secs(8), client.logout()).await;
                            if let Some(h) = handle.take() {
                                let _ = tokio::time::timeout(Duration::from_secs(3), h.shutdown()).await;
                            }
                            return;
                        }
                        Cmd::Logout => {
                            let _ = tokio::time::timeout(Duration::from_secs(10), client.logout()).await;
                            wipe = true;
                            sink(Update::NeedsLogin(true));
                            sink(Update::Unread(0));
                            js(&sink, "chats", serde_json::json!([]));
                            store = Store::default();
                            store.save(&store_path);
                            open = None;
                            restart = true;
                            break;
                        }
                    }
                }
                ev = erx.recv() => {
                    let Some(ev) = ev else { restart = true; break };
                    match ev {
                        BotEv::Qr(code) => {
                            status = serde_json::json!({ "state": "qr", "svg": qr_svg(&code) });
                            js(&sink, "status", status.clone());
                            sink(Update::NeedsLogin(true));
                        }
                        BotEv::PairCode(code) => {
                            status = serde_json::json!({ "state": "code", "code": code });
                            js(&sink, "status", status.clone());
                            sink(Update::NeedsLogin(true));
                        }
                        BotEv::PairError(text) => {
                            js(&sink, "toast", serde_json::json!(format!("Linking failed: {text}")));
                        }
                        BotEv::Blocked(list) => {
                            if list != store.blocked {
                                store.blocked = list;
                                list_dirty = true;
                                send_unread(&sink, &store);
                                dirty_since.get_or_insert_with(Instant::now);
                            }
                        }
                        BotEv::Connected => {
                            blocklist_at = None;
                            // Hidden: say "not here" once, so an earlier "online" doesn't linger.
                            if store.hides_online() {
                                let c = client.clone();
                                tokio::spawn(async move { let _ = c.presence().set_unavailable().await; });
                            }
                            // Their online status for the chat that's open, watched again on the new connection.
                            watched.clear();
                            if let Some(o) = &open { watch_presence(&client, &mut watched, o); }
                            let mine: Vec<String> = [client.pn(), client.lid()].into_iter().flatten().map(|j| bare(&j.to_string())).collect();
                            if !mine.is_empty() && mine != store.me {
                                store.me = mine;
                                dirty_since.get_or_insert_with(Instant::now);
                            }
                            status = serde_json::json!({ "state": "ready" });
                            phone = None;
                            js(&sink, "status", status.clone());
                            list_dirty = true;
                            sink(Update::NeedsLogin(false));
                            send_unread(&sink, &store);
                            let (c, tx) = (client.clone(), side.clone());
                            let lids = store.unlinked_lids();
                            tokio::spawn(async move {
                                if let Ok(Ok(groups)) = tokio::time::timeout(Duration::from_secs(30), c.groups().list_participating()).await {
                                    let named = groups.into_iter().filter_map(|g| Some((g.id.to_string(), g.subject?))).collect();
                                    let _ = tx.send(BotEv::Groups(named));
                                }
                                let _ = tx.send(BotEv::Links(lookup_links(&c, lids).await));
                                // A new link receives the address book by itself; give it a moment.
                                tokio::time::sleep(Duration::from_secs(20)).await;
                                let _ = tx.send(BotEv::CheckContacts);
                            });
                        }
                        BotEv::Elsewhere => {
                            store.elsewhere = true;
                            restart = true;
                            break;
                        }
                        BotEv::Disconnected => {
                            if status["state"] == "ready" {
                                js(&sink, "offline", serde_json::json!(true));
                            }
                        }
                        BotEv::LoggedOut => {
                            store = Store::default();
                            store.save(&store_path);
                            wipe = true;
                            status = serde_json::json!({ "state": "connecting" });
                            js(&sink, "status", status.clone());
                            js(&sink, "chats", serde_json::json!([]));
                            sink(Update::NeedsLogin(true));
                            sink(Update::Unread(0));
                            restart = true;
                            break;
                        }
                        BotEv::History { chats, names, links, counts } => {
                            // Where the chat being filled in stands before these messages are added.
                            let before = backfill.as_ref().and_then(|b| b.current.as_ref()).map(|(c, oldest, _)| (c.clone(), *oldest));
                            for (id, n) in names {
                                store.names.insert(bare(&id), n);
                            }
                            for (a, b) in links {
                                store.link(&a, &b);
                            }
                            for c in chats {
                                let id = store.canonical(&c.id);
                                let entry = store.chats.entry(id.clone()).or_insert_with(|| Chat { id: id.clone(), group: c.group, ..Default::default() });
                                if !c.name.is_empty() { entry.name = c.name.clone(); }
                                entry.unread = entry.unread.max(c.unread);
                                entry.archived |= c.archived;
                                entry.marked_unread |= c.marked_unread;
                                if c.pinned != 0 { entry.pinned = c.pinned; }
                                if c.mute_until != 0 { entry.mute_until = c.mute_until; }
                                for m in c.messages {
                                    let known = m.from_me.then(|| (m.id.clone(), m.wa_status, m.receipts.clone(), m.times.clone()));
                                    if store.add(&id, c.group, m, false) { continue }
                                    // Already here: what the history knows about its ticks still counts.
                                    let Some((mid, wa_st, receipts, times)) = known else { continue };
                                    if let Some(t) = store.find_mut(&id, &mid) {
                                        t.wa_status = t.wa_status.max(wa_st);
                                        for (who, r) in receipts {
                                            if t.receipts.get(&who).map(|o| o.0 < r.0).unwrap_or(true) { t.receipts.insert(who, r); }
                                        }
                                        // The earliest known time of each step.
                                        let first = |a: i64, b: i64| if a == 0 { b } else if b == 0 { a } else { a.min(b) };
                                        for (who, (d, r, p)) in times {
                                            let e = t.times.entry(who).or_insert((0, 0, 0));
                                            *e = (first(e.0, d), first(e.1, r), first(e.2, p));
                                        }
                                    }
                                    store.retick(&id, &mid);
                                }
                                if let Some(e) = store.chats.get_mut(&id) { e.ts = e.ts.max(c.ts); }
                            }
                            store.merge_links();
                            if let (Some((chat, oldest)), Some(b)) = (before, backfill.as_mut()) {
                                let part = counts.iter().filter(|(id, _)| store.canonical(id) == chat).map(|(_, n)| *n).max();
                                if let Some(n) = part {
                                    let older = store.chats.get(&chat).map(|c| c.messages.partition_point(|m| m.ts < oldest)).unwrap_or(0);
                                    b.got += older;
                                    if older > 0 && n >= HISTORY_STEP as usize {
                                        // More may be there: ask again from the new oldest message.
                                        ask_older(&client, &store, &chat);
                                        let first = store.chats.get(&chat).and_then(|c| c.messages.first()).map(|m| m.ts).unwrap_or(oldest);
                                        b.current = Some((chat, first, Instant::now()));
                                    } else {
                                        // The phone has nothing older for this chat.
                                        b.current = None;
                                    }
                                    if b.current.is_none() {
                                        next_backfill(&mut backfill, &store, &client, &sink);
                                    } else {
                                        backfill_progress(&sink, &store, backfill.as_ref());
                                    }
                                }
                            }
                            if let Some(o) = &open {
                                js(&sink, "messages", serde_json::json!({ "chat": o, "name": store.display_name(o), "messages": store.messages_json(o, shown), "more": store.has_more(o, shown), "keep": true }));
                            }
                            let (c, tx, lids) = (client.clone(), side.clone(), store.unlinked_lids());
                            if !lids.is_empty() {
                                tokio::spawn(async move {
                                    let _ = tx.send(BotEv::Links(lookup_links(&c, lids).await));
                                });
                            }
                            list_dirty = true;
                            send_unread(&sink, &store);
                            dirty_since.get_or_insert_with(Instant::now);
                        }
                        BotEv::Contact { jid, name, lid, pn } => {
                            if let (Some(l), Some(p)) = (&lid, &pn) {
                                store.link(l, p);
                            } else if let Some(other) = lid.as_ref().or(pn.as_ref()) {
                                store.link(&jid, other);
                            }
                            if !name.trim().is_empty() {
                                store.contacts.insert(bare(&jid), name);
                            }
                            dirty_since.get_or_insert_with(Instant::now);
                            refresh_names = true;
                        }
                        BotEv::Groups(groups) => {
                            for (id, subject) in groups {
                                let id = bare(&id);
                                let c = store.chats.entry(id.clone()).or_insert_with(|| Chat { id: id.clone(), group: true, ..Default::default() });
                                c.name = subject;
                            }
                            for (chat, nid, body, _) in waiting_notes.extract_if(.., |w| store.group_named(&w.0)) {
                                sink(Update::Notify { nid, chat: chat.clone(), title: store.display_name(&chat), body, sound: store.chat_sound(&chat) });
                            }
                            dirty_since.get_or_insert_with(Instant::now);
                            refresh_names = true;
                        }
                        BotEv::Links(links) => {
                            let mut changed = false;
                            for (a, b) in links {
                                changed |= store.link(&a, &b);
                            }
                            if changed {
                                store.merge_links();
                                dirty_since.get_or_insert_with(Instant::now);
                                refresh_names = true;
                            }
                        }
                        BotEv::SeenAs(a, b) => {
                            if store.link(&a, &b) {
                                store.merge_links();
                                dirty_since.get_or_insert_with(Instant::now);
                                refresh_names = true;
                            }
                        }
                        BotEv::CheckContacts => {
                            // The whole address book, fetched once per link (the names that come by
                            // themselves after linking can leave people out).
                            if !store.contacts_full && !contacts_syncing {
                                contacts_syncing = true;
                                sync_contacts(&client, &side);
                            }
                        }
                        BotEv::ContactsSynced(done) => {
                            contacts_syncing = false;
                            if done {
                                store.contacts_synced = true;
                                store.contacts_full = true;
                                dirty_since.get_or_insert_with(Instant::now);
                            }
                            refresh_names = true;
                            js(&sink, "contacts", serde_json::json!({ "list": store.contacts_json(), "syncing": false, "done": done }));
                        }
                        BotEv::Reaction { chat, target, sender, emoji } => {
                            let chat = store.canonical(&chat);
                            let who = if sender == "me" || store.is_me(&sender) { "me".to_string() } else { store.canonical(&sender) };
                            let mut mine_reacted_to = None;
                            if let Some(t) = store.find_mut(&chat, &target) {
                                let fresh = t.reactions.get(&who) != Some(&emoji);
                                if emoji.is_empty() { t.reactions.remove(&who); } else { t.reactions.insert(who.clone(), emoji.clone()); }
                                if fresh && t.from_me && who != "me" && !emoji.is_empty() {
                                    mine_reacted_to = Some(label(t));
                                }
                                update_msg(&sink, &store, &chat, &target);
                                dirty_since.get_or_insert_with(Instant::now);
                            }
                            // Someone reacted to your message: tell the person, like WhatsApp does.
                            if let Some(what) = mine_reacted_to {
                                let name = store.display_name(&who).trim_start_matches("~ ").to_string();
                                let title = store.display_name(&chat);
                                let short: String = what.chars().take(80).collect();
                                let nid = next_note;
                                next_note += 1;
                                js(&sink, "note", serde_json::json!([nid, chat]));
                                sink(Update::Notify { nid, chat: chat.clone(), title, body: format!("{name} reacted {emoji} to: {short}"), sound: store.chat_sound(&chat) });
                            }
                        }
                        BotEv::Edited { chat, target, text } => {
                            let chat = store.canonical(&chat);
                            if let Some(t) = store.find_mut(&chat, &target) {
                                t.text = text;
                                t.edited = true;
                                update_msg(&sink, &store, &chat, &target);
                                list_dirty = true;
                                dirty_since.get_or_insert_with(Instant::now);
                            }
                        }
                        BotEv::Deleted { chat, target } => {
                            let chat = store.canonical(&chat);
                            if mark_deleted(&mut store, &chat, &target) {
                                update_msg(&sink, &store, &chat, &target);
                                list_dirty = true;
                                dirty_since.get_or_insert_with(Instant::now);
                            }
                        }
                        BotEv::Receipt { chat, ids, level, reader, at } => {
                            let chat = store.canonical(&chat);
                            let reader = store.canonical(&reader);
                            let now = chrono_now();
                            let at = if at > 0 && at <= now + 300 { at } else { now };
                            let (mut mine, mut changed) = (false, Vec::new());
                            for id in ids {
                                match store.apply_receipt(&chat, &id, level, &reader, at) {
                                    Some(c) => {
                                        mine = true;
                                        if c { changed.push(id); }
                                    }
                                    // Not here yet: a receipt can overtake the message you just sent on its
                                    // way in. Kept for two minutes and used when the message arrives.
                                    // (A message that is here but not yours never gets ticks.)
                                    None if store.find(&chat, &id).is_some() => {}
                                    None => {
                                        if early_receipts.len() >= 500 { early_receipts.remove(0); }
                                        early_receipts.push((chat.clone(), id, level, reader.clone(), at, Instant::now()));
                                    }
                                }
                            }
                            if mine {
                                dirty_since.get_or_insert_with(Instant::now);
                                send_ticks(&sink, &store, &chat, &changed);
                                // A group's ticks count its members: fetched once if they aren't known yet.
                                if chat.ends_with("@g.us") && !store.members.contains_key(&chat) && members_asked.insert(chat.clone()) {
                                    fetch_group(&client, &side, chat.clone());
                                }
                            }
                        }
                        BotEv::ReadElsewhere(chat) => {
                            let chat = store.canonical(&chat);
                            unseen.remove(&chat);
                            if let Some(c) = store.chats.get_mut(&chat).filter(|c| c.unread > 0) {
                                c.unread = 0;
                                list_dirty = true;
                                send_unread(&sink, &store);
                                dirty_since.get_or_insert_with(Instant::now);
                            }
                        }
                        BotEv::Presence { from, online, last } => {
                            let who = store.canonical(&from);
                            let prev = seen.get(&who).map(|p| p.1).unwrap_or(0);
                            seen.insert(who.clone(), (online, if last > 0 { last } else { prev }));
                            if open.as_deref() == Some(who.as_str()) {
                                js(&sink, "presence", presence_json(&who, seen.get(&who)));
                            }
                        }
                        BotEv::Typing { chat, sender, on } => {
                            if !store.is_me(&sender) {
                                let chat = store.canonical(&chat);
                                let name = if chat.ends_with("@g.us") { store.display_name(&sender).trim_start_matches("~ ").to_string() } else { String::new() };
                                js(&sink, "typing", serde_json::json!({ "chat": chat, "name": name, "on": on }));
                            }
                        }
                        BotEv::Sent { chat, msg } => {
                            let group = chat.ends_with("@g.us");
                            if store.add(&chat, group, msg.clone(), false) {
                                let chat = store.canonical(&chat);
                                let msg = take_early(&mut early_receipts, &mut store, &chat, msg);
                                js(&sink, "append", serde_json::json!({ "chat": chat, "message": store.msg_json(group, &msg) }));
                                list_dirty = true;
                                dirty_since.get_or_insert_with(Instant::now);
                            }
                        }
                        BotEv::SentText { chat, msg, tmp } => {
                            let group = chat.ends_with("@g.us");
                            store.add(&chat, group, msg.clone(), false);
                            let chat = store.canonical(&chat);
                            let msg = take_early(&mut early_receipts, &mut store, &chat, msg);
                            js(&sink, "append", serde_json::json!({ "chat": chat, "message": store.msg_json(group, &msg), "tmp": tmp }));
                            list_dirty = true;
                            dirty_since.get_or_insert_with(Instant::now);
                        }
                        BotEv::SendFailed { chat, tmp, text } => js(&sink, "sendFailed", serde_json::json!({ "chat": chat, "tmp": tmp, "text": text })),
                        BotEv::Toast(t) => js(&sink, "toast", serde_json::json!(t)),
                        BotEv::PollVote { chat, poll, voter, voter_jid, payload, iv } => {
                            let chat = store.canonical(&chat);
                            let Some(m) = store.find(&chat, &poll).cloned() else { continue };
                            let (Some(secret), Some(creator)) = (m.extra["secret"].as_str().and_then(unb64), m.extra["creator"].as_str().map(String::from)) else { continue };
                            let options: Vec<String> = m.extra["options"].as_array().map(|a| a.iter().filter_map(|o| o.as_str().map(String::from)).collect()).unwrap_or_default();
                            let creator = if creator.is_empty() || m.from_me { store.me.first().cloned().unwrap_or_default() } else { creator };
                            let voter = if voter == "me" || store.is_me(&voter) { "me".to_string() } else { store.canonical(&voter) };
                            let (c, tx) = (client.clone(), side.clone());
                            tokio::spawn(async move {
                                let (Ok(creator_jid), Ok(voter_jid)) = (creator.parse::<Jid>(), voter_jid.parse::<Jid>()) else { return };
                                let ct = whatsapp_rust::wacore::poll::PollVoteCiphertext { enc_payload: &payload, enc_iv: &iv };
                                if let Ok(hashes) = c.polls().decrypt_vote_raw(ct, &secret, &poll, &creator_jid, &voter_jid).await {
                                    use sha2::Digest;
                                    let names = options.iter().filter(|o| hashes.iter().any(|h| h.as_slice() == sha2::Sha256::digest(o.as_bytes()).as_slice())).cloned().collect();
                                    let _ = tx.send(BotEv::PollResult { chat, poll, voter, names });
                                }
                            });
                        }
                        BotEv::PollResult { chat, poll, voter, names } => {
                            if let Some(t) = store.find_mut(&chat, &poll) {
                                if names.is_empty() {
                                    if let Some(v) = t.extra["votes"].as_object_mut() { v.remove(&voter); }
                                } else {
                                    t.extra["votes"][voter.as_str()] = serde_json::json!(names);
                                }
                                update_msg(&sink, &store, &chat, &poll);
                                dirty_since.get_or_insert_with(Instant::now);
                            }
                        }
                        BotEv::Starred { chat, id, on } => {
                            let chat = store.canonical(&chat);
                            if let Some(t) = store.find_mut(&chat, &id) {
                                t.starred = on;
                                update_msg(&sink, &store, &chat, &id);
                                dirty_since.get_or_insert_with(Instant::now);
                            }
                        }
                        BotEv::Group { chat, subject, desc, members, ephemeral } => {
                            let chat = store.canonical(&chat);
                            let members: Vec<(String, bool)> = members.into_iter().map(|(m, a)| (store.canonical(&m), a)).collect();
                            store.members.insert(chat.clone(), members);
                            // Members known (or changed): the group's ticks are counted again.
                            let ids: Vec<String> = store.chats.get(&chat).map(|c| c.messages.iter().rev().take(400).filter(|m| m.from_me && !m.receipts.is_empty()).map(|m| m.id.clone()).collect()).unwrap_or_default();
                            let changed: Vec<String> = ids.into_iter().filter(|id| store.retick(&chat, id)).collect();
                            send_ticks(&sink, &store, &chat, &changed);
                            if let Some(c) = store.chats.get_mut(&chat) {
                                if let Some(sub) = subject.filter(|s| !s.is_empty()) { c.name = sub; }
                                c.ephemeral = ephemeral;
                            }
                            if let Some(d) = desc { store.prefs.insert(format!("desc:{chat}"), d); }
                            for (_, nid, body, _) in waiting_notes.extract_if(.., |w| w.0 == chat) {
                                sink(Update::Notify { nid, chat: chat.clone(), title: store.display_name(&chat), body, sound: store.chat_sound(&chat) });
                            }
                            send_group_info(&sink, &store, &chat);
                            dirty_since.get_or_insert_with(Instant::now);
                        }
                        BotEv::Avatar { jid, file } => {
                            match file {
                                Some(f) => { store.avatars.insert(jid, (f, chrono_now())); }
                                // Didn't work this time (busy, offline): ask again in about 30 minutes.
                                None => {
                                    let old = store.avatars.get(&jid).map(|a| a.0.clone()).unwrap_or_default();
                                    store.avatars.insert(jid, (old, chrono_now() - 86400 + 1800));
                                }
                            }
                            refresh_names = true;
                            dirty_since.get_or_insert_with(Instant::now);
                        }
                        BotEv::ChatState { chat, pinned, mute_until, archived, read } => {
                            let chat = store.canonical(&chat);
                            let c = store.chats.entry(chat.clone()).or_insert_with(|| Chat { id: chat.clone(), group: chat.ends_with("@g.us"), ..Default::default() });
                            if let Some(p) = pinned { c.pinned = p; }
                            if let Some(m) = mute_until { c.mute_until = m; }
                            if let Some(a) = archived { c.archived = a; }
                            if let Some(r) = read {
                                c.marked_unread = !r;
                                if r { c.unread = 0; }
                            }
                            refresh_names = true;
                            send_unread(&sink, &store);
                            dirty_since.get_or_insert_with(Instant::now);
                        }
                        BotEv::Message { chat, group, push, msg } => {
                            // Channels aren't chats in WhatsApp (they're in its Updates tab).
                            if chat.ends_with("@newsletter") {
                                continue;
                            }
                            // A message someone sent to a broadcast list shows in your chat with them.
                            let (chat, group) = if chat.ends_with("@broadcast") && chat != STATUS && !msg.from_me {
                                (bare(&msg.sender), false)
                            } else {
                                (chat, group)
                            };
                            let chat = store.canonical(&chat);
                            // Nothing from people you've blocked, as on the phone.
                            if !msg.from_me && !group && (store.is_blocked(&chat) || store.is_blocked(&msg.sender)) {
                                continue;
                            }
                            if !msg.from_me && !push.is_empty() {
                                store.names.insert(bare(&msg.sender), push.clone());
                            }
                            let viewing = open.as_deref() == Some(chat.as_str());
                            if viewing && !msg.from_me {
                                *unseen.entry(chat.clone()).or_default() += 1;
                            }
                            if store.add(&chat, group, msg.clone(), !viewing) {
                                let msg = if msg.from_me { take_early(&mut early_receipts, &mut store, &chat, msg) } else { msg };
                                js(&sink, "append", serde_json::json!({ "chat": chat, "message": store.msg_json(group, &msg) }));
                                list_dirty = true;
                                send_unread(&sink, &store);
                                if msg.expires > 0
                                    && let Some(c) = store.chats.get_mut(&chat) { c.ephemeral = msg.expires; }
                                let muted = chat == STATUS || store.chats.get(&chat).map(|c| c.muted()).unwrap_or(false);
                                if !msg.from_me && !muted {
                                    let mut shown = msg.clone();
                                    shown.text = store.render_text(&msg);
                                    let body = if group { format!("{}: {}", store.sender_name(&msg.sender, &push), label(&shown)) } else { label(&shown) };
                                    let nid = next_note;
                                    next_note += 1;
                                    js(&sink, "note", serde_json::json!([nid, chat]));
                                    // A group whose name isn't known yet (a message right after connecting, a
                                    // new group): asked for, and the notification waits a moment for it.
                                    if group && !store.group_named(&chat) && members_asked.insert(chat.clone()) {
                                        fetch_group(&client, &side, chat.clone());
                                        waiting_notes.push((chat.clone(), nid, body, Instant::now()));
                                    } else {
                                        sink(Update::Notify { nid, chat: chat.clone(), title: store.display_name(&chat), body, sound: store.chat_sound(&chat) });
                                    }
                                }
                                dirty_since.get_or_insert_with(Instant::now);
                            }
                        }
                    }
                }
                _ = fast.tick(), if list_dirty => {
                    list_dirty = false;
                    js(&sink, "chats", store.list_json());
                }
                _ = tick.tick() => {
                    let now = chrono_now();
                    early_receipts.retain(|e| e.5.elapsed() < Duration::from_secs(120));
                    // Group names that didn't come in time: the notification goes with what's known.
                    for (chat, nid, body, _) in waiting_notes.extract_if(.., |w| w.3.elapsed() > Duration::from_secs(5)) {
                        sink(Update::Notify { nid, chat: chat.clone(), title: store.display_name(&chat), body, sound: store.chat_sound(&chat) });
                    }
                    // The block list: right after connecting, then every 30 minutes.
                    if status["state"] == "ready" && blocklist_at.map(|t| t.elapsed() > Duration::from_secs(1800)).unwrap_or(true) {
                        blocklist_at = Some(Instant::now());
                        let (c, tx) = (client.clone(), side.clone());
                        tokio::spawn(async move {
                            if let Ok(list) = c.blocking().get_blocklist().await {
                                let _ = tx.send(BotEv::Blocked(list.iter().map(|e| bare(&e.jid.to_string())).collect()));
                            }
                        });
                    }
                    // Chat reminders ("Remind me about this chat"): a notification when due, then gone.
                    if let Some(raw) = store.prefs.get("reminders").cloned()
                        && let Ok(list) = serde_json::from_str::<Vec<serde_json::Value>>(&raw)
                        && list.iter().any(|r| r["at"].as_i64().unwrap_or(0) <= now)
                    {
                        let (due, keep): (Vec<_>, Vec<_>) = list.into_iter().partition(|r| r["at"].as_i64().unwrap_or(0) <= now);
                        for r in due {
                            let Some(chat) = r["chat"].as_str().filter(|c| !c.is_empty()) else { continue };
                            let nid = next_note;
                            next_note += 1;
                            js(&sink, "note", serde_json::json!([nid, chat]));
                            let body = r["note"].as_str().filter(|n| !n.trim().is_empty()).unwrap_or("You asked to be reminded about this chat.").to_string();
                            sink(Update::Notify { nid, chat: format!("⏰{chat}"), title: format!("⏰ {}", store.display_name(chat)), body, sound: store.chat_sound(chat) });
                        }
                        if keep.is_empty() {
                            store.prefs.remove("reminders");
                        } else {
                            store.prefs.insert("reminders".into(), serde_json::Value::Array(keep).to_string());
                        }
                        js(&sink, "prefs", serde_json::json!(store.prefs));
                        dirty_since.get_or_insert_with(Instant::now);
                    }
                    if store.scheduled.iter().any(|s| s.at <= now) && status["state"] == "ready" {
                        let due: Vec<Scheduled> = store.scheduled.iter().filter(|s| s.at <= now).cloned().collect();
                        store.scheduled.retain(|s| s.at > now);
                        js(&sink, "scheduled", scheduled_json(&store));
                        dirty_since.get_or_insert_with(Instant::now);
                        for s in due {
                            let timer = store.chats.get(&s.chat).map(|c| c.ephemeral).unwrap_or(0);
                            let (c, tx) = (client.clone(), side.clone());
                            tokio::spawn(async move {
                                let Ok(jid) = s.chat.parse::<Jid>() else { return };
                                match send_with_timer(&c, &jid, wa::Message::text(s.text.clone()), timer).await {
                                    Ok(sent) => {
                                        let msg = Msg { id: sent.message_id.to_string(), from_me: true, text: s.text, ts: chrono_now(), status: 1, expires: timer, ..Default::default() };
                                        let _ = tx.send(BotEv::Sent { chat: s.chat, msg });
                                    }
                                    Err(e) => { let _ = tx.send(BotEv::Toast(format!("A scheduled message wasn't sent: {e}"))); }
                                }
                            });
                        }
                    }
                    // Disconnected: the request in flight is lost; that chat is asked again once connected.
                    if status["state"] != "ready"
                        && let Some(b) = backfill.as_mut()
                        && let Some((chat, _, _)) = b.current.take()
                    {
                        b.queue.push_front(chat);
                    }
                    if status["state"] == "ready" && let Some(b) = backfill.as_mut() {
                        match &b.current {
                            // Not asked yet (it was waiting for the connection).
                            None => next_backfill(&mut backfill, &store, &client, &sink),
                            // No answer: the phone has nothing for it (or is offline); on to the next.
                            Some((_, _, at)) if at.elapsed() > Duration::from_secs(25) => {
                                b.current = None;
                                b.silent += 1;
                                next_backfill(&mut backfill, &store, &client, &sink);
                            }
                            _ => {}
                        }
                    }
                    if refresh_names {
                        refresh_names = false;
                        list_dirty = true;
                        if let Some(o) = &open {
                            let o = store.canonical(o);
                            js(&sink, "messages", serde_json::json!({ "chat": o, "name": store.display_name(&o), "messages": store.messages_json(&o, shown), "more": store.has_more(&o, shown), "keep": true }));
                            open = Some(o);
                        }
                    }
                    if dirty_since.map(|t| t.elapsed() > Duration::from_secs(2)).unwrap_or(false) && last_save.elapsed() > Duration::from_secs(20) {
                        store.save(&store_path);
                        dirty_since = None;
                        last_save = Instant::now();
                    }
                }
            }
        }
        store.save(&store_path);
        if let Some(h) = handle.take() {
            let _ = tokio::time::timeout(Duration::from_secs(5), h.shutdown()).await;
        }
        drop(client);
        if wipe {
            // A new link starts from a new device identity.
            for ext in ["", "-wal", "-shm", "-journal"] {
                let _ = std::fs::remove_file(format!("{}{ext}", db_path.display()));
            }
        }
        if !restart {
            return;
        }
        status = serde_json::json!({ "state": "connecting" });
        js(&sink, "status", status.clone());
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// The badge count and the list of unread chats (for "All unread").
fn send_unread(sink: &Sink, store: &Store) {
    sink(Update::Unread(store.unread_total()));
    let mut list: Vec<&Chat> = store.chats.values().filter(|c| c.id != STATUS && !store.hidden(&c.id) && (c.unread > 0 || c.marked_unread) && !c.archived).collect();
    list.sort_by_key(|m| std::cmp::Reverse(m.ts));
    sink(Update::UnreadChats(serde_json::Value::Array(
        list.iter().take(50).map(|c| {
            let last = c.messages.last().map(|m| { let mut l = m.clone(); l.text = store.render_text(m); label(&l) }).unwrap_or_default();
            serde_json::json!({ "chat": c.id, "name": store.display_name(&c.id), "unread": c.unread, "last": last, "ts": c.ts, "muted": c.muted() })
        }).collect(),
    )));
}

/// Status posts arrive as messages to this address.
const STATUS: &str = "status@broadcast";

/// Sends with the chat's disappearing-messages timer, so the message disappears like the others.
async fn send_with_timer(client: &Client, jid: &Jid, message: wa::Message, timer: u32) -> Result<whatsapp_rust::SendResult, whatsapp_rust::SendError> {
    if timer == 0 {
        return client.send_message(jid.clone(), message).await;
    }
    let mut options = whatsapp_rust::SendOptions::default();
    options.ephemeral_expiration = Some(timer);
    client.send(whatsapp_rust::SendRequest::new(jid, message).with_options(options)).await
}

/// A text message that can carry @mentions.
fn reply_message_plain(text: &str) -> wa::Message {
    let mut et = wa::message::ExtendedTextMessage::default();
    et.text = Some(text.to_string());
    let mut m = wa::Message::default();
    m.extended_text_message = MessageField::some(et);
    m
}

fn timer_label(secs: u32) -> String {
    match secs {
        86400 => "24 hours".into(),
        604800 => "7 days".into(),
        7776000 => "90 days".into(),
        s if s % 86400 == 0 => format!("{} days", s / 86400),
        s => format!("{} hours", s / 3600),
    }
}

fn scheduled_json(store: &Store) -> serde_json::Value {
    let mut list = store.scheduled.clone();
    list.sort_by_key(|s| s.at);
    serde_json::Value::Array(list.iter().map(|s| serde_json::json!({ "id": s.id, "chat": s.chat, "name": store.display_name(&s.chat), "text": s.text, "at": s.at })).collect())
}

/// A group's details for the page: name, description, members (admins first) and timer.
/// Asks WhatsApp for a group's name, description and members; the answer comes back as `BotEv::Group`.
fn fetch_group(client: &Arc<Client>, tx: &UnboundedSender<BotEv>, chat: String) {
    let (c, tx) = (client.clone(), tx.clone());
    tokio::spawn(async move {
        let Ok(jid) = chat.parse::<Jid>() else { return };
        if let Ok(Ok(meta)) = tokio::time::timeout(Duration::from_secs(20), c.groups().fetch_metadata(&jid)).await {
            // A member's hidden id and phone number are the same person (receipts may name either).
            let links: Vec<(String, String)> = meta.participants.iter().filter_map(|p| {
                let pn = p.phone_number.as_ref()?.to_string();
                let lid = p.lid.as_ref().or(Some(&p.jid)).filter(|j| j.to_string().ends_with("@lid"))?.to_string();
                Some((lid, pn))
            }).collect();
            if !links.is_empty() { let _ = tx.send(BotEv::Links(links)); }
            let members = meta.participants.iter().map(|p| {
                let id = p.phone_number.as_ref().unwrap_or(&p.jid).to_string();
                (id, p.participant_type.is_admin())
            }).collect();
            let ephemeral = meta.ephemeral.as_ref().and_then(|e| e.expiration).unwrap_or(0);
            let _ = tx.send(BotEv::Group { chat, subject: meta.subject.clone(), desc: meta.description.clone(), members, ephemeral });
        }
    });
}

/// Asks WhatsApp for someone's online status (once per connection). Only people, not groups.
/// "Get all history from the phone": chats asked one at a time, [`HISTORY_STEP`] older messages a
/// request, until the phone has nothing older for each.
#[derive(Default)]
struct Backfill {
    /// Chats still to do, newest first.
    queue: std::collections::VecDeque<String>,
    total: usize,
    /// The chat being asked for, its oldest message's time when asked, and when it was asked.
    current: Option<(String, i64, Instant)>,
    /// Older messages that came in.
    got: usize,
    /// Requests the phone didn't answer.
    silent: usize,
}

/// Device props for a new link: it asks the phone for its whole history (a year of
/// every chat, like WhatsApp's own computer app; older still comes on request), not just the
/// recent messages a browser gets.
fn full_history_props(os: &str) -> whatsapp_rust::wacore::store::DevicePropsOverride {
    let mut history = whatsapp_rust::wacore::store::device::default_history_sync_config();
    history.full_sync_days_limit = Some(365);
    history.on_demand_ready = Some(true);
    history.complete_on_demand_ready = Some(true);
    whatsapp_rust::wacore::store::DevicePropsOverride::new()
        .with_os(os.to_string())
        .with_platform_type(wa::device_props::PlatformType::UWP)
        .with_require_full_sync(true)
        .with_history_sync_config(history)
}

/// Fetch the whole address book from the phone again; [`BotEv::ContactsSynced`] says how it went.
fn sync_contacts(client: &Arc<Client>, side: &UnboundedSender<BotEv>) {
    let (c, tx) = (client.clone(), side.clone());
    tokio::spawn(async move {
        let asked = c.resync_app_state([WAPatchName::CriticalUnblockLow], AppStateResyncMode::Snapshot);
        let done = matches!(tokio::time::timeout(Duration::from_secs(120), asked).await, Ok(Ok(r)) if r.all_synced());
        let _ = tx.send(BotEv::ContactsSynced(done));
    });
}

/// Ask the phone for the messages before a chat's oldest one here.
fn ask_older(client: &Arc<Client>, store: &Store, chat: &str) {
    let Ok(jid) = chat.parse::<Jid>() else { return };
    let Some(first) = store.chats.get(chat).and_then(|c| c.messages.first()).cloned() else { return };
    let c = client.clone();
    tokio::spawn(async move {
        let _ = c.fetch_message_history(&jid, &first.id, first.from_me, first.ts * 1000, HISTORY_STEP).await;
    });
}

/// Start on the next chat of "Get all history", or finish.
fn next_backfill(backfill: &mut Option<Backfill>, store: &Store, client: &Arc<Client>, sink: &Sink) {
    let Some(b) = backfill.as_mut() else { return };
    if b.current.is_some() {
        return;
    }
    while let Some(chat) = b.queue.pop_front() {
        let Some(first) = store.chats.get(&chat).and_then(|c| c.messages.first()).map(|m| m.ts) else { continue };
        ask_older(client, store, &chat);
        b.current = Some((chat, first, Instant::now()));
        break;
    }
    if b.current.is_none() {
        let text = if b.got == 0 && b.silent >= b.total {
            "Your phone sent no older messages. Keep WhatsApp open on your phone with the internet on, then try again.".to_string()
        } else {
            format!("Done: {} older messages came from your phone.", b.got)
        };
        js(sink, "toast", serde_json::json!(text));
        js(sink, "backfill", serde_json::json!({ "active": false }));
        *backfill = None;
        return;
    }
    backfill_progress(sink, store, backfill.as_ref());
}

fn backfill_progress(sink: &Sink, store: &Store, backfill: Option<&Backfill>) {
    let Some(b) = backfill else { return };
    let name = b.current.as_ref().map(|(c, _, _)| store.display_name(c)).unwrap_or_default();
    let done = b.total - b.queue.len() - usize::from(b.current.is_some());
    js(sink, "backfill", serde_json::json!({ "active": true, "chat": name, "done": done, "total": b.total, "got": b.got }));
}

fn watch_presence(client: &Arc<Client>, watched: &mut std::collections::HashSet<String>, chat: &str) {
    if !(chat.ends_with("@s.whatsapp.net") || chat.ends_with("@lid")) || !watched.insert(chat.to_string()) {
        return;
    }
    let Ok(jid) = chat.parse::<Jid>() else { return };
    let c = client.clone();
    tokio::spawn(async move { let _ = c.presence().subscribe(jid).await; });
}

/// The page's online line for a chat: `{chat, online, last}` (last 0: not shared, or not known yet).
fn presence_json(chat: &str, p: Option<&(bool, i64)>) -> serde_json::Value {
    let (online, last) = p.copied().unwrap_or((false, 0));
    serde_json::json!({ "chat": chat, "online": online, "last": last })
}

/// Receipts that arrived before this message of yours: used now. Returns the message as stored.
fn take_early(early: &mut Vec<(String, String, u8, String, i64, Instant)>, store: &mut Store, chat: &str, msg: Msg) -> Msg {
    let mut used = false;
    for (_, _, level, reader, at, _) in early.extract_if(.., |e| e.0 == chat && e.1 == msg.id) {
        used |= store.apply_receipt(chat, &msg.id, level, &reader, at).is_some();
    }
    if used { store.find(chat, &msg.id).cloned().unwrap_or(msg) } else { msg }
}

/// New ticks for messages on screen: `[id, level, played]` each.
fn send_ticks(sink: &Sink, store: &Store, chat: &str, ids: &[String]) {
    let list: Vec<serde_json::Value> = ids.iter().filter_map(|id| store.find(chat, id)).map(|m| serde_json::json!([m.id, m.status, m.played])).collect();
    if !list.is_empty() {
        js(sink, "ticks", serde_json::json!({ "chat": chat, "ticks": list }));
    }
}

fn send_group_info(sink: &Sink, store: &Store, chat: &str) {
    let members: Vec<serde_json::Value> = store.members.get(chat).map(|m| {
        let mut v: Vec<&(String, bool)> = m.iter().collect();
        v.sort_by_key(|(id, admin)| (!*admin, store.display_name(id).to_lowercase()));
        v.iter().map(|(id, admin)| serde_json::json!({
            "id": id, "admin": admin, "me": store.is_me(id),
            "name": if store.is_me(id) { "You".to_string() } else { store.display_name(id).trim_start_matches("~ ").to_string() },
            "number": store.links.get(id).map(|p| p.as_str()).unwrap_or(id.as_str()).split('@').next().filter(|n| n.chars().all(|c| c.is_ascii_digit())).map(|n| format!("+{n}")),
            "avatar": store.avatar_url(id),
        })).collect()
    }).unwrap_or_default();
    let is_admin = store.members.get(chat).is_some_and(|m| m.iter().any(|(id, a)| *a && store.is_me(id)));
    js(sink, "groupInfo", serde_json::json!({
        "chat": chat, "group": true, "is_admin": is_admin, "name": store.display_name(chat), "desc": store.prefs.get(&format!("desc:{chat}")),
        "members": members, "ephemeral": store.chats.get(chat).map(|c| c.ephemeral).unwrap_or(0), "avatar": store.avatar_url(chat),
    }));
}

/// Looks up a profile picture (the small one) and saves it in the media folder. "" when there's none.
/// Looks up a profile picture (the small one) and saves it in the media folder.
/// Ok(Some(file)): found. Ok(None): there is none (or it's private). Err: ask again later.
async fn fetch_avatar(client: &Client, dir: &Path, jid: &str) -> Result<Option<String>, String> {
    use whatsapp_rust::{ProfilePictureLookup, ProfilePictureRequest, ProfilePictureTarget, ProfilePictureType};
    let j: Jid = jid.parse().map_err(|_| "bad address".to_string())?;
    let group = jid.ends_with("@g.us");
    let ask = |target| async move {
        tokio::time::timeout(Duration::from_secs(15), client.pictures().lookup(ProfilePictureRequest::new(target, ProfilePictureType::Preview)))
            .await
            .map_err(|_| "timed out".to_string())?
            .map_err(|e| e.to_string())
    };
    let mut found = ask(if group { ProfilePictureTarget::Group(&j) } else { ProfilePictureTarget::Contact(&j) }).await;
    // A community's picture lives on the community, not its announcement group.
    if group && !matches!(found, Ok(ProfilePictureLookup::Found(_)))
        && let Ok(f @ ProfilePictureLookup::Found(_)) = ask(ProfilePictureTarget::Community(&j)).await {
            found = Ok(f);
        }
    let url = match found? {
        ProfilePictureLookup::Found(p) => p.url,
        ProfilePictureLookup::NotFound | ProfilePictureLookup::NotAuthorized => return Ok(None),
        _ => return Err("no answer".into()),
    };
    let data = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, String> {
        let mut resp = ureq::get(&url).call().map_err(|e| e.to_string())?;
        resp.body_mut().with_config().limit(5 << 20).read_to_vec().map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;
    if data.is_empty() {
        return Err("empty picture".into());
    }
    let name = format!("avatar-{}.jpg", safe_name(&jid.replace('@', "_")));
    let folder = dir.join("media");
    let _ = std::fs::create_dir_all(&folder);
    write_private(&folder.join(&name), &data).map_err(|e| e.to_string())?;
    Ok(Some(name))
}

/// Tells WhatsApp (and so the phone) about a chat's new state, on the side.
fn chat_action(client: &Arc<Client>, sink: &Sink, chat: &str, action: &str, hours: i64) {
    let (c, sink, chat, action) = (client.clone(), sink.clone(), chat.to_string(), action.to_string());
    tokio::spawn(async move {
        let Ok(jid) = chat.parse::<Jid>() else { return };
        let a = c.chat_actions();
        let done = match action.as_str() {
            "pin" => a.pin_chat(&jid).await,
            "unpin" => a.unpin_chat(&jid).await,
            "mute" if hours > 0 => a.mute_chat_until(&jid, (chrono_now() + hours * 3600) * 1000).await,
            "mute" => a.mute_chat(&jid).await,
            "unmute" => a.unmute_chat(&jid).await,
            "archive" => a.archive_chat(&jid, None).await,
            "unarchive" => a.unarchive_chat(&jid, None).await,
            "unread" => a.mark_chat_as_read(&jid, false, None).await,
            "read" => a.mark_chat_as_read(&jid, true, None).await,
            _ => return,
        };
        if let Err(e) = done {
            js(&sink, "toast", serde_json::json!(format!("Your phone didn't get that change: {e}")));
        }
    });
}

/// The message to send when forwarding `m` (marked "Forwarded", like on the phone).
fn forward_message(m: &Msg) -> Option<wa::Message> {
    use whatsapp_rust::protobuf::Message as _;
    if m.deleted {
        return None;
    }
    let ctx = || {
        let mut ci = wa::ContextInfo::default();
        ci.is_forwarded = Some(true);
        ci.forwarding_score = Some(1);
        MessageField::some(ci)
    };
    let bytes = unb64(&m.media);
    let mut out = wa::Message::default();
    match m.kind.as_str() {
        "" => {
            let mut et = wa::message::ExtendedTextMessage::default();
            et.text = Some(m.text.clone());
            et.context_info = ctx();
            out.extended_text_message = MessageField::some(et);
        }
        "image" => {
            let mut x = wa::message::ImageMessage::decode_from_slice(&bytes?).ok()?;
            x.context_info = ctx();
            out.image_message = MessageField::some(x);
        }
        "video" => {
            let mut x = wa::message::VideoMessage::decode_from_slice(&bytes?).ok()?;
            x.context_info = ctx();
            out.video_message = MessageField::some(x);
        }
        "audio" => {
            let mut x = wa::message::AudioMessage::decode_from_slice(&bytes?).ok()?;
            x.context_info = ctx();
            out.audio_message = MessageField::some(x);
        }
        "document" => {
            let mut x = wa::message::DocumentMessage::decode_from_slice(&bytes?).ok()?;
            x.context_info = ctx();
            out.document_message = MessageField::some(x);
        }
        "sticker" => {
            let mut x = wa::message::StickerMessage::decode_from_slice(&bytes?).ok()?;
            x.context_info = ctx();
            out.sticker_message = MessageField::some(x);
        }
        _ => return None,
    }
    Some(out)
}

/// Uploads a recording and sends it as a voice message.
async fn send_voice(client: &Client, dir: &Path, chat: &str, data: Vec<u8>, secs: u32) -> Result<Msg, String> {
    use whatsapp_rust::protobuf::Message as _;
    use whatsapp_rust::download::MediaType;
    let jid: Jid = chat.parse().map_err(|_| "Unknown chat".to_string())?;
    let up = client.upload(data.clone(), MediaType::Audio, whatsapp_rust::UploadOptions::default()).await.map_err(|e| format!("Couldn't upload the voice message: {e}"))?;
    let mut a = wa::message::AudioMessage::default();
    a.url = Some(up.url.clone());
    a.direct_path = Some(up.direct_path.clone());
    a.media_key = Some(up.media_key.to_vec());
    a.file_enc_sha256 = Some(up.file_enc_sha256.to_vec());
    a.file_sha256 = Some(up.file_sha256.to_vec());
    a.file_length = Some(up.file_length);
    a.media_key_timestamp = Some(up.media_key_timestamp);
    a.mimetype = Some("audio/ogg; codecs=opus".into());
    a.seconds = Some(secs);
    a.ptt = Some(true);
    let out_media = b64(&a.encode_to_vec());
    let mut message = wa::Message::default();
    message.audio_message = MessageField::some(a);
    let sent = client.send_message(jid, message).await.map_err(|e| format!("Couldn't send the voice message: {e}"))?;
    let out = Msg {
        id: sent.message_id.to_string(),
        from_me: true,
        ts: chrono_now(),
        status: 1,
        kind: "audio".into(),
        mime: "audio/ogg; codecs=opus".into(),
        media: out_media,
        ..Default::default()
    };
    let _ = std::fs::create_dir_all(dir.join("media"));
    let _ = write_private(&dir.join("media").join(format!("{}.ogg", safe_name(&out.id))), &data);
    Ok(out)
}

/// Redraws one message in the page.
fn update_msg(sink: &Sink, store: &Store, chat: &str, id: &str) {
    if let Some(m) = store.find(chat, id) {
        js(sink, "update", serde_json::json!({ "chat": chat, "message": store.msg_json(chat.ends_with("@g.us"), m) }));
    }
}

fn mark_deleted(store: &mut Store, chat: &str, id: &str) -> bool {
    let Some(t) = store.find_mut(chat, id) else { return false };
    t.deleted = true;
    t.text.clear();
    t.kind.clear();
    t.media.clear();
    t.quote = None;
    t.reactions.clear();
    true
}

/// Tells the senders the newest `count` incoming messages of a chat have been read (blue ticks), except
/// people you chose not to (they keep grey ticks). True when some were held back.
fn send_read(client: &Arc<Client>, store: &Store, chat: &str, count: usize) -> bool {
    let Some(c) = store.chats.get(chat) else { return false };
    if count == 0 {
        return false;
    }
    let group = c.group || chat.ends_with("@g.us");
    let mut held = false;
    let mut by_sender: HashMap<String, Vec<String>> = HashMap::new();
    for m in c.messages.iter().rev().filter(|m| !m.from_me && !m.id.is_empty()).take(count.min(100)) {
        if !store.sends_read(chat, &m.sender) {
            held = true;
            continue;
        }
        let who = if group { m.sender.clone() } else { String::new() };
        by_sender.entry(who).or_default().push(m.id.clone());
    }
    if by_sender.is_empty() {
        return held;
    }
    let (client, chat) = (client.clone(), chat.to_string());
    tokio::spawn(async move {
        let Ok(jid) = chat.parse::<Jid>() else { return };
        for (sender, ids) in by_sender {
            let sender: Option<Jid> = if sender.is_empty() { None } else { sender.parse().ok() };
            let ids: Vec<&str> = ids.iter().map(|s| s.as_str()).collect();
            let _ = client.mark_as_read(&jid, sender.as_ref(), &ids).await;
        }
    });
    held
}

/// A text message that replies to (quotes) `q`.
fn reply_message(text: &str, q: &Msg, quoted_sender: String) -> wa::Message {
    let mut ci = wa::ContextInfo::default();
    ci.stanza_id = Some(q.id.clone());
    ci.participant = Some(quoted_sender);
    ci.quoted_message = MessageField::some(wa::Message::text(label(q)));
    let mut et = wa::message::ExtendedTextMessage::default();
    et.text = Some(text.to_string());
    et.context_info = MessageField::some(ci);
    let mut m = wa::Message::default();
    m.extended_text_message = MessageField::some(et);
    m
}

/// Uploads a picture (sent as a photo) or any other file (sent as a document) and sends it.
async fn send_file(client: &Client, dir: &Path, chat: &str, name: &str, mime: &str, data: Vec<u8>, caption: &str) -> Result<Msg, String> {
    use whatsapp_rust::protobuf::Message as _;
    use whatsapp_rust::download::MediaType;
    if data.len() > 100 << 20 {
        return Err("Files up to 100 MB can be sent from here.".into());
    }
    let jid: Jid = chat.parse().map_err(|_| "Unknown chat".to_string())?;
    let photo = matches!(mime, "image/jpeg" | "image/png" | "image/webp");
    let kind = if photo { MediaType::Image } else { MediaType::Document };
    let up = client.upload(data.clone(), kind, whatsapp_rust::UploadOptions::default()).await.map_err(|e| format!("Couldn't upload {name}: {e}"))?;
    let caption = Some(caption.trim().to_string()).filter(|c| !c.is_empty());
    let mut message = wa::Message::default();
    let mut out = Msg { from_me: true, ts: chrono_now(), status: 1, mime: mime.to_string(), text: caption.clone().unwrap_or_default(), ..Default::default() };
    if photo {
        let mut im = wa::message::ImageMessage::default();
        im.url = Some(up.url.clone());
        im.direct_path = Some(up.direct_path.clone());
        im.media_key = Some(up.media_key.to_vec());
        im.file_enc_sha256 = Some(up.file_enc_sha256.to_vec());
        im.file_sha256 = Some(up.file_sha256.to_vec());
        im.file_length = Some(up.file_length);
        im.media_key_timestamp = Some(up.media_key_timestamp);
        im.mimetype = Some(mime.to_string());
        im.caption = caption;
        if let Ok(img) = image::load_from_memory(&data) {
            im.width = Some(img.width());
            im.height = Some(img.height());
        }
        out.kind = "image".into();
        out.media = b64(&im.encode_to_vec());
        message.image_message = MessageField::some(im);
    } else {
        let mut d = wa::message::DocumentMessage::default();
        d.url = Some(up.url.clone());
        d.direct_path = Some(up.direct_path.clone());
        d.media_key = Some(up.media_key.to_vec());
        d.file_enc_sha256 = Some(up.file_enc_sha256.to_vec());
        d.file_sha256 = Some(up.file_sha256.to_vec());
        d.file_length = Some(up.file_length);
        d.media_key_timestamp = Some(up.media_key_timestamp);
        d.mimetype = Some(if mime.is_empty() { "application/octet-stream".into() } else { mime.to_string() });
        d.file_name = Some(name.to_string());
        d.title = Some(name.to_string());
        d.caption = caption;
        out.kind = "document".into();
        out.file = name.to_string();
        out.media = b64(&d.encode_to_vec());
        message.document_message = MessageField::some(d);
    }
    let sent = client.send_message(jid, message).await.map_err(|e| format!("Couldn't send {name}: {e}"))?;
    out.id = sent.message_id.to_string();
    // Keep our own copy so it shows without downloading it again.
    let path = dir.join("media").join(format!("{}.{}", safe_name(&out.id), ext_for(&out)));
    let _ = std::fs::create_dir_all(dir.join("media"));
    let _ = write_private(&path, &data);
    Ok(out)
}

/// A free file name in `folder` ("name (2).txt" when "name.txt" exists).
fn unique_path(folder: &Path, name: &str) -> PathBuf {
    let base = Path::new(name);
    let stem = base.file_stem().and_then(|s| s.to_str()).unwrap_or("file").to_string();
    let ext = base.extension().and_then(|s| s.to_str()).map(|e| format!(".{e}")).unwrap_or_default();
    let mut target = folder.join(name);
    let mut n = 2;
    while target.exists() {
        target = folder.join(format!("{stem} ({n}){ext}"));
        n += 1;
    }
    target
}

/// The chat as plain text, one message per line, like WhatsApp's own export.
fn export_text(store: &Store, chat: &str) -> String {
    use chrono::TimeZone;
    let Some(c) = store.chats.get(chat) else { return String::new() };
    let mut out = format!("{}\n\n", store.display_name(chat));
    for m in &c.messages {
        let when = chrono::Local.timestamp_opt(m.ts, 0).single().map(|t| t.format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default();
        let who = if m.from_me { "You".to_string() } else if c.group { store.display_name(&m.sender) } else { store.display_name(chat) };
        let mut shown = m.clone();
        shown.text = store.render_text(m);
        let mut line = label(&shown);
        if m.edited {
            line.push_str(" (edited)");
        }
        out.push_str(&format!("[{when}] {who}: {line}\n"));
    }
    out
}

/// Asks the library which phone number belongs to each hidden id (it learns them as it goes).
async fn lookup_links(client: &Arc<Client>, lids: Vec<String>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for lid in lids {
        let Ok(jid) = lid.parse::<Jid>() else { continue };
        if let Ok(Some(e)) = client.get_lid_pn_entry(&jid).await {
            out.push((lid, format!("{}@s.whatsapp.net", e.phone_number)));
        }
    }
    out
}

fn chrono_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// The code as an SVG picture, dark on white so phones read it in any theme.
pub fn qr_svg(code: &str) -> String {
    use qrcode::render::svg;
    match qrcode::QrCode::new(code.as_bytes()) {
        Ok(q) => q
            .render::<svg::Color>()
            .min_dimensions(264, 264)
            .quiet_zone(true)
            .dark_color(svg::Color("#0b141a"))
            .light_color(svg::Color("#ffffff"))
            .build(),
        Err(_) => String::new(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn files_that_run_programs_are_recognised() {
        for n in ["invoice.pdf.exe", "a.EXE", "x.lnk ", "setup.msi.", "run.sh", "macro.docm", "/media/ab.desktop"] {
            assert!(super::runs_code(n), "{n}");
        }
        for n in ["Menu.pdf", "photo.jpg", "notes.txt", "exe", "", "report.docx", "song.mp3"] {
            assert!(!super::runs_code(n), "{n}");
        }
    }

    #[test]
    fn blocked_people_and_channels_stay_out_of_the_list() {
        use super::*;
        let mut store = Store::default();
        for id in ["111@s.whatsapp.net", "222@s.whatsapp.net", "333@newsletter"] {
            store.chats.insert(id.into(), Chat { id: id.into(), name: id.into(), messages: vec![Msg { id: "m".into(), text: "hi".into(), ..Default::default() }], unread: 1, ..Default::default() });
        }
        // Blocked by their hidden id; the chat is under their phone number.
        store.links.insert("999@lid".into(), "222@s.whatsapp.net".into());
        store.links.insert("222@s.whatsapp.net".into(), "999@lid".into());
        store.blocked = vec!["999@lid".into()];
        assert!(store.is_blocked("222@s.whatsapp.net") && store.is_blocked("999@lid") && !store.is_blocked("111@s.whatsapp.net"));
        let ids: Vec<String> = store.list_json().as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap().to_string()).collect();
        assert_eq!(ids, vec!["111@s.whatsapp.net".to_string()]);
        assert_eq!(store.unread_total(), 1);
    }

    #[test]
    fn every_chat_the_phone_lists_is_listed() {
        let mut s = Store::default();
        let chat = |id: &str| Chat { id: id.into(), ..Default::default() };
        // Dated or unread, though none of their messages came over; and an address nobody wrote to.
        s.chats.insert("1@s.whatsapp.net".into(), Chat { ts: 50, ..chat("1@s.whatsapp.net") });
        s.chats.insert("2@s.whatsapp.net".into(), Chat { unread: 1, ..chat("2@s.whatsapp.net") });
        s.chats.insert("3@s.whatsapp.net".into(), chat("3@s.whatsapp.net"));
        s.chats.insert("4@s.whatsapp.net".into(), Chat { ts: 60, ..chat("4@s.whatsapp.net") });
        s.blocked.push("4@s.whatsapp.net".into());
        let list = s.list_json();
        let ids: Vec<&str> = list.as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap()).collect();
        assert_eq!(ids, vec!["1@s.whatsapp.net", "2@s.whatsapp.net"]);
        assert_eq!(list[0]["empty"], true);
    }

    #[test]
    fn group_notifications_say_who_and_where() {
        use super::*;
        let mut store = Store::default();
        store.me = vec!["100@s.whatsapp.net".into()];
        let g = "120363000000000001@g.us";
        store.chats.insert(g.into(), Chat { id: g.into(), group: true, ..Default::default() });
        // No name yet: not "named", and without members it's simply "Group" (never its number).
        assert!(!store.group_named(g));
        assert_eq!(store.display_name(g), "Group");
        // Members known: their names, like WhatsApp shows an unnamed group.
        store.contacts.insert("1@s.whatsapp.net".into(), "Ana".into());
        store.names.insert("2@s.whatsapp.net".into(), "Ben".into());
        store.members.insert(g.into(), vec![("100@s.whatsapp.net".into(), false), ("1@s.whatsapp.net".into(), false), ("2@s.whatsapp.net".into(), false)]);
        assert_eq!(store.display_name(g), "Ana, Ben");
        // A number in place of a name doesn't count as one.
        store.chats.get_mut(g).unwrap().name = "120363000000000001".into();
        assert!(!store.group_named(g));
        store.chats.get_mut(g).unwrap().name = "Weekend hike".into();
        assert!(store.group_named(g) && store.display_name(g) == "Weekend hike");
        // Senders: saved contact name first, then the name they chose, then their number.
        store.links.insert("77@lid".into(), "1@s.whatsapp.net".into());
        assert_eq!(store.sender_name("77@lid", "ana_k"), "Ana");
        assert_eq!(store.sender_name("2@s.whatsapp.net", "Benny"), "Benny");
        assert_eq!(store.sender_name("2@s.whatsapp.net", ""), "Ben");
        assert_eq!(store.sender_name("3@s.whatsapp.net", ""), "+3");
    }

    #[test]
    fn blue_ticks_one_person_at_a_time() {
        use super::*;
        let mut store = Store::default();
        let (ana, ben, g) = ("1@s.whatsapp.net", "2@s.whatsapp.net", "g@g.us");
        store.links.insert("77@lid".into(), ben.into());
        assert!(store.sends_read(ana, "") && store.sends_read(g, "77@lid:3") && store.sends_read(g, "88@lid"));
        // Ben gets grey ticks, in his chat and for his messages in groups (even by his hidden id).
        store.prefs.insert(format!("read:{ben}"), "off".into());
        assert!(!store.sends_read(ben, "") && !store.sends_read(g, "77@lid") && store.sends_read(g, ana));
        // Someone not matched to a number yet might be Ben: held back while anyone is on grey ticks.
        assert!(!store.sends_read(g, "88@lid"));
        // A whole group off; a person's own choice still wins inside it.
        store.prefs.insert(format!("read:{g}"), "off".into());
        store.prefs.insert(format!("read:{ana}"), "on".into());
        assert!(store.sends_read(g, ana) && !store.sends_read(g, "3@s.whatsapp.net"));
        // Default off for everyone, with Ana as the exception.
        store.prefs.insert("readmode".into(), "off".into());
        assert!(store.sends_read(ana, "") && !store.sends_read("3@s.whatsapp.net", ""));
    }

    #[test]
    fn group_ticks_wait_for_everyone() {
        use super::*;
        let mut store = Store::default();
        store.me = vec!["100@s.whatsapp.net".into()];
        let g = "g1@g.us";
        store.members.insert(g.into(), vec![("100@s.whatsapp.net".into(), true), ("1@s.whatsapp.net".into(), false), ("2@s.whatsapp.net".into(), false)]);
        store.links.insert("77@lid".into(), "2@s.whatsapp.net".into());
        let mut m = Msg { id: "x".into(), from_me: true, status: 1, kind: "audio".into(), ..Default::default() };
        // One of two has it: still one tick; own other device doesn't count.
        m.receipts.insert("1@s.whatsapp.net".into(), (3, 1));
        m.receipts.insert("100@s.whatsapp.net".into(), (2, 1));
        assert_eq!(store.ticks_for(g, &m), (1, false));
        // Both have it (one named by hidden id), one read: two grey ticks.
        m.receipts.insert("77@lid".into(), (2, 2));
        assert_eq!(store.ticks_for(g, &m), (2, false));
        // Both read: blue. Both played: microphone blue too.
        m.receipts.insert("77@lid".into(), (3, 3));
        assert_eq!(store.ticks_for(g, &m), (3, false));
        m.receipts.insert("1@s.whatsapp.net".into(), (4, 4));
        m.receipts.insert("77@lid".into(), (4, 4));
        assert_eq!(store.ticks_for(g, &m), (3, true));
        // A wrongly blue message from before is corrected once members are known.
        let mut old = Msg { id: "o".into(), from_me: true, status: 3, ..Default::default() };
        old.receipts.insert("1@s.whatsapp.net".into(), (3, 1));
        assert_eq!(store.ticks_for(g, &old), (1, false));
        // WhatsApp's own history state is never undercut.
        old.wa_status = 2;
        assert_eq!(store.ticks_for(g, &old), (2, false));
        // Members unknown: left as it is. One-to-one: the person's receipt decides.
        assert_eq!(store.ticks_for("g2@g.us", &old), (3, false));
        let mut one = Msg { id: "y".into(), from_me: true, status: 1, ..Default::default() };
        one.receipts.insert("1@s.whatsapp.net".into(), (4, 1));
        assert_eq!(store.ticks_for("1@s.whatsapp.net", &one), (3, true));
    }

    #[test]
    fn receipt_times_and_early_receipts() {
        use super::*;
        let mut store = Store::default();
        store.me = vec!["100@s.whatsapp.net".into()];
        let p = "1@s.whatsapp.net";
        // A receipt that beats our own copy of the message waits, then applies.
        let mut early = vec![(p.to_string(), "e".to_string(), 3u8, p.to_string(), 50i64, Instant::now())];
        let m = Msg { id: "e".into(), from_me: true, status: 1, ..Default::default() };
        store.add(p, false, m.clone(), false);
        let m = take_early(&mut early, &mut store, p, m);
        assert!(early.is_empty());
        assert_eq!((m.status, m.times.get(p).copied()), (3, Some((50, 50, 0))));
        // Each step keeps its first time; a late, lower receipt changes nothing.
        store.add(p, false, Msg { id: "t".into(), from_me: true, status: 1, ..Default::default() }, false);
        store.apply_receipt(p, "t", 2, p, 10);
        store.apply_receipt(p, "t", 3, p, 20);
        store.apply_receipt(p, "t", 2, p, 30);
        let m = store.find(p, "t").unwrap();
        assert_eq!((m.status, m.receipts[p], m.times[p]), (3, (3, 20), (10, 20, 0)));
        // Someone else's message is never ticked.
        store.add(p, false, Msg { id: "in".into(), from_me: false, ..Default::default() }, false);
        assert_eq!(store.apply_receipt(p, "in", 3, p, 5), None);
    }

    #[test]
    fn hiding_online_status() {
        use super::*;
        assert!(matches!(command(&serde_json::json!({ "t": "native", "a": "online", "show": false })), Some(Cmd::ShowOnline(false))));
        assert!(matches!(command(&serde_json::json!({ "t": "native", "a": "online", "show": true })), Some(Cmd::ShowOnline(true))));
        let mut store = Store::default();
        assert!(!store.hides_online());
        store.prefs.insert("online".into(), "hidden".into());
        assert!(store.hides_online());
        // The page's line: last seen when known, nothing when not shared.
        assert_eq!(presence_json("1@s.whatsapp.net", Some(&(false, 1700000000))), serde_json::json!({ "chat": "1@s.whatsapp.net", "online": false, "last": 1700000000 }));
        assert_eq!(presence_json("1@s.whatsapp.net", None)["last"], 0);
    }

    #[test]
    fn link_in_use_elsewhere_is_remembered() {
        use super::*;
        // "Use it here" from the page.
        assert!(matches!(command(&serde_json::json!({ "t": "native", "a": "usehere" })), Some(Cmd::UseHere)));
        // Kept across restarts (so this copy doesn't take the link back by itself), absent when false.
        let dir = std::env::temp_dir().join(format!("darkhub-elsewhere-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("store.json");
        let mut s = Store::default();
        s.save(&path);
        assert!(!std::fs::read_to_string(&path).unwrap().contains("elsewhere"));
        s.elsewhere = true;
        s.save(&path);
        assert!(Store::load(&path).elsewhere);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_filters() {
        use super::*;
        let q = SearchQuery::parse(r#"from:"Anna Maria" in:family has:photo is:starred Hello  there"#);
        assert_eq!(q, SearchQuery { words: "hello there".into(), from: Some("anna maria".into()), chat: Some("family".into()), has: vec!["image".into()], starred: true });
        assert!(!SearchQuery::parse("a").ready() && SearchQuery::parse("has:link").ready() && SearchQuery::parse("ab").ready());
        assert_eq!(SearchQuery::parse("has:banana").words, "has:banana");
        let pic = Msg { kind: "image".into(), text: "Look at this".into(), starred: true, ..Default::default() };
        let mine = Msg { from_me: true, text: "see https://example.org".into(), ..Default::default() };
        let anna = || "Anna Maria Lopez".to_string();
        assert!(SearchQuery::parse("has:photo look").matches(&pic, anna));
        assert!(!SearchQuery::parse("has:photo").matches(&mine, anna));
        assert!(SearchQuery::parse("has:link from:me").matches(&mine, String::new));
        assert!(!SearchQuery::parse("from:me").matches(&pic, anna));
        assert!(SearchQuery::parse("from:anna is:starred").matches(&pic, anna));
        assert!(!SearchQuery::parse("from:bob").matches(&pic, anna));
    }

    /// How long the busy parts take on a big store: `cargo test --release busy_store -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn busy_store_timings() {
        use super::*;
        let mut store = Store::default();
        for c in 0..300 {
            let id = format!("{c}@s.whatsapp.net");
            let messages = (0..KEEP_PER_CHAT)
                .map(|i| Msg { id: format!("m{c}-{i}"), text: format!("message number {i} in chat {c}, with some ordinary text"), ts: i as i64, ..Default::default() })
                .collect();
            store.chats.insert(id.clone(), Chat { id, name: format!("Chat {c}"), messages, ..Default::default() });
        }
        let dir = std::env::temp_dir().join(format!("darkhub-busy-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let t = Instant::now();
        store.save(&dir.join("chats.json"));
        let save = t.elapsed();
        let t = Instant::now();
        let all = store.messages_json("5@s.whatsapp.net", usize::MAX).to_string().len();
        let full = t.elapsed();
        let t = Instant::now();
        let page = store.messages_json("5@s.whatsapp.net", PAGE).to_string().len();
        let paged = t.elapsed();
        let t = Instant::now();
        let _ = store.list_json().to_string();
        let list = t.elapsed();
        let size = std::fs::metadata(dir.join("chats.json")).map(|m| m.len()).unwrap_or(0);
        let _ = std::fs::remove_dir_all(&dir);
        eprintln!("store {} MB: save {save:?}; open chat all 2000 msgs {full:?} ({all} B) vs {PAGE} {paged:?} ({page} B); chat list {list:?}", size >> 20);
    }

    use super::*;

    fn msg(id: &str, ts: i64) -> Msg {
        Msg { id: id.into(), text: "hi".into(), ts, ..Default::default() }
    }

    #[test]
    fn contact_list_has_each_person_once_by_name() {
        let mut s = Store::default();
        assert!(s.link("11122233344455@lid", "4915550001@s.whatsapp.net"));
        // Saved under both addresses: still one person, under the phone number.
        s.contacts.insert("11122233344455@lid".into(), "Maya Weber".into());
        s.contacts.insert("4915550001@s.whatsapp.net".into(), "Maya Weber".into());
        s.contacts.insert("4930000002@s.whatsapp.net".into(), "anna".into());
        s.contacts.insert("4930000003@s.whatsapp.net".into(), "  ".into());
        s.add("4930000002@s.whatsapp.net", false, msg("a", 1), false);
        let list = s.contacts_json();
        let list = list.as_array().unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!((list[0]["name"].as_str(), list[0]["chat"].as_bool()), (Some("anna"), Some(true)));
        assert_eq!(list[1]["id"], "4915550001@s.whatsapp.net");
        assert_eq!((list[1]["phone"].as_str(), list[1]["chat"].as_bool()), (Some("+4915550001"), Some(false)));
    }

    #[test]
    fn new_links_ask_the_phone_for_all_history() {
        let props = full_history_props("DarkHub");
        assert_eq!(props.require_full_sync, Some(true));
        assert_eq!(props.history_sync_config.as_ref().and_then(|h| h.full_sync_days_limit), Some(365));
        assert!("{\"t\":\"native\",\"a\":\"backfill\",\"chat\":\"\"}".parse::<serde_json::Value>().ok().and_then(|v| command(&v)).is_some_and(|c| matches!(c, Cmd::Backfill { stop: false, .. })));
    }

    #[test]
    fn names_follow_contacts_then_groups_then_push_names() {
        let mut s = Store::default();
        s.add("11122233344455@lid", false, msg("a", 1), true);
        s.add("4915550001@s.whatsapp.net", false, msg("b", 2), false);
        assert_eq!(s.display_name("11122233344455@lid"), "Unknown number");
        s.names.insert("11122233344455@lid".into(), "Maya".into());
        assert_eq!(s.display_name("11122233344455@lid"), "~ Maya");
        // Learning the phone number joins the two chats into one.
        assert!(s.link("11122233344455@lid", "4915550001:3@s.whatsapp.net"));
        s.merge_links();
        assert_eq!(s.chats.len(), 1);
        assert_eq!(s.chats["4915550001@s.whatsapp.net"].messages.len(), 2);
        assert_eq!(s.display_name("4915550001@s.whatsapp.net"), "~ Maya");
        // A saved contact wins, whichever address it was saved under.
        s.contacts.insert("11122233344455@lid".into(), "Maya Weber".into());
        assert_eq!(s.display_name("4915550001@s.whatsapp.net"), "Maya Weber");
        // New messages to the hidden id land in the same chat.
        s.add("11122233344455@lid", false, msg("c", 3), false);
        assert_eq!(s.chats.len(), 1);
        // Unknown people still show their number; nameless groups say so.
        assert_eq!(s.display_name("4930123@s.whatsapp.net"), "+4930123");
        assert_eq!(s.display_name("123-456@g.us"), "Group");
        // Mentions read as names, with or without the message's list of mentions.
        let mut m = msg("d", 4);
        m.text = "hey @11122233344455 and @4930123, mail me@x.de".into();
        assert_eq!(s.render_text(&m), "hey @Maya Weber and @4930123, mail me@x.de");
        m.mentions = vec!["4930123@s.whatsapp.net".into()];
        assert_eq!(s.render_text(&m), "hey @Maya Weber and @+4930123, mail me@x.de");
    }

    #[test]
    fn pictures_replies_and_labels() {
        use whatsapp_rust::protobuf::Message as _;
        let mut im = wa::message::ImageMessage::default();
        im.caption = Some("Sunset".into());
        im.mimetype = Some("image/jpeg".into());
        im.direct_path = Some("/v/t62/abc".into());
        let mut ci = wa::ContextInfo::default();
        ci.stanza_id = Some("Q1".into());
        ci.participant = Some("4915550001@s.whatsapp.net".into());
        ci.quoted_message = MessageField::some(wa::Message::text("where are you?"));
        im.context_info = MessageField::some(ci);
        let mut m = wa::Message::default();
        m.image_message = MessageField::some(im);
        let c = content(&m).expect("a picture is shown");
        assert_eq!((c.kind.as_str(), c.text.as_str(), ext_for(&c).as_str()), ("image", "Sunset", "jpg"));
        assert_eq!(label(&c), "📷 Sunset");
        let q = c.quote.clone().expect("it quotes a message");
        assert_eq!((q.id.as_str(), q.text.as_str()), ("Q1", "where are you?"));
        // The download reference survives the trip through chats.json.
        let back = wa::message::ImageMessage::decode_from_slice(&unb64(&c.media).unwrap()).unwrap();
        assert_eq!(back.direct_path.as_deref(), Some("/v/t62/abc"));
        // Duplicate received photo with a different stanza ID but same SHA-256 is dropped.
        let mut im_dup = wa::message::ImageMessage::default();
        im_dup.file_sha256 = Some(vec![7, 8, 9, 10]);
        let mut m1 = wa::Message::default();
        m1.image_message = whatsapp_rust::protobuf::MessageField::some(im_dup.clone());
        let mut p1 = content(&m1).unwrap();
        p1.id = "IMG_A".into();
        p1.ts = 1000;
        let mut p2 = p1.clone();
        p2.id = "IMG_B".into();
        p2.ts = 1002;
        let mut st = Store::default();
        assert!(st.add("4915550001@s.whatsapp.net", false, p1, true));
        assert!(!st.add("4915550001@s.whatsapp.net", false, p2, true));
        assert_eq!(st.chats["4915550001@s.whatsapp.net"].messages.len(), 1);
        // A reply quotes the message it answers.
        let mut c = c;
        c.id = "P1".into();
        let r = reply_message("on my way", &c, "4915550001@s.whatsapp.net".into());
        let et = r.extended_text_message.as_option().unwrap();
        assert_eq!(et.text.as_deref(), Some("on my way"));
        assert_eq!(et.context_info.as_option().and_then(|c| c.stanza_id.clone()).as_deref(), Some("P1"));
    }

    #[test]
    fn export_and_deletions() {
        let mut s = Store::default();
        let mut a = msg("x", 1_700_000_000);
        a.text = "hello".into();
        s.add("4930123@s.whatsapp.net", false, a, false);
        let mut b = msg("y", 1_700_000_100);
        b.from_me = true;
        b.text = "bye".into();
        s.add("4930123@s.whatsapp.net", false, b, false);
        assert!(mark_deleted(&mut s, "4930123@s.whatsapp.net", "y"));
        let text = export_text(&s, "4930123@s.whatsapp.net");
        assert!(text.contains("+4930123: hello"), "{text}");
        assert!(text.contains("You: 🚫 This message was deleted"), "{text}");
        assert_eq!(safe_name("a/b:c?.txt"), "a_b_c_.txt");
    }

    /// `ZD_STORE=/path/chats.json cargo test -- --ignored loads_saved_chats`: an existing store still loads.
    #[test]
    #[ignore]
    fn loads_saved_chats() {
        let path = std::env::var("ZD_STORE").expect("ZD_STORE");
        let text = std::fs::read_to_string(&path).unwrap();
        let s: Store = serde_json::from_str(&text).expect("the saved chats load");
        assert!(!s.chats.is_empty());
        let list = s.list_json();
        assert!(list.as_array().map(|a| !a.is_empty()).unwrap_or(false));
    }

    #[test]
    fn media_is_served_in_ranges_and_only_from_its_folder() {
        let dir = std::env::temp_dir().join(format!("zd-media-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ABC.mp4"), (0u8..100).collect::<Vec<_>>()).unwrap();
        let (st, h, body) = serve_media(&dir, "zdm://media/ABC.mp4", None);
        assert_eq!((st, body.len()), (200, 100));
        assert!(h.iter().any(|(k, v)| *k == "Content-Type" && v == "video/mp4"));
        let (st, h, body) = serve_media(&dir, "zdm://media/ABC.mp4", Some("bytes=10-19"));
        assert_eq!((st, body), (206, (10u8..20).collect::<Vec<_>>()));
        assert!(h.iter().any(|(k, v)| *k == "Content-Range" && v == "bytes 10-19/100"));
        assert_eq!(serve_media(&dir, "zdm://media/ABC.mp4", Some("bytes=90-")).2.len(), 10);
        assert_eq!(serve_media(&dir, "zdm://media/ABC.mp4", Some("bytes=200-")).0, 416);
        assert_eq!(serve_media(&dir, "zdm://media/..%2Fsecret", None).0, 404);
        assert_eq!(serve_media(&dir, "zdm://media/.hidden", None).0, 404);
        let _ = std::fs::remove_dir_all(dir);
    }
}
