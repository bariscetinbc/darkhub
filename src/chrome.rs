// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 ZapDark contributors
//! Accounts that need calls (Teams by default) on Linux: the system's browser engine (WebKitGTK)
//! is built without WebRTC, so such an account opens in its own Chrome (or Chromium, Edge, Brave,
//! Vivaldi) app window instead, with a separate profile in the account's folder. ZapDark starts it,
//! reads its window title for the unread count, brings it forward, and closes it on exit.
//!
//! Chrome's debugging address is used only on 127.0.0.1, only for the plain HTTP list of pages
//! and "bring to front"; it is opened on a port Chrome picks and written to the profile folder,
//! which only this person can read.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub enum ChromeEvent {
    /// The app window's title (it carries the unread count, like "(3) Chat | Microsoft Teams").
    Title(String),
    /// The window was closed (or Chrome couldn't start).
    Closed,
}

pub struct ChromeWindow {
    child: Arc<Mutex<Option<Child>>>,
    port: Arc<AtomicU16>,
    stop: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
}

/// The engine's settings that belong to ZapDark's AppImage, not to the system's Chrome.
const BUNDLE_ENV: &[&str] = &[
    "LD_LIBRARY_PATH", "GIO_MODULE_DIR", "GTK_PATH", "GTK_EXE_PREFIX", "GTK_DATA_PREFIX", "GTK_IM_MODULE_FILE",
    "GDK_PIXBUF_MODULE_FILE", "GSETTINGS_SCHEMA_DIR", "GI_TYPELIB_PATH", "GST_PLUGIN_SYSTEM_PATH_1_0",
    "GST_PLUGIN_PATH_1_0", "GST_PLUGIN_SCANNER_1_0", "GST_REGISTRY_1_0", "WEBKIT_EXEC_PATH",
];

impl ChromeWindow {
    /// Opens `url` as an app window of `browser`, with its own profile in `profile`.
    pub fn start(browser: &Path, profile: &Path, url: &str, dark: bool, events: Arc<dyn Fn(ChromeEvent) + Send + Sync>) -> Result<Self, String> {
        let _ = std::fs::create_dir_all(profile);
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(profile, std::fs::Permissions::from_mode(0o700));
        }
        let port_file = profile.join("DevToolsActivePort");
        // A window still open from an earlier run (say ZapDark was killed): use that one.
        let existing = read_port(&port_file).filter(|p| http_get(*p, "/json/version").is_some());
        let child = if existing.is_some() {
            None
        } else {
            let _ = std::fs::remove_file(&port_file);
            let mut cmd = Command::new(browser);
            cmd.arg(format!("--app={url}"))
                .arg(format!("--user-data-dir={}", profile.display()))
                .args([
                    "--class=ZapDark",
                    "--no-first-run",
                    "--no-default-browser-check",
                    "--hide-crash-restore-bubble",
                    "--remote-debugging-address=127.0.0.1",
                    "--remote-debugging-port=0",
                    "--ozone-platform-hint=auto",
                ]);
            if dark {
                cmd.arg("--force-dark-mode");
            }
            for k in BUNDLE_ENV {
                cmd.env_remove(k);
            }
            cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            Some(cmd.spawn().map_err(|e| format!("Couldn't start {}: {e}", browser.display()))?)
        };
        let me = Self {
            child: Arc::new(Mutex::new(child)),
            port: Arc::new(AtomicU16::new(existing.unwrap_or(0))),
            stop: Arc::new(AtomicBool::new(false)),
            alive: Arc::new(AtomicBool::new(true)),
        };
        let (child, port, stop, alive) = (me.child.clone(), me.port.clone(), me.stop.clone(), me.alive.clone());
        std::thread::Builder::new()
            .name("chrome-window".into())
            .spawn(move || watch(child, port, stop, alive, port_file, events))
            .map_err(|e| e.to_string())?;
        Ok(me)
    }

    pub fn is_open(&self) -> bool {
        self.alive.load(Ordering::Relaxed)
    }

    /// Brings the app window to the front.
    pub fn show(&self) {
        let port = self.port.load(Ordering::Relaxed);
        if port == 0 {
            return;
        }
        std::thread::spawn(move || {
            if let Some(page) = app_page(port) {
                let _ = http_get(port, &format!("/json/activate/{}", page.0));
            }
        });
    }

    /// Closes the window (Chrome saves the session first) and waits up to `wait` for it.
    pub fn close(&self, wait: Duration) {
        self.stop.store(true, Ordering::Relaxed);
        let port = self.port.load(Ordering::Relaxed);
        let mut guard = self.child.lock().unwrap_or_else(|e| e.into_inner());
        match guard.as_mut() {
            Some(child) => {
                let _ = Command::new("kill").arg("-TERM").arg(child.id().to_string()).status();
                let until = Instant::now() + wait;
                while Instant::now() < until {
                    if let Ok(Some(_)) = child.try_wait() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                if !matches!(child.try_wait(), Ok(Some(_))) {
                    let _ = child.kill();
                    let _ = child.wait();
                }
            }
            // Adopted from an earlier run: close its page.
            None if port != 0 => {
                if let Some(page) = app_page(port) {
                    let _ = http_get(port, &format!("/json/close/{}", page.0));
                }
            }
            None => {}
        }
        *guard = None;
        self.alive.store(false, Ordering::Relaxed);
    }
}

