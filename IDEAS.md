# Feature ideas

Effort: **S** small (an hour or two), **M** medium (a day), **L** large (several days).

## Done

- 1.5.0: create polls; Alt+↑ / Alt+↓ between chats.
- Chat filters, drafts per chat, search in a chat (Ctrl+F), search across all chats.
- Pin, mute, archive, mark read / unread, mark all read — synced with the phone.
- Forward messages; record and send voice messages; Ctrl+K quick switcher.
- Do not disturb hours; a notification sound per account; Reply / Mark as read buttons on notifications.
- Profile pictures; group details with members and admins; @mentions in groups.
- Link previews (as the sender's phone made them); locations with a map link; contact cards.
- Polls: see the results and vote. Starred messages (synced). Message info (who got / read it).
- Disappearing messages: see the timer and change it. Status updates from the last two days.
- Scheduled messages (right-click the send button or Ctrl+Shift+Enter).
- Send stickers you've received (🏷️ in the emoji picker).
- Formatting shortcuts: Ctrl+B bold, Ctrl+I italic, Ctrl+Shift+X strike, Ctrl+Shift+M monospace.
- App lock with a PIN (lock on start, after being away, or with Ctrl+L).
- "All unread" across every account (inbox button in the left bar).
- Spell-checking in the native composer; compact or comfortable layout.
- Back up and restore a native WhatsApp account (Settings → Accounts).
- Right-click menu (copy, paste, open / copy link) in Teams.

## Not done yet, and why

| Idea | Why it's not in | Effort |
|---|---|---|
| Typing a reply inside the notification | Needs the desktop's own inline-reply protocol; "Reply" opens the chat ready to type instead | M |
| GIF search | Needs an outside GIF service and an account with it | M |
| Native WhatsApp on Windows and macOS | Their window is built differently; the Linux page would have to be ported | L |
| H.264 video in Teams | Needs a Chromium build that includes it (this one leaves it out) | L |
| Screen sharing check on Wayland | Must be tried by hand on a real call (it asks through the desktop portal) | S |

## More ideas

| Idea | Why | Effort |
|---|---|---|
| Create polls | Ask a question in a group from the computer | S |
| Share your location | Send a pin from a map | M |
| Edit group name, picture and members | Admin tasks without the phone | M |
| Communities and channels | Follow channels, see community groups | L |
| Message translation | Translate a message into your language (needs a translation service) | M |
| Chat wallpaper | A picture or colour behind the messages | S |
| Keyboard-only navigation | Alt+↑/↓ to move between chats | S |
| Per-chat notification sounds | Hear who wrote without looking | S |

## Big ones for 2.0

| Idea | What it gives | Effort |
|---|---|---|
| Native WhatsApp on Windows and macOS | The in-window WhatsApp everywhere, not only on Linux | L |
| WhatsApp calls (voice, then video) | Call from DarkHub itself; whatsapp-rust has early call support | L |
| Telegram native (TDLib) | A real Telegram client in the window, like native WhatsApp | L |
| End-to-end encrypted backups | Back up to a file or cloud folder with your own password | M |
| Plugin / script API | Let people add their own buttons and automations safely | L |

## Android next steps

| Idea | What it gives | Effort |
|---|---|---|
| Stay connected after DarkHub is swiped away | Today the connection ends when the app is closed from the recent apps list | M |
| Telegram native (TDLib) on Android | Telegram's chats in the unified inbox too | L |
| Preview before sending shared files | Add a caption or cancel, like WhatsApp | S |
| Signed release APK on GitHub Releases | Install without building it yourself | S |

## Still missing compared with WhatsApp and Beeper

| Idea | Why it's not in yet | Effort |
|---|---|---|
| Calls (voice, video) | whatsapp-rust's call support is still early | L |
| Communities and channels | Needs new parts of the WhatsApp protocol | L |
| View-once photos, pinned messages in a chat | Need new message kinds from the engine | M |
| Reminders / snooze a chat (Beeper) | Bring a chat back at a chosen time | S |
| Merge the same person across networks (Beeper) | One contact for their WhatsApp and Telegram | M |
| GIF search | Needs an outside GIF service and a key | M |

## iOS

GitHub can build an iPhone app on its Mac build machines (the Rust engine compiles for iOS). Two limits:
installing it needs Apple's signing (the Apple Developer Program, about $99 a year, for TestFlight; or a free
Apple ID with a sideloading tool, renewed every 7 days), and iOS stops apps in the background, so without a
push server of our own, messages only arrive while DarkHub is open.
