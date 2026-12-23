// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 DarkHub contributors
//! Settings and accounts, saved as JSON in the user's config folder.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const APP_NAME: &str = "DarkHub";
pub const APP_ID: &str = "darkhub";
pub const MAX_ACCOUNTS: usize = 9;

/// Browser identities WhatsApp sees. "Default" is Chrome on Windows (like ZapZap).
/// "Safari (Mac)" keeps the browser engine's own identity.
pub const USER_AGENTS: &[(&str, &str)] = &[
    ("Default", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/142.0.0.0 Safari/537.36"),
    ("Windows Edge", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/142.0.0.0 Safari/537.36 Edg/142.0.0.0"),
    ("Linux Chrome", "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/142.0.0.0 Safari/537.36"),
    ("Mac Chrome", "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/142.0.0.0 Safari/537.36"),
    ("Safari (Mac)", ""),
];

/// What the page's JavaScript sees for a browser identity (null keeps the engine's own).
pub fn identity_json(name: &str) -> serde_json::Value {
    let name = if USER_AGENTS.iter().any(|(n, _)| *n == name) { name } else { "Default" };
    let (platform, ua_platform) = match name {
        "Linux Chrome" => ("Linux x86_64", "Linux"),
        "Mac Chrome" => ("MacIntel", "macOS"),
        "Safari (Mac)" => return serde_json::Value::Null,
        _ => ("Win32", "Windows"),
    };
    let mut brands = vec![
        serde_json::json!({"brand": "Chromium", "version": "142"}),
        serde_json::json!({"brand": "Not_A Brand", "version": "99"}),
    ];
    brands.push(if name == "Windows Edge" {
        serde_json::json!({"brand": "Microsoft Edge", "version": "142"})
    } else {
        serde_json::json!({"brand": "Google Chrome", "version": "142"})
    });
    serde_json::json!({ "vendor": "Google Inc.", "platform": platform, "uaPlatform": ua_platform, "brands": brands, "version": "142.0.0.0" })
}


#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Account {
    pub id: u32,
    pub name: String,
    pub color: usize,
    pub enabled: bool,
    pub notifications: bool,
    pub user_agent: String,
    /// "inherit" uses only the global custom files; "extend" adds this account's own.
    pub custom_mode: String,
    /// Which messaging service (an id from SERVICES, "whatsapp" by default).
    pub service: String,
    /// Linux: which browser engine draws a web account's page in the window. "" (automatic:
    /// Chromium for Teams, so calls work), "webkit" (the system's engine, lighter, no calls) or
    /// "chromium".
    pub engine: String,
    /// Notification sound (a desktop sound name); "" uses the default, "none" is silent.
    pub sound: String,
}

impl Default for Account {
    fn default() -> Self {
        Self {
            id: 1,
            name: "Personal".into(),
            color: 0,
            enabled: true,
            notifications: true,
            user_agent: "Default".into(),
            custom_mode: "inherit".into(),
            service: "whatsapp".into(),
            engine: String::new(),
            sound: String::new(),
        }
    }
}

/// Microsoft's current Teams address (teams.microsoft.com forwards here; personal accounts move on to teams.live.com).
pub const TEAMS_URL: &str = "https://teams.cloud.microsoft/";

/// One messaging service the app can hold as an account.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub struct Service {
    pub id: &'static str,
    pub label: &'static str,
    pub url: &'static str,
    /// Short mark drawn on the account picture (empty for WhatsApp, the default).
    pub mark: &'static str,
    pub color: &'static str,
    pub blurb: &'static str,
    pub placeholder: &'static str,
    /// Button on the add page, and the "start over" item in the menu.
    pub add_verb: &'static str,
    pub reset_label: &'static str,
    /// Sign-in pages allowed to open as a small pop-up (everything else opens in the browser).
    pub sign_in: &'static [&'static str],
    /// Shows the account needs logging in: a regex on host+path+hash, and/or a CSS selector.
    pub login_re: &'static str,
    pub login_sel: &'static str,
    pub steps: &'static [(&'static str, &'static str)],
}

