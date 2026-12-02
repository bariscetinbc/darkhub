<p align="center"><img src="assets/icon.png" width="96" alt="ZapDark icon"></p>

<h1 align="center">ZapDark</h1>

<p align="center"><b>WhatsApp Web and other messengers in one dark window.</b><br>
Several accounts, tray, notifications and a true AMOLED black theme. Written in Rust.</p>

> ZapDark is an independent, unofficial app. It is not made by, affiliated with or endorsed by
> WhatsApp, Meta, Microsoft, Google, Telegram, Slack, Discord or Element. It shows each service's
> own website; your messages never pass through any server of ours.

## Features

- **Many accounts, many services** – WhatsApp, Telegram, Google Messages, Microsoft Teams, Slack,
  Discord, Facebook Messenger, Instagram, Google Chat and Element (Matrix). Each account keeps its
  own login on your computer; add the same service more than once.
- **Native WhatsApp (Linux)** – a "WhatsApp (native)" account talks to WhatsApp directly, with no browser,
  right in ZapDark's window: link with a QR code or an 8-character phone code, then chat with pictures, videos,
  voice messages (play and record), files, replies, reactions, polls, stars, mentions, forwarding, scheduled
  messages, profile pictures, group details, pin / mute / archive (synced with the phone) and notifications.
  Built on [whatsapp-rust](https://github.com/oxidezap/whatsapp-rust) (MIT).
- **Teams with calls (Linux)** – drawn by a built-in Chromium inside the window, so calls and meetings work.
- **App lock, do not disturb, "All unread"** – a PIN lock, quiet hours, and one list of unread chats from every
  account.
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

## Download

Grab the latest build from the [Releases](https://github.com/bariscetinbc/zapdark/releases) page:

| System | File | Notes |
|---|---|---|
| Linux (any) | `ZapDark-x86_64.AppImage` | `chmod +x` it and run. |
| Linux | `zapdark-linux-x86_64.tar.gz` | Needs WebKitGTK 4.1 and GTK 3 installed. |
| Windows 10/11 | `zapdark-windows-x86_64.zip` | Uses the built-in WebView2. |
| macOS 11+ | `ZapDark-macos.dmg` | Not signed: right-click the app and choose **Open** the first time. |

On Linux everything lives in one window. On Windows and macOS this first version opens each account
in its own window, managed from the main window.

## Changelog

See [CHANGELOG.md](CHANGELOG.md), including the known limitations.

## Build from source

```sh
# Linux (Debian/Ubuntu): sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev libxkbcommon-dev
cargo build --release
./target/release/zapdark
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
inspiration and colour values from [ZapFast](https://github.com/crmne/zapfast) (MIT). ZapDark is an
independent rewrite of ZapZap's features. Native WhatsApp uses the
[whatsapp-rust](https://github.com/oxidezap/whatsapp-rust) library (MIT licence), the same one ZapFast is built on.

On Linux, Teams (and any account set to "Engine: Chromium") is drawn by the
[Chromium Embedded Framework](https://bitbucket.org/chromiumembedded/cef) (BSD licence; Chromium's own licences
are in `CHROMIUM-CREDITS.html`), used through [cef-rs](https://github.com/tauri-apps/cef-rs) (MIT/Apache-2.0),
because the system's web engine has no calling support. The prebuilt Chromium has no H.264 video.

Built with [wry](https://github.com/tauri-apps/wry), [tao](https://github.com/tauri-apps/tao),
[egui/eframe](https://github.com/emilk/egui), [ksni](https://github.com/iovxw/ksni) and
[notify-rust](https://github.com/hoodie/notify-rust).

## License

ZapDark is free software: you can redistribute it and/or modify it under the terms of the
GNU General Public License as published by the Free Software Foundation, either **version 2 of the
License, or (at your option) any later version**. See [LICENSE](LICENSE).

This program is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even
the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
