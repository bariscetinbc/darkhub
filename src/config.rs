// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 ZapDark contributors
//! Settings and accounts, saved as JSON in the user's config folder.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const APP_NAME: &str = "ZapDark";
pub const APP_ID: &str = "zapdark";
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
        }
    }
}

pub const TEAMS_URL: &str = "https://teams.microsoft.com/v2/";

/// One messaging service the app can hold as an account.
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

const MS: &[&str] = &["https://login.microsoftonline.com", "https://login.live.com", "https://login.microsoft.com", "https://account.live.com"];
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
        blurb: "No browser: ZapFast's own WhatsApp connection, in its own fast window.", placeholder: "WhatsApp",
        add_verb: "Add and open", reset_label: "Open ZapFast", sign_in: &[], login_re: "", login_sel: "",
        steps: &[
            ("A ZapFast window opens", " with a QR code. It holds all your native WhatsApp numbers."),
            ("On your phone open WhatsApp", " → Settings → Linked devices → Link a device, and scan it. Or click “Link with phone number” and type the 8-character code on your phone."),
            ("Done.", " Chats are kept encrypted on this computer and your phone doesn't need to stay online."),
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

/// The native WhatsApp engine (ZapFast, MIT licence): `ZAPDARK_ZAPFAST`, a copy shipped next to
/// this program, or one installed on the system.
pub fn native_engine_path() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("ZAPDARK_ZAPFAST") {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Some(p);
        }
    }
    let name = if cfg!(windows) { "zapfast.exe" } else { "zapfast" };
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_path_buf())) {
        let p = dir.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths).map(|d| d.join(name)).find(|p| p.is_file())
    })
}

/// Starts ZapFast, or brings its window forward when it is already running.
pub fn launch_native() -> Result<(), String> {
    let exe = native_engine_path().ok_or_else(|| "The native WhatsApp engine (ZapFast) isn't installed.".to_string())?;
    let mut cmd = std::process::Command::new(exe);
    // Inside the AppImage the browser engine's settings don't apply to ZapFast.
    for k in ["LD_LIBRARY_PATH", "GIO_MODULE_DIR", "GTK_THEME", "GDK_BACKEND", "GTK_PATH", "GTK_EXE_PREFIX", "GTK_DATA_PREFIX", "GTK_IM_MODULE_FILE", "GDK_PIXBUF_MODULE_FILE", "GSETTINGS_SCHEMA_DIR", "GI_TYPELIB_PATH", "GST_PLUGIN_SYSTEM_PATH_1_0", "GST_PLUGIN_PATH_1_0", "GST_PLUGIN_SCANNER_1_0", "GST_REGISTRY_1_0"] {
        cmd.env_remove(k);
    }
    if let Some(home) = directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf()) {
        cmd.current_dir(home);
    }
    cmd.spawn().map(|_| ()).map_err(|e| format!("Couldn't start ZapFast: {e}"))
}

/// ZapFast's settings folder (where its themes live).
pub fn native_config_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("me", "paolino", "zapfast").map(|d| d.config_dir().to_path_buf())
}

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
    pub fn service_label(&self) -> &'static str {
        self.svc().label
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ThemeChoice {
    Amoled,
    Midnight,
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
    pub account_sidebar: bool,
    pub scale: f32,
    pub tray_icon: bool,
    pub tray_unread_badge: bool,
    // Notifications
    pub notifications: bool,
    pub notify_photo: bool,
    pub notify_name: bool,
    pub notify_preview: bool,
    pub notify_sound: bool,
    pub support_reminders: bool,
    // Network and privacy
    pub proxy_enabled: bool,
    pub proxy_type: String,
    pub proxy_host: String,
    pub proxy_port: String,
    pub proxy_user: String,
    pub proxy_password: String,
    pub webrtc_protection: bool,
    // Language and downloads
    pub language: String,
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
    pub system_dialogs: bool,
    // Performance
    pub hardware_acceleration: bool,
    pub persistent_cookies: bool,
    pub cache_mib: u32,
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
            account_sidebar: true,
            scale: 1.0,
            tray_icon: true,
            tray_unread_badge: true,
            notifications: true,
            notify_photo: true,
            notify_name: true,
            notify_preview: true,
            notify_sound: true,
            support_reminders: false,
            proxy_enabled: false,
            proxy_type: "HTTP".into(),
            proxy_host: String::new(),
            proxy_port: String::new(),
            proxy_user: String::new(),
            proxy_password: String::new(),
            webrtc_protection: false,
            language: "System".into(),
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
            system_dialogs: true,
            hardware_acceleration: true,
            persistent_cookies: true,
            cache_mib: 0,
            custom_css: true,
            custom_js: false,
        }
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
        .unwrap_or_else(|| std::env::temp_dir())
}

impl Settings {
    fn path() -> PathBuf {
        config_dir().join("settings.json")
    }

    pub fn load() -> Self {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str::<Settings>(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let path = Self::path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(tmp, path);
            }
        }
    }

    pub fn account(&self, id: u32) -> Option<&Account> {
        self.accounts.iter().find(|a| a.id == id)
    }

    pub fn next_account_id(&self) -> u32 {
        self.accounts.iter().map(|a| a.id).max().unwrap_or(0) + 1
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
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName={APP_NAME}\nComment=WhatsApp Web, darker\nExec=\"{exe}\"{args}\nIcon=chat\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
        );
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(file, entry);
    } else {
        let _ = std::fs::remove_file(file);
    }
}

pub fn open_external(target: &str) {
    #[cfg(target_os = "linux")]
    let cmd = "xdg-open";
    #[cfg(target_os = "macos")]
    let cmd = "open";
    #[cfg(target_os = "windows")]
    let cmd = "explorer";
    let _ = std::process::Command::new(cmd).arg(target).spawn();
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

/// Shows the main window on `account`, starting it if it isn't running.
pub fn show_in_main(account: Option<u32>) {
    if instance_running("main") {
        match account {
            Some(id) => send_command(id, "show"),
            None => send_instance("main", "present"),
        }
    } else if let Ok(exe) = std::env::current_exe() {
        let mut c = std::process::Command::new(exe);
        if let Some(id) = account {
            c.arg("--select").arg(id.to_string());
        }
        let _ = c.spawn();
    }
}

/// Opens the settings window on a page, or brings an open one to that page.
#[allow(dead_code)]
pub fn open_settings(page: &str) {
    if instance_running("settings") {
        send_instance("settings", &format!("show {page}"));
    } else if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).arg("--settings").arg(page).spawn();
    }
}

/// The program to start again later: the AppImage file itself when running as one
/// (the running copy lives in a temporary mount that disappears on exit).
pub fn program_path() -> String {
    if let Ok(appimage) = std::env::var("APPIMAGE") {
        if !appimage.is_empty() {
            return appimage;
        }
    }
    std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| APP_ID.into())
}