const MS: &[&str] = &[
    "https://login.microsoftonline.com", "https://login.live.com", "https://login.microsoft.com", "https://login.cloud.microsoft",
    "https://account.live.com", "https://teams.cloud.microsoft", "https://teams.microsoft.com", "https://teams.live.com",
];
const GOOGLE: &[&str] = &["https://accounts.google.com"];

pub const SERVICES: &[Service] = &[
    Service {
        id: "whatsapp", label: "WhatsApp", url: "https://web.whatsapp.com/", mark: "", color: "#1f8f5f",
        blurb: "Personal or WhatsApp Business. Link with your phone.", placeholder: "Personal",
        add_verb: "Add and link", reset_label: "Log out and link again", sign_in: &[], login_re: "", login_sel: "",
        steps: &[
            ("Open WhatsApp on your phone", " and go to Settings → Linked devices → Link a device."),
            ("Scan the code", " shown here. No camera? Choose “Log in with phone number” and type the 8-letter code on your phone."),
            ("Keep “Stay logged in” ticked.", " Your phone doesn't need to stay online afterwards."),
        ],
    },
    Service {
        id: "whatsapp-native", label: "WhatsApp (native)", url: "", mark: "N", color: "#00a884",
        blurb: "No browser: WhatsApp's own connection, right in this window. Light and fast. On Windows and macOS its chats open in the Inbox.", placeholder: "WhatsApp",
        add_verb: "Add and link", reset_label: "Log out and link again", sign_in: &[], login_re: "", login_sel: "",
        steps: &[
            ("Open WhatsApp on your phone", " and go to Settings → Linked devices → Link a device."),
            ("Scan the code", " shown here. No camera? Click “Link with phone number instead” and type the 8-character code on your phone."),
            ("Done.", " Text chats appear here; your phone doesn't need to stay online."),
        ],
    },
    Service {
        id: "telegram", label: "Telegram", url: "https://web.telegram.org/k/", mark: "Tg", color: "#2aabee",
        blurb: "Chats, groups and channels. Link with your phone.", placeholder: "Telegram",
        add_verb: "Add and link", reset_label: "Log out and link again", sign_in: &["https://oauth.telegram.org"],
        login_re: "", login_sel: "#auth-pages, .auth-pages, .page-sign, .page-signQR",
        steps: &[
            ("Open Telegram on your phone", " and go to Settings → Devices → Link Desktop Device (or Add Device)."),
            ("Scan the code", " shown here, or choose “Log in by phone number” and type the code Telegram sends you."),
            ("Done.", " Enter your cloud password too if you set one."),
        ],
    },
    Service {
        id: "messages", label: "Google Messages", url: "https://messages.google.com/web/", mark: "M", color: "#1a73e8",
        blurb: "Your Android phone's text messages (SMS and RCS).", placeholder: "Texts",
        add_verb: "Add and pair", reset_label: "Unpair and start over", sign_in: &["https://accounts.google.com", "https://messages.google.com"],
        login_re: r"accounts\.google\.com|messages\.google\.com/web/(authentication|welcome)", login_sel: "",
        steps: &[
            ("Open Google Messages on your Android phone", " and tap your profile picture → Device pairing."),
            ("Tap “QR code scanner”", " and scan the code shown here (or pair with your Google account if offered)."),
            ("Keep “Remember this computer” on.", " Your phone needs to stay online for messages to arrive."),
        ],
    },
    Service {
        id: "teams", label: "Microsoft Teams", url: TEAMS_URL, mark: "T", color: "#5b5fc7",
        blurb: "Chats and meetings for work, school or a personal Microsoft account.", placeholder: "Work Teams",
        add_verb: "Add and sign in", reset_label: "Sign out and start over", sign_in: MS,
        login_re: r"(^|\.)login\.|microsoftonline|login\.live\.com", login_sel: "",
        steps: &[
            ("Sign in", " with your Microsoft email, then your password or the Authenticator app."),
            ("Pick your organisation", " if you belong to more than one."),
            ("Done.", " Notifications and unread counts show up in the left bar."),
        ],
    },
    Service {
        id: "slack", label: "Slack", url: "https://app.slack.com/client", mark: "Sl", color: "#611f69",
        blurb: "Workspaces, channels and direct messages.", placeholder: "Work Slack",
        add_verb: "Add and sign in", reset_label: "Sign out and start over",
        sign_in: &["https://slack.com", "https://app.slack.com", "https://accounts.google.com", "https://appleid.apple.com", "https://login.microsoftonline.com"],
        login_re: r"(^|\.)slack\.com/(signin|ssb/signin|workspace-signin|get-started|checkcookie)", login_sel: "",
        steps: &[
            ("Type your work email", " or your workspace's address (name.slack.com)."),
            ("Enter the code", " Slack emails you, or sign in with Google, Apple or your company's login."),
            ("Pick a workspace.", " Add another Slack account for each extra workspace."),
        ],
    },
    Service {
        id: "discord", label: "Discord", url: "https://discord.com/app", mark: "D", color: "#5865f2",
        blurb: "Servers, voice channels and direct messages.", placeholder: "Discord",
        add_verb: "Add and sign in", reset_label: "Sign out and start over", sign_in: &["https://discord.com/oauth2"],
        login_re: r"discord\.com/(login|register)", login_sel: "",
        steps: &[
            ("Sign in", " with your email or phone and password."),
            ("Or scan the code", " with the Discord app on your phone: You → Scan QR Code."),
            ("Done.", " Voice calls use the microphone permission from Settings."),
        ],
    },
    Service {
        id: "messenger", label: "Facebook Messenger", url: "https://www.messenger.com/", mark: "Me", color: "#0866ff",
        blurb: "Chats with your Facebook friends.", placeholder: "Messenger",
        add_verb: "Add and sign in", reset_label: "Sign out and start over", sign_in: &["https://www.facebook.com", "https://m.facebook.com"],
        login_re: r"(messenger|facebook)\.com/(login|checkpoint)", login_sel: "#login_form, form[action*='login'] input[name='email']",
        steps: &[
            ("Sign in", " with your Facebook email or phone and password."),
            ("Approve the login", " on your phone if Facebook asks."),
            ("Done.", " Keep “Stay signed in” on so you don't have to do this again."),
        ],
    },
    Service {
        id: "instagram", label: "Instagram", url: "https://www.instagram.com/direct/inbox/", mark: "Ig", color: "#d6249f",
        blurb: "Your Instagram direct messages.", placeholder: "Instagram",
        add_verb: "Add and sign in", reset_label: "Sign out and start over", sign_in: &["https://www.facebook.com"],
        login_re: r"instagram\.com/accounts/(login|onetap)|instagram\.com/challenge", login_sel: "input[name='username'][aria-label]",
        steps: &[
            ("Sign in", " with your username, phone or email and password."),
            ("Approve the login", " on your phone if Instagram asks."),
            ("Done.", " Your messages open straight away."),
        ],
    },
    Service {
        id: "googlechat", label: "Google Chat", url: "https://chat.google.com/", mark: "GC", color: "#00ac47",
        blurb: "Chats and spaces with your Google or Workspace account.", placeholder: "Google Chat",
        add_verb: "Add and sign in", reset_label: "Sign out and start over", sign_in: GOOGLE,
        login_re: r"accounts\.google\.com|workspace\.google\.com/products/chat", login_sel: "",
        steps: &[
            ("Sign in", " with your Google or Google Workspace account."),
            ("Confirm", " on your phone if Google asks."),
            ("Done.", " Spaces and direct messages show up straight away."),
        ],
    },
    Service {
        id: "element", label: "Element (Matrix)", url: "https://app.element.io/", mark: "E", color: "#0dbd8b",
        blurb: "Open, encrypted Matrix chats on any server.", placeholder: "Matrix",
        add_verb: "Add and sign in", reset_label: "Sign out and start over", sign_in: &[],
        login_re: r"#/(login|welcome|register)", login_sel: "",
        steps: &[
            ("Sign in", " with your Matrix username and password (change the server if yours isn't matrix.org)."),
            ("Verify this device", " from another logged-in device or with your security key."),
            ("Done.", " Your encrypted chats appear once verified."),
        ],
    },
];