impl Drop for ChromeWindow {
    fn drop(&mut self) {
        if self.is_open() {
            self.close(Duration::from_millis(1500));
        }
    }
}

fn watch(
    child: Arc<Mutex<Option<Child>>>,
    port: Arc<AtomicU16>,
    stop: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    port_file: PathBuf,
    events: Arc<dyn Fn(ChromeEvent) + Send + Sync>,
) {
    let started = Instant::now();
    let mut last_title = String::new();
    let mut misses = 0;
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(if last_title.is_empty() { 700 } else { 2500 }));
        if stop.load(Ordering::Relaxed) {
            return;
        }
        if port.load(Ordering::Relaxed) == 0
            && let Some(p) = read_port(&port_file) {
                port.store(p, Ordering::Relaxed);
            }
        let exited = child.lock().ok().and_then(|mut c| c.as_mut().map(|c| matches!(c.try_wait(), Ok(Some(_))))).unwrap_or(false);
        let p = port.load(Ordering::Relaxed);
        match (p != 0).then(|| app_page(p)).flatten() {
            Some((_, title)) => {
                misses = 0;
                if title != last_title {
                    last_title = title.clone();
                    events(ChromeEvent::Title(title));
                }
            }
            None => {
                misses += 1;
                // Gone: the process ended, or (adopted window) the page stopped answering.
                let gone = (exited && (p == 0 || misses >= 2)) || (p != 0 && misses >= 3 && started.elapsed() > Duration::from_secs(20));
                if gone || (exited && started.elapsed() > Duration::from_secs(10)) {
                    alive.store(false, Ordering::Relaxed);
                    if let Ok(mut c) = child.lock() {
                        *c = None;
                    }
                    events(ChromeEvent::Closed);
                    return;
                }
            }
        }
    }
}

fn read_port(file: &Path) -> Option<u16> {
    std::fs::read_to_string(file).ok()?.lines().next()?.trim().parse().ok().filter(|p| *p != 0)
}

/// The app window's page: (id, title).
fn app_page(port: u16) -> Option<(String, String)> {
    let body = http_get(port, "/json/list")?;
    let list: serde_json::Value = serde_json::from_str(&body).ok()?;
    let pages = list.as_array()?;
    pages
        .iter()
        .find(|t| t["type"] == "page" && !t["url"].as_str().unwrap_or("").starts_with("devtools:"))
        .map(|t| (t["id"].as_str().unwrap_or("").to_string(), t["title"].as_str().unwrap_or("").to_string()))
}

/// A minimal HTTP GET to Chrome on this computer.
fn http_get(port: u16, path: &str) -> Option<String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(400)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    s.set_write_timeout(Some(Duration::from_secs(2))).ok()?;
    // Chrome's debugging server ignores HTTP/1.0 requests.
    write!(s, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n").ok()?;
    let mut out = Vec::new();
    let mut buf = [0u8; 16384];
    let mut want: Option<usize> = None;
    loop {
        match s.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => out.extend_from_slice(&buf[..n]),
        }
        if out.len() > 4 << 20 {
            break;
        }
        // Stop once the whole body (Content-Length) is in, whether or not Chrome closes.
        if want.is_none()
            && let Some(at) = out.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&out[..at]).to_ascii_lowercase();
                let len = head.lines().find_map(|l| l.strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0)));
                want = Some(at + 4 + len.unwrap_or(usize::MAX - at - 4));
            }
        if want.is_some_and(|w| out.len() >= w) {
            break;
        }
    }
    let text = String::from_utf8_lossy(&out);
    let (head, body) = text.split_once("\r\n\r\n")?;
    (head.starts_with("HTTP/1.1 200") || head.starts_with("HTTP/1.0 200")).then(|| body.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `cargo test -- --ignored chrome_window`: opens a real Chrome window for a few seconds.
    #[test]
    #[ignore]
    fn chrome_window_reports_titles_and_closes() {
        let bin = crate::config::chrome_path().expect("a Chrome-based browser");
        let dir = std::env::temp_dir().join(format!("zd-chrome-test-{}", std::process::id()));
        let seen = Arc::new(Mutex::new(Vec::<String>::new()));
        let s2 = seen.clone();
        let w = ChromeWindow::start(&bin, &dir, "data:text/html,<title>(3) Hello</title>hi", true, Arc::new(move |e| {
            if let ChromeEvent::Title(t) = e {
                s2.lock().unwrap().push(t);
            }
        }))
        .expect("starts");
        let until = Instant::now() + Duration::from_secs(20);
        while Instant::now() < until && seen.lock().unwrap().is_empty() {
            std::thread::sleep(Duration::from_millis(200));
        }
        eprintln!("port {} titles {:?}", w.port.load(Ordering::Relaxed), seen.lock().unwrap());
        let port = w.port.load(Ordering::Relaxed);
        let page = app_page(port).expect("the app page");
        assert!(http_get(port, &format!("/json/activate/{}", page.0)).is_some(), "bring to front");
        w.close(Duration::from_secs(3));
        assert!(!w.is_open());
        assert!(seen.lock().unwrap().iter().any(|t| t == "(3) Hello"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
