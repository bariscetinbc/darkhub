<p align="center"><img src="assets/icon.png" width="96" alt="DarkHub icon"></p>

<h1 align="center">DarkHub</h1>

<p align="center"><b>WhatsApp Web and other messengers in one dark window.</b><br>
Several accounts, tray, notifications and a true AMOLED black theme. Written in Rust.</p>

> DarkHub is an independent, unofficial app. It is not made by, affiliated with or endorsed by
> WhatsApp, Meta, Microsoft, Google, Telegram, Slack, Discord or Element. It shows each service's
> own website; your messages never pass through any server of ours.

## Features

- **Many accounts, many services** – WhatsApp, Telegram, Google Messages, Microsoft Teams, Slack,
  Discord, Facebook Messenger, Instagram, Google Chat and Element (Matrix). Each account keeps its
  own login on your computer; add the same service more than once.
- **Native WhatsApp (Linux)** – a "WhatsApp (native)" account talks to WhatsApp directly, with no browser,
  right in DarkHub's window: link with a QR code or an 8-character phone code, then chat with pictures, videos,
  voice messages (play and record), files, replies, reactions, polls, stars, mentions, forwarding, scheduled
  messages, profile pictures, group details, pin / mute / archive (synced with the phone) and notifications.
  Built on [whatsapp-rust](https://github.com/oxidezap/whatsapp-rust) (MIT).
- **Teams with calls (Linux)** – drawn by a built-in Chromium inside the window, so calls and meetings work.
- **Unified inbox** – every chat from every account in one list (like Beeper, with no server in between),
  with search and filters; on the computer and on Android.
- **Reminders and safe backups** – "remind me about this chat", and backups locked with a password.
- **Quick replies, swipe actions, sounds** – type / for saved replies; on the phone swipe chats to read or
  archive them and swipe between pictures; a short sound when a message is sent.
- **App lock, do not disturb** – a PIN lock and quiet hours for notifications.
- **Darker look** – Midnight and AMOLED black themes that also recolour WhatsApp's chats, plus Dark,
  Light and System. Pick an accent colour.
- **Everything in one window** – an account bar on the left (Small to Extra large), with unread badges,
  a "needs login" ring and a right-click menu (reload, mute, turn off, log out and link again, remove).
- **Guided login** – a step-by-step "Add account" screen for each service. Your phone lists the
  app by its own name under *Linked devices*.
- **Desktop integration** – tray icon with unread badge, desktop notifications (click one to open the
  chat), privacy presets, start with the system, start in the tray, keyboard shortcuts.
- **Downloads, spell checking, permissions, proxy** – choose a download folder, auto-open PDFs or
  pictures, pick dictionaries, decide which permissions sites get, route traffic through a proxy.
- **Your own CSS and JavaScript** – for all accounts or just one.

## Android (early preview)

DarkHub for Android is a Beeper-style phone app **without any chat server in between**: one dark inbox
that merges the chats of every account, with a chip per network. Native WhatsApp runs the same Rust engine
as the desktop app, right on the phone (link with a QR code or a phone code); the other networks open their
own web apps inside DarkHub. Its source is in `android/`. Not there yet: recording voice messages.

## Download

Grab the latest build from the [Releases](https://github.com/bariscetinbc/darkhub/releases) page:

| System | File | Notes |
|---|---|---|
| Linux (any) | `DarkHub-x86_64.AppImage` | `chmod +x` it and run. |
| Linux | `darkhub-linux-x86_64.tar.gz` | Needs WebKitGTK 4.1 and GTK 3 installed. |
| Windows 10/11 | `darkhub-windows-x86_64.zip` | Uses the built-in WebView2. |
| macOS 11+ | `DarkHub-macos.dmg` | Not signed: right-click the app and choose **Open** the first time. |
| Android 8+ | `DarkHub-android-<version>.apk` | Early preview. Allow installing from your browser or file manager when asked. |

On Linux everything lives in one window. On Windows and macOS this first version opens each account
in its own window, managed from the main window.

## Changelog

See [CHANGELOG.md](CHANGELOG.md), including the known limitations.

## Build from source

```sh
# Linux (Debian/Ubuntu): sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev libxkbcommon-dev
cargo build --release
./target/release/darkhub
```

Android (needs the Android SDK with NDK 27, JDK 17 and `cargo install cargo-ndk`):

```sh
rustup target add aarch64-linux-android x86_64-linux-android
cd android/core && cargo ndk -t arm64-v8a -t x86_64 -P 26 -o ../app/src/main/jniLibs build --release
cd .. && ./gradlew assembleDebug   # app/build/outputs/apk/debug/app-debug.apk
```

Useful options: `--hidden` (start in the tray), `--select <id>` (open on an account),
`--settings [page]` (the settings window on Windows/macOS), `--screenshot <file.png>` (save a picture
of the window and exit).

## Shortcuts

| Keys | Action |
|---|---|
| Ctrl+1 … Ctrl+9 | Switch to account 1 … 9 |
| Ctrl+, | Settings |
| Esc | Leave settings |
| Ctrl+R | Reload |
| Ctrl+Q | Quit |

## Credits

The feature set follows [ZapZap](https://github.com/rafatosta/zapzap) (GPL-3.0) and the dark look takes its
inspiration and colour values from [ZapFast](https://github.com/crmne/zapfast) (MIT). DarkHub is an
independent rewrite of ZapZap's features. Native WhatsApp uses the
[whatsapp-rust](https://github.com/oxidezap/whatsapp-rust) library (MIT licence), the same one ZapFast is built on.

On Linux, Teams (and any account set to "Engine: Chromium") is drawn by the
[Chromium Embedded Framework](https://bitbucket.org/chromiumembedded/cef) (BSD licence; Chromium's own licences
are in `CHROMIUM-CREDITS.html`), used through [cef-rs](https://github.com/tauri-apps/cef-rs) (MIT/Apache-2.0),
because the system's web engine has no calling support. The prebuilt Chromium has no H.264 video.

Built with [wry](https://github.com/tauri-apps/wry), [tao](https://github.com/tauri-apps/tao),
[egui/eframe](https://github.com/emilk/egui), [ksni](https://github.com/iovxw/ksni) and
[notify-rust](https://github.com/hoodie/notify-rust).

The icons in the Android app are based on Google's [Material icons](https://github.com/google/material-design-icons) (Apache-2.0).

## License

DarkHub is free software: you can redistribute it and/or modify it under the terms of the
GNU General Public License as published by the Free Software Foundation, either **version 2 of the
License, or (at your option) any later version**. See [LICENSE](LICENSE).

This program is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even
the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