/// The service with this id; WhatsApp for anything unknown.
pub fn service(id: &str) -> &'static Service {
    SERVICES.iter().find(|s| s.id == id).unwrap_or(&SERVICES[0])
}

/// The service list for the settings page.
#[cfg(target_os = "linux")]
pub fn services_json() -> serde_json::Value {
    serde_json::Value::Array(
        SERVICES
            .iter()
            .map(|s| {
                serde_json::json!({
                    "id": s.id, "label": s.label, "mark": s.mark, "color": s.color, "blurb": s.blurb,
                    "placeholder": s.placeholder, "add_verb": s.add_verb, "reset_label": s.reset_label,
                    "steps": s.steps.iter().map(|(a, b)| [a, b]).collect::<Vec<_>>(),
                })
            })
            .collect(),
    )
}

pub const NATIVE_SERVICE: &str = "whatsapp-native";

impl Account {
    pub fn is_native(&self) -> bool {
        self.svc().id == NATIVE_SERVICE
    }
    pub fn svc(&self) -> &'static Service {
        service(&self.service)
    }
    pub fn is_whatsapp(&self) -> bool {
        self.svc().id == "whatsapp"
    }
    pub fn home_url(&self) -> &'static str {
        self.svc().url
    }
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn service_label(&self) -> &'static str {
        self.svc().label
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ThemeChoice {
    Amoled,
    AmoledGlass,
    Midnight,
    LiquidGlass,
    Dark,
    Light,
    Automatic,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum CloseBehavior {
    Background,
    Quit,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum DownloadBehavior {
    Ask,
    SaveToFolder,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub accounts: Vec<Account>,
    pub selected: u32,
    // Appearance
    pub theme: ThemeChoice,
    pub accent: usize,
    pub darken_whatsapp: bool,
    /// Chat background wallpaper (native WhatsApp): "", "doodles", "midnight", "forest", "ocean", "ember", or "custom".
    pub wallpaper: String,
    /// Darkening overlay over the chat wallpaper (0.0 to 0.85) so messages stay easy to read.
    pub wallpaper_dim: f32,
    pub account_sidebar: bool,
    /// Unified chat (like Beeper): every account's chats in one list beside the open chat.
    pub unified: bool,
    /// Favourite chats (like Beeper): "account|chat", in the order they were added. Shown on top of
    /// the inbox and under their own filter.
    pub favorites: Vec<String>,
    pub scale: f32,
    pub tray_icon: bool,
    pub tray_unread_badge: bool,
    // Notifications
    pub notifications: bool,
    pub notify_name: bool,
    pub notify_preview: bool,
    pub notify_sound: bool,
    /// Sounds in an open chat: a short one when your message goes out, a soft one when one arrives.
    pub chat_sounds: bool,
    /// Do not disturb: no notifications between `dnd_from` and `dnd_to` (local time, "HH:MM").
    /// App lock: a PIN (stored only as a salted SHA-256), when to ask for it.
    pub lock_hash: String,
    pub lock_salt: String,
    pub lock_on_start: bool,
    /// Lock after this many minutes away from the window (0: never).
    pub lock_idle: u32,
    /// "comfortable" or "compact" chat lists and bubbles.
    pub density: String,
    pub dnd: bool,
    pub dnd_from: String,
    pub dnd_to: String,
    // Network and privacy
    pub proxy_enabled: bool,
    pub proxy_type: String,
    pub proxy_host: String,
    pub proxy_port: String,
    pub proxy_user: String,
    pub proxy_password: String,
    pub webrtc_protection: bool,
    // Downloads and spelling
    pub download_behavior: DownloadBehavior,
    pub download_dir: String,
    pub open_pdfs: bool,
    pub open_images: bool,
    pub spellcheck: bool,
    pub spell_languages: Vec<String>,
    // Permissions
    pub allow_microphone: bool,
    pub allow_camera: bool,
    pub allow_location: bool,
    pub allow_screen: bool,
    pub allow_clipboard: bool,
    // System and startup
    pub autostart: bool,
    pub start_hidden: bool,
    pub open_on_start: bool,
    /// Name shown on the phone under Linked devices.
    pub device_name: String,
    pub window_width: f64,
    pub window_height: f64,
    pub window_maximized: bool,
    /// Size of the account bar and its buttons (1.0 = normal).
    pub bar_size: f64,
    pub close_behavior: CloseBehavior,
    pub confirm_quit: bool,
    // Performance
    pub hardware_acceleration: bool,
    // Advanced customizations
    pub custom_css: bool,
    pub custom_js: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            accounts: vec![Account::default()],
            selected: 1,
            theme: ThemeChoice::Midnight,
            accent: 0,
            darken_whatsapp: true,
            wallpaper: String::new(),
            wallpaper_dim: 0.35,
            account_sidebar: true,
            unified: false,
            favorites: Vec::new(),
            scale: 1.0,
            tray_icon: true,
            tray_unread_badge: true,
            notifications: true,
            notify_name: true,
            notify_preview: true,
            notify_sound: true,
            chat_sounds: true,
            lock_hash: String::new(),
            lock_salt: String::new(),
            lock_on_start: false,
            lock_idle: 0,
            density: "comfortable".into(),
            dnd: false,
            dnd_from: "22:00".into(),
            dnd_to: "07:00".into(),
            proxy_enabled: false,
            proxy_type: "HTTP".into(),
            proxy_host: String::new(),
            proxy_port: String::new(),
            proxy_user: String::new(),
            proxy_password: String::new(),
            webrtc_protection: false,
            download_behavior: DownloadBehavior::SaveToFolder,
            download_dir: String::new(),
            open_pdfs: false,
            open_images: false,
            spellcheck: true,
            spell_languages: vec!["en_US".into()],
            allow_microphone: true,
            allow_camera: true,
            allow_location: false,
            allow_screen: true,
            allow_clipboard: true,
            autostart: false,
            start_hidden: false,
            open_on_start: true,
            device_name: APP_NAME.into(),
            window_width: 1280.0,
            window_height: 820.0,
            window_maximized: false,
            bar_size: 1.2,
            close_behavior: CloseBehavior::Background,
            confirm_quit: true,
            hardware_acceleration: true,
            custom_css: true,
            custom_js: false,
        }
    }
}

