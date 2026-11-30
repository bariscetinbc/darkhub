# Changelog

## 1.0.0

First stable release.

- **One dark window on Linux**: account bar, chats and settings together; AMOLED black, Midnight,
  Dark, Light and System themes with accent colours; WhatsApp's own pages recoloured to match.
- **Ten services**: WhatsApp (web), WhatsApp (native, via the included ZapFast engine), Telegram,
  Google Messages, Microsoft Teams, Slack, Discord, Facebook Messenger, Instagram, Google Chat and
  Element. Each account has its own login; guided "Add account" screen.
- **Desktop integration**: tray with unread badge, notifications (click opens the chat), start with
  the system or in the tray, keyboard shortcuts, right-click menu per account, account bar sizes.
- **Logins that stay**: browser identity of Chrome on Windows, sign-in cookies for Microsoft/Google,
  clean shutdown (also at log-off), separate profiles per browser-engine version.
- **Downloads**: Linux AppImage and tarball, Windows zip, macOS disk image, each with ZapFast.
- Fixes in this release: a native account's page now follows theme, name and colour changes;
  "Log out and link again" on a native account opens ZapFast instead of clearing its page.

### Known limitations

- On Windows and macOS each account opens in its own window (the single-window design is Linux-only).
- Facebook Messenger and Instagram may refuse to sign in inside an app; WhatsApp's login page is
  recoloured by inverting it.
- The macOS build is not signed: right-click the app and choose **Open** the first time.
- The AppImage uses an older browser engine than most current desktops, so it keeps its own logins:
  link each account once in it.
- ZapFast (native WhatsApp) shows its own tray icon next to ZapDark's.
