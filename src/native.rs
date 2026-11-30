// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 ZapDark contributors
//! Native WhatsApp inside ZapDark: the whatsapp-rust library (MIT,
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
use whatsapp_rust::{AppStateResyncMode, WAPatchName};

/// What a session tells the main window.
pub enum Update {
    /// JavaScript to run in the account's page.
    Js(String),
    /// Unread chats, for the badge.
    Unread(u32),
    /// Whether the account still has to be linked.
    NeedsLogin(bool),
    /// A new message for a desktop notification.
    /// `nid` lets a click on it open the chat (`window.__zdNotifyClick`).
    Notify { nid: u64, title: String, body: String },
}

pub type Sink = Arc<dyn Fn(Update) + Send + Sync>;

/// What the page (or the main window) asks of a session.
#[derive(Debug)]
pub enum Cmd {
    /// The page has loaded: send it everything.
    Ready,
    Open(String),
    Send { chat: String, text: String },
    PairPhone(String),
    UseQr,
    Logout,
    /// Log out and stop: the account is being removed.
    Forget,
    Shutdown,
}

/// Messages kept per chat on this computer.
const KEEP_PER_CHAT: usize = 300;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Msg {
    id: String,
    from_me: bool,
    sender: String,
    text: String,
    ts: i64,
    /// People @mentioned in the text (their addresses), shown by name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    mentions: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Chat {
    id: String,
    name: String,
    group: bool,
    ts: i64,
    unread: u32,
    messages: Vec<Msg>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Store {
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
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .mode(0o600)
                .open(&tmp)
                .and_then(|mut f| f.write_all(text.as_bytes()))
        };
        if written.is_ok() {
            let _ = std::fs::rename(tmp, path);
        }
    }

    /// The phone-number address for a hidden id, when known (else the address itself).
    fn canonical(&self, id: &str) -> String {
        let id = bare(id);
        if id.ends_with("@lid") {
            if let Some(pn) = self.links.get(&id) {
                return pn.clone();
            }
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
            "Group".into()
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

    fn unread_total(&self) -> u32 {
        self.chats.values().filter(|c| c.unread > 0).count() as u32
    }

    fn list_json(&self) -> serde_json::Value {
        let mut chats: Vec<&Chat> = self.chats.values().filter(|c| !c.messages.is_empty() || !c.name.is_empty()).collect();
        chats.sort_by(|a, b| b.ts.cmp(&a.ts));
        serde_json::Value::Array(
            chats
                .iter()
                .take(500)
                .map(|c| {
                    let last = c.messages.last();
                    serde_json::json!({
                        "id": c.id, "name": self.display_name(&c.id), "group": c.group, "ts": c.ts, "unread": c.unread,
                        "last": last.map(|m| self.render_text(m)).unwrap_or_default(),
                        "last_me": last.map(|m| m.from_me).unwrap_or(false),
                    })
                })
                .collect(),
        )
    }

    fn messages_json(&self, id: &str) -> serde_json::Value {
        let Some(c) = self.chats.get(id) else { return serde_json::json!([]) };
        serde_json::Value::Array(c.messages.iter().map(|m| self.msg_json(c.group, m)).collect())
    }

    fn msg_json(&self, group: bool, m: &Msg) -> serde_json::Value {
        let sender = if group && !m.from_me { self.display_name(&m.sender) } else { String::new() };
        serde_json::json!({ "id": m.id, "me": m.from_me, "text": self.render_text(m), "ts": m.ts, "sender": sender })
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

/// Text for a message, or a short label for the kinds this view doesn't draw.
fn describe(m: &wa::Message) -> Option<String> {
    // Disappearing, view-once and edited messages wrap the real one.
    let m = m.get_base_message();
    if let Some(t) = m.text_content() {
        if !t.trim().is_empty() {
            return Some(t.to_string());
        }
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
    LoggedOut,
    Disconnected,
    PairError(String),
    Message { chat: String, group: bool, push: String, msg: Msg },
    History { chats: Vec<Chat>, names: Vec<(String, String)>, links: Vec<(String, String)> },
    /// A saved contact: address, name, and its hidden id / phone number when given.
    Contact { jid: String, name: String, lid: Option<String>, pn: Option<String> },
    Groups(Vec<(String, String)>),
    Links(Vec<(String, String)>),
    ContactsSynced,
    CheckContacts,
    /// A message's sender seen under both a hidden id and a phone number.
    SeenAs(String, String),
}

fn history_from(hs: &wa::HistorySync) -> BotEv {
    let mut chats = Vec::new();
    let mut names: Vec<(String, String)> = Vec::new();
    for conv in &hs.conversations {
        let id = conv.id.clone();
        let group = id.ends_with("@g.us");
        let name = conv.name.clone().or_else(|| conv.display_name.clone()).unwrap_or_default();
        let mut chat = Chat { id: id.clone(), name, group, unread: conv.unread_count.unwrap_or(0), ..Default::default() };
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
            let Some(text) = describe(inner) else { continue };
            let ts = w.message_timestamp.unwrap_or(0) as i64;
            chat.messages.push(Msg { id: key.id.clone().unwrap_or_default(), from_me, sender, text, ts, mentions: mentions(inner) });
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
    BotEv::History { chats, names, links }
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
    sink(Update::Js(format!("window.zdNative && zdNative.{call}({arg})")));
}

async fn run(dir: PathBuf, name: String, sink: Sink, mut rx: UnboundedReceiver<Cmd>) {
    let _ = std::fs::create_dir_all(&dir);
    // The link keys and messages are for this person only.
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    let store_path = dir.join("chats.json");
    let db_path = dir.join("whatsapp.db");
    let mut store = Store::load(&store_path);
    let mut phone: Option<String> = None;
    let mut open: Option<String> = None;
    let mut status = serde_json::json!({ "state": "connecting" });
    let mut dirty_since: Option<Instant> = None;
    let mut next_note: u64 = 1;

    loop {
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
            .with_device_props(whatsapp_rust::wacore::store::DevicePropsOverride::new().with_os(name.clone()))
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
                let ev = describe(&ctx.message).map(|text| BotEv::Message {
                    chat: info.source.chat.to_string(),
                    group: info.source.is_group,
                    push: info.push_name.to_string(),
                    msg: Msg {
                        id: info.id.to_string(),
                        from_me: info.source.is_from_me,
                        sender: info.source.sender.to_string(),
                        text,
                        ts: info.timestamp.timestamp(),
                        mentions: mentions(&ctx.message),
                    },
                });
                if let Some(ev) = ev {
                    let _ = t5.send(ev);
                }
                async {}
            })
            .on_event_for(
                &[EventKind::HistorySync, EventKind::Disconnected, EventKind::PairError, EventKind::PairingCodeError, EventKind::ContactUpdate],
                move |event, _client| {
                    let ev = match &*event {
                        Event::HistorySync(h) => h.get().map(history_from),
                        Event::ContactUpdate(c) => {
                            let a = &c.action;
                            let name = a.full_name.clone().filter(|n| !n.trim().is_empty()).or_else(|| a.first_name.clone()).unwrap_or_default();
                            Some(BotEv::Contact { jid: c.jid.to_string(), name, lid: a.lid_jid.clone(), pn: a.pn_jid.clone() })
                        }
                        Event::Disconnected(_) => Some(BotEv::Disconnected),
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
        let mut handle = Some(bot.spawn());
        let mut restart = false;
        let mut wipe = false;
        let mut tick = tokio::time::interval(Duration::from_secs(2));
        // Names changed: redraw the list on the next tick (contacts arrive by the hundred).
        let mut refresh_names = false;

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
                            js(&sink, "status", status.clone());
                            js(&sink, "chats", store.list_json());
                            if let Some(o) = &open {
                                js(&sink, "messages", serde_json::json!({ "chat": o, "name": store.display_name(o), "messages": store.messages_json(o) }));
                            }
                        }
                        Cmd::Open(chat) => {
                            let chat = store.canonical(&chat);
                            if let Some(c) = store.chats.get_mut(&chat) {
                                c.unread = 0;
                            }
                            js(&sink, "messages", serde_json::json!({ "chat": chat, "name": store.display_name(&chat), "messages": store.messages_json(&chat) }));
                            open = Some(chat);
                            js(&sink, "chats", store.list_json());
                            sink(Update::Unread(store.unread_total()));
                            dirty_since.get_or_insert_with(Instant::now);
                        }
                        Cmd::Send { chat, text } => {
                            let text = text.trim().to_string();
                            if text.is_empty() { continue; }
                            let Ok(jid) = chat.parse::<Jid>() else { continue };
                            match client.send_message(jid, wa::Message::text(text.clone())).await {
                                Ok(sent) => {
                                    let msg = Msg { id: format!("{:?}", sent), from_me: true, sender: String::new(), text, ts: chrono_now(), mentions: Vec::new() };
                                    let group = chat.ends_with("@g.us");
                                    store.add(&chat, group, msg.clone(), false);
                                    js(&sink, "append", serde_json::json!({ "chat": chat, "message": store.msg_json(group, &msg) }));
                                    js(&sink, "chats", store.list_json());
                                    dirty_since.get_or_insert_with(Instant::now);
                                }
                                Err(e) => js(&sink, "sendFailed", serde_json::json!({ "chat": chat, "text": format!("Not sent: {e}") })),
                            }
                        }
                        Cmd::PairPhone(p) => {
                            let digits: String = p.chars().filter(|c| c.is_ascii_digit()).collect();
                            if digits.len() >= 7 {
                                phone = Some(digits);
                                restart = true;
                                break;
                            }
                        }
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
                        BotEv::Connected => {
                            status = serde_json::json!({ "state": "ready" });
                            phone = None;
                            js(&sink, "status", status.clone());
                            js(&sink, "chats", store.list_json());
                            sink(Update::NeedsLogin(false));
                            sink(Update::Unread(store.unread_total()));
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
                        BotEv::History { chats, names, links } => {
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
                                for m in c.messages {
                                    store.add(&id, c.group, m, false);
                                }
                                if let Some(e) = store.chats.get_mut(&id) { e.ts = e.ts.max(c.ts); }
                            }
                            store.merge_links();
                            let (c, tx, lids) = (client.clone(), side.clone(), store.unlinked_lids());
                            if !lids.is_empty() {
                                tokio::spawn(async move {
                                    let _ = tx.send(BotEv::Links(lookup_links(&c, lids).await));
                                });
                            }
                            js(&sink, "chats", store.list_json());
                            sink(Update::Unread(store.unread_total()));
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
                            if store.contacts.is_empty() && !store.contacts_synced {
                                // Linked before ZapDark read contact names: fetch the address book once.
                                let (c, tx) = (client.clone(), side.clone());
                                tokio::spawn(async move {
                                    let asked = c.resync_app_state([WAPatchName::CriticalUnblockLow], AppStateResyncMode::Snapshot);
                                    if let Ok(Ok(_)) = tokio::time::timeout(Duration::from_secs(120), asked).await {
                                        let _ = tx.send(BotEv::ContactsSynced);
                                    }
                                });
                            } else if !store.contacts.is_empty() && !store.contacts_synced {
                                store.contacts_synced = true;
                                dirty_since.get_or_insert_with(Instant::now);
                            }
                        }
                        BotEv::ContactsSynced => {
                            store.contacts_synced = true;
                            dirty_since.get_or_insert_with(Instant::now);
                        }
                        BotEv::Message { chat, group, push, msg } => {
                            let chat = store.canonical(&chat);
                            if !msg.from_me && !push.is_empty() {
                                store.names.insert(bare(&msg.sender), push.clone());
                            }
                            let viewing = open.as_deref() == Some(chat.as_str());
                            if store.add(&chat, group, msg.clone(), !viewing) {
                                js(&sink, "append", serde_json::json!({ "chat": chat, "message": store.msg_json(group, &msg) }));
                                js(&sink, "chats", store.list_json());
                                sink(Update::Unread(store.unread_total()));
                                if !msg.from_me {
                                    let title = store.display_name(&chat);
                                    let body = if group && !push.is_empty() { format!("{push}: {}", msg.text) } else { msg.text.clone() };
                                    let nid = next_note;
                                    next_note += 1;
                                    js(&sink, "note", serde_json::json!([nid, chat]));
                                    sink(Update::Notify { nid, title, body });
                                }
                                dirty_since.get_or_insert_with(Instant::now);
                            }
                        }
                    }
                }
                _ = tick.tick() => {
                    if refresh_names {
                        refresh_names = false;
                        js(&sink, "chats", store.list_json());
                        if let Some(o) = &open {
                            let o = store.canonical(o);
                            js(&sink, "messages", serde_json::json!({ "chat": o, "name": store.display_name(&o), "messages": store.messages_json(&o) }));
                            open = Some(o);
                        }
                    }
                    if dirty_since.map(|t| t.elapsed() > Duration::from_secs(2)).unwrap_or(false) {
                        store.save(&store_path);
                        dirty_since = None;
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
    use super::*;

    fn msg(id: &str, ts: i64) -> Msg {
        Msg { id: id.into(), from_me: false, sender: String::new(), text: "hi".into(), ts, mentions: Vec::new() }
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
}