/// DarkHub was called ZapDark: on the first start its settings, accounts, logins and chats move over
/// (each folder is renamed, so nothing is copied or lost). Skipped while ZapDark itself is running.
pub fn migrate_from_old_name() {
    let (Some(new), Some(old)) = (dirs(), directories::ProjectDirs::from("", "", "zapdark")) else { return };
    let old_running = std::fs::read_to_string(old.data_dir().join("main.pid"))
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .map(|pid| pid != std::process::id() && pid_alive(pid))
        .unwrap_or(false);
    if old_running {
        return;
    }
    let mut moved = false;
    for (from, to) in [(old.config_dir(), new.config_dir()), (old.data_dir(), new.data_dir()), (old.cache_dir(), new.cache_dir())] {
        if from.exists() && !to.exists() && from != to {
            if let Some(parent) = to.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            moved |= std::fs::rename(from, to).is_ok();
        }
    }
    if !moved {
        return;
    }
    // The name the phone shows for newly linked devices, unless it was changed by hand.
    let mut s = Settings::load();
    if s.device_name == "ZapDark" {
        s.device_name = APP_NAME.into();
        s.save();
    }
    // Start-with-the-system now starts DarkHub.
    if let Some(auto) = directories::BaseDirs::new().map(|b| b.config_dir().join("autostart").join("zapdark.desktop"))
        && auto.exists()
    {
        let _ = std::fs::remove_file(auto);
        apply_autostart(s.autostart, s.start_hidden);
    }
}

fn dirs() -> Option<directories::ProjectDirs> {
    directories::ProjectDirs::from("", "", APP_ID)
}

pub fn config_dir() -> PathBuf {
    dirs()
        .map(|d| d.config_dir().to_path_buf())
        .unwrap_or_else(|| std::env::temp_dir().join(APP_ID))
}

pub fn data_dir() -> PathBuf {
    dirs()
        .map(|d| d.data_dir().to_path_buf())
        .unwrap_or_else(|| std::env::temp_dir().join(APP_ID))
}

pub fn account_dir(id: u32) -> PathBuf {
    data_dir().join("accounts").join(id.to_string())
}

fn free_id(highest: u32, taken: impl Fn(u32) -> bool) -> u32 {
    (highest + 1..).find(|id| !taken(*id)).unwrap_or(highest + 1)
}

/// Marks a removed account's folder, so its files still go if DarkHub closes before they're deleted.
pub fn mark_removed(id: u32) {
    let _ = std::fs::write(account_dir(id).join(REMOVED), b"");
}

const REMOVED: &str = ".removed";

/// Finishes deletions an earlier run didn't get to (never a folder an account still uses).
pub fn finish_removals(settings: &Settings) {
    let Ok(rd) = std::fs::read_dir(data_dir().join("accounts")) else { return };
    for e in rd.flatten() {
        let id = e.file_name().to_str().and_then(|n| n.parse::<u32>().ok());
        if let Some(id) = id
            && settings.account(id).is_none()
            && e.path().join(REMOVED).is_file()
        {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Writes a file only the person can read (Windows keeps the profile folder private already).
pub fn write_private(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.create(true).write(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(path)?;
    // A file that was there before keeps its old permissions otherwise.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    f.write_all(data)
}

/// Custom CSS/JS folder: `kind` is "css" or "js"; `account` None means global.
pub fn custom_dir(kind: &str, account: Option<u32>) -> PathBuf {
    let base = config_dir().join("custom");
    match account {
        None => base.join("global").join(kind),
        Some(id) => base.join(format!("account-{id}")).join(kind),
    }
}

pub fn default_download_dir() -> PathBuf {
    directories::UserDirs::new()
        .and_then(|u| u.download_dir().map(|p| p.to_path_buf()))
        .unwrap_or_else(std::env::temp_dir)
}

impl Settings {
    fn path() -> PathBuf {
        config_dir().join("settings.json")
    }

    pub fn load() -> Self {
        let Ok(text) = std::fs::read_to_string(Self::path()) else { return Self::default() };
        serde_json::from_str::<Settings>(&text).unwrap_or_else(|_| {
            // A damaged file is kept aside, so the next save doesn't wipe the accounts in it for good.
            let _ = std::fs::copy(Self::path(), Self::path().with_extension("json.damaged"));
            Self::default()
        })
    }

    /// The saved settings, or None when there are none or they can't be read (never the defaults:
    /// for changing one thing without touching the rest).
    #[cfg(any(not(target_os = "linux"), inbox_check))]
    pub fn load_saved() -> Option<Self> {
        std::fs::read_to_string(Self::path()).ok().and_then(|s| serde_json::from_str::<Settings>(&s).ok())
    }

    pub fn save(&self) {
        let path = Self::path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let tmp = path.with_extension("json.tmp");
            // Only the person can read it: it may hold a proxy's password.
            if write_private(&tmp, text.as_bytes()).is_ok() {
                let _ = std::fs::rename(tmp, path);
            }
        }
    }

    pub fn account(&self, id: u32) -> Option<&Account> {
        self.accounts.iter().find(|a| a.id == id)
    }

    /// A number no account has, nor one just removed whose files are still going: a new account
    /// must never land in a folder that's about to be deleted.
    pub fn next_account_id(&self) -> u32 {
        free_id(self.accounts.iter().map(|a| a.id).max().unwrap_or(0), |id| account_dir(id).exists())
    }

    pub fn download_folder(&self) -> PathBuf {
        if self.download_dir.trim().is_empty() {
            default_download_dir()
        } else {
            PathBuf::from(self.download_dir.trim())
        }
    }

    pub fn user_agent_for(&self, account: &Account) -> String {
        USER_AGENTS
            .iter()
            .find(|(n, _)| *n == account.user_agent)
            .unwrap_or(&USER_AGENTS[0])
            .1
            .to_string()
    }
}

/// Live state an account's WhatsApp window reports back to the main window.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AccountStatus {
    #[serde(default)]
    pub needs_login: bool,
    pub unread: u32,
    pub title: String,
    pub pid: u32,
    pub updated: u64,
}

impl AccountStatus {
    pub fn path(id: u32) -> PathBuf {
        account_dir(id).join("status.json")
    }
    #[cfg(any(not(target_os = "linux"), inbox_check))]
    pub fn load(id: u32) -> Option<Self> {
        std::fs::read_to_string(Self::path(id))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
    }
    pub fn save(&self, id: u32) {
        let _ = std::fs::create_dir_all(account_dir(id));
        if let Ok(t) = serde_json::to_string(self) {
            let _ = std::fs::write(Self::path(id), t);
        }
    }
}

/// Commands the main window sends to an open WhatsApp window ("show", "reload", "open <url>").
pub fn command_path(id: u32) -> PathBuf {
    account_dir(id).join("command")
}

pub fn send_command(id: u32, cmd: &str) {
    let _ = std::fs::create_dir_all(account_dir(id));
    let _ = std::fs::write(command_path(id), cmd);
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Lists the custom files (sorted) in a folder with the given extension.
pub fn list_custom(kind: &str, account: Option<u32>) -> Vec<PathBuf> {
    let dir = custom_dir(kind, account);
    let mut out: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().and_then(|e| e.to_str()) == Some(kind))
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

/// Writes (or removes) the desktop autostart entry.
pub fn apply_autostart(enabled: bool, hidden: bool) {
    let Some(base) = directories::BaseDirs::new() else { return };
    let dir = base.config_dir().join("autostart");
    let file = dir.join(format!("{APP_ID}.desktop"));
    if enabled {
        let exe = program_path();
        let args = if hidden { " --hidden" } else { "" };
        let icon = crate::appicon::file();
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName={APP_NAME}\nComment=WhatsApp Web, darker\nExec=\"{exe}\"{args}\nIcon={icon}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
        );
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(file, entry);
    } else {
        let _ = std::fs::remove_file(file);
    }
}

#[cfg(target_os = "linux")]
impl Account {
    /// Whether this account's page uses Chromium (Linux): automatically for Teams, so calls work.
    pub fn uses_chromium(&self) -> bool {
        if self.is_native() {
            return false;
        }
        match self.engine.as_str() {
            "chromium" | "chrome" => true,
            "webkit" => false,
            _ => self.svc().id == "teams",
        }
    }
}

/// The stored form of an app-lock PIN.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn pin_hash(salt: &str, pin: &str) -> String {
    use sha2::Digest;
    let d = sha2::Sha256::digest(format!("darkhub-lock:{salt}:{pin}").as_bytes());
    d.iter().map(|b| format!("{b:02x}")).collect()
}

/// Random hex for a PIN's salt.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn new_salt() -> String {
    let mut buf = [0u8; 16];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        use std::io::Read;
        let _ = f.read_exact(&mut buf);
    } else {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        buf.copy_from_slice(&t.to_le_bytes());
    }
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

impl Settings {
    /// Whether "Do not disturb" holds notifications back right now.
    pub fn quiet_now(&self) -> bool {
        use chrono::Timelike;
        let now = chrono::Local::now();
        quiet_at(self.dnd, &self.dnd_from, &self.dnd_to, now.hour() * 60 + now.minute())
    }
}

fn minutes(hhmm: &str) -> Option<u32> {
    let (h, m) = hhmm.trim().split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// Quiet hours may run past midnight (22:00 → 07:00).
fn quiet_at(on: bool, from: &str, to: &str, now: u32) -> bool {
    let (Some(a), Some(b)) = (minutes(from), minutes(to)) else { return false };
    on && if a <= b { (a..b).contains(&now) } else { now >= a || now < b }
}

#[cfg(test)]
mod tests {
    #[test]
    fn new_accounts_never_reuse_a_folder() {
        use super::free_id;
        assert_eq!(free_id(0, |_| false), 1);
        assert_eq!(free_id(2, |id| id == 3 || id == 4), 5);
    }

    #[test]
    fn quiet_hours() {
        use super::quiet_at;
        assert!(quiet_at(true, "22:00", "07:00", 23 * 60));
        assert!(quiet_at(true, "22:00", "07:00", 6 * 60 + 59));
        assert!(!quiet_at(true, "22:00", "07:00", 7 * 60));
        assert!(!quiet_at(true, "22:00", "07:00", 12 * 60));
        assert!(quiet_at(true, "09:00", "17:00", 12 * 60));
        assert!(!quiet_at(false, "09:00", "17:00", 12 * 60));
        assert!(!quiet_at(true, "bad", "17:00", 12 * 60));
    }
}

pub fn open_external(target: &str) {
    #[cfg(target_os = "linux")]
    let cmd = "xdg-open";
    #[cfg(target_os = "macos")]
    let cmd = "open";
    #[cfg(target_os = "windows")]
    let cmd = "explorer";
    if let Ok(mut child) = std::process::Command::new(cmd).arg(target).spawn() {
        // Waited for, so finished openers don't pile up as dead processes.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

// ---------- the main window and the settings window talk through small files ----------

fn pid_alive(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        pid != 0 && std::path::Path::new(&format!("/proc/{pid}")).exists()
    }
    #[cfg(not(target_os = "linux"))]
    {
        pid != 0
    }
}

fn pid_file(name: &str) -> PathBuf {
    data_dir().join(format!("{name}.pid"))
}

/// Whether the main window (or the settings window: name "settings") is running.
pub fn instance_running(name: &str) -> bool {
    std::fs::read_to_string(pid_file(name))
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .map(|pid| pid != std::process::id() && pid_alive(pid))
        .unwrap_or(false)
}

pub fn claim_instance(name: &str) {
    let _ = std::fs::create_dir_all(data_dir());
    let _ = std::fs::write(pid_file(name), std::process::id().to_string());
}

/// A window that says every few seconds that it's running (the Inbox): unlike a process id, this
/// can't go stale when the computer shut down or the window crashed.
#[cfg(any(not(target_os = "linux"), inbox_check))]
pub fn heartbeat(name: &str) {
    let _ = std::fs::create_dir_all(data_dir());
    let _ = std::fs::write(data_dir().join(format!("{name}.alive")), now_secs().to_string());
}

#[cfg(any(not(target_os = "linux"), inbox_check))]
pub fn heartbeat_fresh(name: &str) -> bool {
    std::fs::read_to_string(data_dir().join(format!("{name}.alive")))
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .is_some_and(|t| now_secs().saturating_sub(t) <= 6)
}

#[cfg(any(not(target_os = "linux"), inbox_check))]
pub fn heartbeat_stop(name: &str) {
    let _ = std::fs::remove_file(data_dir().join(format!("{name}.alive")));
}

pub fn release_instance(name: &str) {
    let _ = std::fs::remove_file(pid_file(name));
}

pub fn instance_command_path(name: &str) -> PathBuf {
    data_dir().join(format!("{name}-command"))
}

pub fn send_instance(name: &str, cmd: &str) {
    let _ = std::fs::create_dir_all(data_dir());
    let _ = std::fs::write(instance_command_path(name), cmd);
}

pub fn take_instance_command(name: &str) -> Option<String> {
    let p = instance_command_path(name);
    let c = std::fs::read_to_string(&p).ok()?;
    let _ = std::fs::remove_file(p);
    Some(c.trim().to_string())
}

/// The saved custom chat wallpaper image, when the user chose a picture.
pub fn wallpaper_path() -> PathBuf {
    data_dir().join("wallpaper.jpg")
}

/// The custom chat wallpaper as a data URL for the chat page, or empty when none is saved.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn wallpaper_data_url() -> String {
    let path = wallpaper_path();
    let Ok(meta) = std::fs::metadata(&path) else { return String::new() };
    if meta.len() == 0 || meta.len() > 10 * 1024 * 1024 {
        return String::new();
    }
    let Ok(bytes) = std::fs::read(&path) else { return String::new() };
    if bytes.is_empty() {
        return String::new();
    }
    use base64::Engine;
    format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes))
}

/// The program to start again later: the AppImage file itself when running as one
/// (the running copy lives in a temporary mount that disappears on exit).
pub fn program_path() -> String {
    if let Ok(appimage) = std::env::var("APPIMAGE")
        && !appimage.is_empty() {
            return appimage;
        }
    std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| APP_ID.into())
}
