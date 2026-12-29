# Changelog

## 3.6.0 (2026-12-29)

Android Always-On background reliability, duplicate photo fix, instant typing on chat open, new dark themes, rounder UI, smoother scrolling, and Apple Silicon-only macOS builds.

### Android Always-On reliability

- Moved native WhatsApp session ownership into the `KeepAlive` sticky foreground service (`START_STICKY`, `stopWithTask="false"`) so closing or swiping the app screen no longer drops connections or misses messages.
- Added `BootReceiver` to reconnect automatically after phone reboots or app updates, `onTaskRemoved` auto-reschedule on swipe, `ConnectivityManager.NetworkCallback` auto-reconnect on Wi-Fi / mobile switches, periodic Doze wake pulses, and background notifications when the UI is closed.
- Added a full **Background & Always-On** section in Android Settings with switches for every option plus a direct shortcut to Android App Info for Unrestricted battery and OEM Auto-start.

### Bug fixes

- Fixed received pictures and media showing twice by deduplicating media in the Rust native engine via SHA-256 file fingerprint (`Store::add`) as well as guarding `zdNative.append` and `.pic` image replacement in the chat UI.
- Fixed tapping a contact not opening the keyboard right away: opening a chat now immediately focuses the message input and brings up the keyboard on Android (toggleable in Settings).

### Modern UI, themes & speed

- Added four new dark themes (**Obsidian**, **Nordic**, **Forest**, **Espresso**) and two new accent palettes (**Teal**, **Violet**), plus rounder Material 3 Expressive corners across bubbles, media, cards, and chips.
- Added **Fast smooth scrolling** mode (on by default) to remove heavy per-bubble and per-card `backdrop-filter` GPU blur during scrolling for snappier launch and scroll performance.

### Packaging

- Skipped Intel macOS (`x86_64-apple-darwin`) in the release workflow; macOS releases now build natively for Apple Silicon (`DarkHub-macos-arm64.dmg`).

## 3.5.1 (2026-12-23)

WhatsApp message-sending fix, Android Liquid Glass and AMOLED Glass themes, updated Android app icon, and security hardening.

### WhatsApp sending fix (desktop & Android)

- Updated the built-in native WhatsApp engine (`whatsapp-rust` 0.9.0+) to fix the `code=400 bad-request` error caused by WhatsApp's December server-side identity lookup change when sending messages in groups and cold sessions.
- Added automatic send retries on temporary failures, reconnect resend for queued messages, and clearer failure messages on bubbles that fail to send.

### Android themes & icon

- Added **AMOLED**, **AMOLED Glass**, **Liquid Glass**, and **Midnight** themes to Android Settings → Look, defaulting to **AMOLED Glass** with **DarkHub Red** (removed the old DarkHub green option).
- Updated the Android adaptive and round launcher icons to display the new red-and-black DarkHub icon consistently across launchers.

### Security hardening

- Enforced file-size limits and private (`0600`) file permissions when saving and reading custom chat wallpapers, and strictly validated wallpaper data URLs before applying them to chat backgrounds.

## 3.5.0 (2026-12-22)

Liquid Glass and AMOLED Glass themes, top-of-sidebar All unified chats in a resizable split pane, custom chat wallpapers, per-chat notification sounds, and desktop group admin tools, building on everything in 3.3.0.

### Liquid Glass & AMOLED Glass themes

- **Liquid Glass** (Settings → Appearance): dark frosted translucent panels, subtle ambient depth, and luminous hairline edges across the sidebar, settings, unified chats, and conversations.
- **AMOLED Glass** (Settings → Appearance): true `#000000` pure-black OLED background paired with smoked frosted glass surfaces and crisp specular highlights.
- Added an **Ice Blue** accent colour option.

### All chats in the sidebar & unified split view fix

- New **All** selection at the very top of the account sidebar (with the combined unread badge): click **All** to view every chat from every account in one unified list beside the open conversation; click any individual account below it to view that account on its own.
- Fixed the unified chat layout on Linux so long message previews no longer stretch the chat list over the open conversation; the list now lives in a resizable split pane so selecting any chat immediately shows its messages beside it.
- Fixed edge cases where opening a chat from the unified inbox while its account was still loading, reconnecting, or using an alternate chat identifier could leave the conversation blank.

### Custom chat wallpapers, per-chat sounds & group admin tools

- **Chat wallpapers** (Settings → Appearance): choose from preset patterns and gradients (Default, Doodles, Midnight, Forest, Ocean, Ember) or pick a custom PNG/JPG/WebP picture, with a dimness slider to keep messages easy to read.
- **Per-chat notification sounds**: choose a custom desktop notification sound—or silence notifications—per chat inside each chat's Details panel.
- **Desktop group admin tools**: edit group names and descriptions, change or remove group photos, add or remove members (with contact search), promote or dismiss admins, and leave groups right from the group Details panel.

## 3.3.0 (2026-12-18)

A red and black icon, an Android app made for Android, All chats that shows every chat, and many error and security fixes.

### A new icon

- **Red and black**, the same on Linux, Windows, macOS and Android: in menus, windows, the task bar, the tray,
  notifications and on the phone's home screen.
- DarkHub.exe and the windows on Windows had no icon of their own; they do now. Notifications on the computer
  show DarkHub's icon instead of a general one, and the tray's unread dot is white so it stands out.

### All chats

The Inbox and the list beside the chat, on every device.

- **Every chat is there**: the list stopped at 400 chats; now it goes on as you scroll. Chats your phone
  lists but whose messages never came over (even unread ones) were left out; they show too, with
  "No messages on this device yet".
- **Clicks always count**: a message arriving at the moment you clicked a chat could swallow the click.
  The list now waits while you press, and only the chats that changed are drawn again, so pictures
  don't flicker and the list stays where it is.
- **Coming back keeps your place**: after opening a chat, All chats is as you left it (place, filter,
  search) instead of starting over. Adding a favorite no longer reloads it either.
- **Steady scrolling**: chats further down were given too much room until they came into view, so the list
  and its scrollbar jumped while scrolling.
- The filter buttons are no longer squashed when the list is long, and choosing one starts at its top.
- A chat opened from the list while its account is still starting now opens once it's ready.

### Made for Android

The phone app no longer looks like the computer's page on a small screen. The computer's look is unchanged.

- **Chats, Accounts and Settings** at the bottom; a round button starts a new chat (or adds an account),
  and the search bar is the inbox's top bar.
- **Android's own icons** instead of emoji in menus, sheets and buttons; nothing to tap is smaller than
  48 dp; long menus, forms and the emoji panel come up from the bottom; settings are grouped cards.
- The message box holds emoji and attach, with one round button that records or sends.
- An account's own chat list, contacts, details, search and linking are full pages with a back arrow.
- An icon that follows the phone's shape and theme, and DarkHub's own notification icon.

### Errors fixed

- **Contacts, starred messages, status, scheduled messages, blue ticks, online status and history** opened
  from the chat list stayed hidden unless a chat was open. They show now, on every device.
- Android: memory that grew with every update from WhatsApp until the phone closed DarkHub; a crash when Android
  closes the process that draws pages; a crash at start when the accounts list was damaged; recording and opening files after
  the app was closed and opened again.
- Android: a reply typed in a notification while DarkHub wasn't running disappeared. The notification
  now says it wasn't sent and keeps your words.
- Removing an account and adding another right away could delete the new one's data.

### Security

- Pages that show your messages only run DarkHub's own script and load nothing from the internet.
- Android: other apps can't have DarkHub's own files sent to a chat; files open one at a time through
  Android's safe file sharing; websites can't open files on the phone, and ask before using the
  microphone or camera; removing a web account also signs it out; nothing goes into phone-to-phone copies.
- Computer: files that can run programs don't open with a click on a message (Save still works); a website
  in the Chromium view only gets what Settings allows; settings and backups are readable only by
  you; a backup with links to other places in it is refused; messages can't put links into notifications.
- Three known weaknesses in a library DarkHub reads data with (serde_json) are closed by updating it.

## 3.2.5 (2026-12-08)

Favorites and the unified Inbox on Windows and macOS, your whole contact list, and all your message history from the phone.

### Favorites and the unified inbox on every computer

- **Windows and macOS** get the **Inbox**: every native WhatsApp account's chats in one list beside the
  open chat, with **Favorites** on top like Beeper (right-click a chat → Add to Favorites), the same as
  on Linux and the phone. Open it with the new Inbox button above Settings, or by opening a native
  WhatsApp account. Native WhatsApp accounts can now be added there (the **Native WhatsApp** switch
  when adding an account). Voice messages can't be recorded there yet.
- **Each account's own chat list** (Linux, and the phone's chat page) shows its favorites on top too,
  with ★ beside their names; adding or removing one there updates the unified inbox, and the other way
  round.

### Your whole contact list and message history from the phone

- New **Contacts** (chat list menu): everyone saved in your phone's contacts who uses WhatsApp,
  searchable by name or number; tap one to open the chat, or start one. **Reload from phone** fetches
  the list again, and every existing link fetches the whole address book once by itself.
  **Go to a chat… (Ctrl+K)** finds contacts you haven't written to yet as well.
- New **Get all history from phone…** (chat list menu) and **Get this chat's whole history** (chat
  menu): DarkHub asks your phone for every older message, chat by chat, until the phone has nothing
  older, with a progress bar you can stop. Keep WhatsApp open on the phone while it runs.
- Devices linked from now on ask the phone for a full year of every chat at once (like WhatsApp's
  own computer app), instead of just recent messages; anything older comes with the above.
- DarkHub now keeps up to 30,000 messages per chat (was 2,000) and lists up to 3,000 chats (was 500).

## 3.2.0 (2026-12-08)

Online status, and one WhatsApp link in one place at a time.

### Online status: see theirs, hide yours

- One-to-one chats show **online** or **last seen today at 14:02** under the name, whenever the person
  shares it.
- New **Online status…** (chat list menu): choose **Never** and DarkHub stops telling WhatsApp you're
  there: nobody sees you online or typing from DarkHub, and it doesn't update your last seen. Before,
  an always-connected DarkHub showed you online all day and could keep your phone from notifying you.
  WhatsApp only shares last seen with people who share theirs, so keep Last seen on in your phone's
  privacy settings; hiding yourself here doesn't touch it.

### One link, one place at a time, and DarkHub says so

- WhatsApp lets each linked device connect from one place at a time, so one link can't run on the
  phone and the computer together (each would keep pushing the other off, and messages could fail
  to decrypt). When another DarkHub takes this link over (a restored backup, say), DarkHub now shows
  **In use on another device** with **Use it here**, keeps your chats readable, and no longer takes the
  link back by itself after a restart. Before, it just went quiet.

## 3.1.1 (2026-12-08)

Phone: Teams stays Teams after signing in.

- **No more "Download Microsoft Teams" after signing in**: the sign-in windows Teams opens only took
  over the computer's browser name, while their hidden device hints still said "Android phone", so
  Teams offered its phone app. They now get the whole computer identity, like the account itself.
- Computer-mode sites (Teams, Slack, Discord, Messenger, Google Chat) also see what a computer shows
  to the page's own scripts: no touch screen, a PC processor and a laptop-sized screen. Touch still
  works as before.

## 3.1.0 (2026-12-07)

Favorites, and phone notifications that stay with their own chat.

### Favorites (like Beeper), on the phone and in the computer's inbox

- Long-press a chat (right-click on a computer) and choose **Add to Favorites**: it gets a ★, and your
  favourites sit in a row of round pictures at the top of the inbox, with their unread counts, one
  tap away, whichever account they belong to. A **★ Favorites** filter shows only them (archived
  favourites included). They're kept on each device; long-press one to remove it.

### Phone: notifications that stay with their own chat

- **Replies from a notification go to the right person**: the phone kept one notification per *name*,
  so chats showing the same name (several "Unknown number"s, unnamed groups, two people called the
  same) were merged into one notification, and Reply, Mark as read or a tap went to whichever of them
  wrote last. Now each chat has its own notification, named by the chat.
- **Old notifications can't open a different chat**: notification numbers no longer start again from
  1 when DarkHub restarts (Android often closes apps in the background), so tapping an older
  notification never opens a newer, unrelated chat.
- **The phone's notification slots don't repeat either**: Android keeps a notification's Reply and tap
  by its number, and those numbers also started again after a restart, so Reply on an older
  notification still on screen could answer a newer chat. They now carry on from the last run.
- Message info that arrives after you've moved to another chat is no longer shown over it.

## 3.0.5 (2026-12-07)

Phone: sizes that fit every phone.

- **Text follows the phone's font size**: the new Text size choice "Phone" (the default) uses Android's
  own Font size setting, like other apps, and changes at once when it's changed; Small, Normal, Large
  and Larger still pick a fixed size. Before, DarkHub always used one size, whatever the phone said.
- **Turned sideways, big phones keep the phone layout** (one chat at a time, finger-sized buttons)
  instead of the computer's two-column one.
- **Bigger text no longer gets cut off**: buttons with two lines of text (Settings choices, account
  buttons, menus) grow to fit instead of clipping.

## 3.0.2 (2026-12-07)

WhatsApp ticks, more exact.

- **Ticks that never turned blue now do**: a receipt that names the person by their other WhatsApp
  address (phone number or hidden id) is matched to them, and a receipt that arrives a moment before
  DarkHub has saved the sent message waits for it instead of being lost.
- **Real receipt times**: Message info shows when it was delivered, read and (for voice) played, using
  WhatsApp's own times, also for messages from the chat history; in one-to-one chats as Read / Delivered
  rows like the phone.
- Playing a voice message on another of your devices marks the chat read here too.

## 3.0.1 (2026-12-06)

Microsoft Teams.

- **Teams starts at teams.cloud.microsoft**, Microsoft's current address (the old teams.microsoft.com/v2
  forwards there; personal accounts still move on to teams.live.com), on the computer and the phone.
  Existing Teams accounts switch by themselves. Microsoft's newer sign-in address (login.cloud.microsoft)
  and Teams' own pop-ups stay inside DarkHub on the computer.
- **Phone: no more "Web page not available" after signing in**: when a page fails to load (usually the
  sign-in's last step, which can't be shown twice), the account's start page loads instead, now signed
  in; a sign-in pop-up that fails closes. If it fails again, DarkHub shows why with a Try again button.

## 3.0.0 (2026-12-06)

Native WhatsApp: ticks that mean what they mean on the phone, and blue ticks you choose person by person.

- **Group notifications are named**: a group message that arrives before DarkHub knows the group's name
  (right after connecting, a new group) waits a few seconds while the name is fetched, instead of
  showing a bare title; a group without a name shows its members' names, like WhatsApp; and the
  sender in a group notification is your saved contact name first, then the name they chose, then
  their number.

- **Blue ticks, one person at a time**: choose who sees blue ticks when you read their messages and who
  only ever sees grey ones — from a chat's right-click (long-press) menu, its details, or the ✓✓ Blue/Grey
  switch next to each group member. A person's choice also counts for their messages in groups; a whole
  group can be set too, plus a default for everyone (⋮ → Blue ticks…, which lists everyone set apart).
  Holding yours back never hides theirs: you keep seeing blue ticks on your own messages. The Blue ticks
  panel shows whether WhatsApp's own Read receipts setting is on (WhatsApp hides everyone's blue ticks,
  both ways, while it's off) and turns it on in one click, keeping yours grey for everyone if you like.
  Chats set to grey show 🙈 in the list. Held-back chats aren't marked read on your phone, so it can't
  send the blue ticks for you; chats you open on the phone itself still follow the phone.

- **Group ticks wait for everyone**: two grey ticks once every member has the message, blue once every
  member has read it (before, the first person to get or read it was enough). Group members are looked
  up by themselves when needed, and old messages shown wrongly blue are corrected.
- **Voice messages**: "played" is kept apart from "read"; your voice message's microphone turns blue once
  it's been played (by everyone, in a group).
- **Older messages** take their ticks, and who got and read them, from WhatsApp's chat history instead of
  always showing "delivered".
- **Message info** shows a summary line, "Played by" for voice messages, and in groups how many members
  haven't got it or read it yet ("2 remaining"); days aren't shown twice any more. Ticks explain
  themselves on hover.

Fixes and clean-up from a code review:

- **Grey ticks stay grey in groups**: a group member WhatsApp names only by a hidden id (not matched to
  their number yet) could have been someone you chose grey ticks for; while anyone is on grey ticks,
  such senders get grey ones too.
- **Turning WhatsApp's Read receipts setting on or off takes effect at once**, not after the next
  reconnect.
- Removed code nothing used any more (an old settings opener, a drawing helper and an unused hover
  colour in the Windows and macOS app), and tidied the engine.

## 2.7.0 (2026-12-06)

Native WhatsApp: search filters, drafts, quicker editing and replying, code blocks, privacy blur.

- **Search filters** in "Search all messages": `from:me`, `from:name`, `in:chat`, `has:photo`, `has:video`,
  `has:voice`, `has:file`, `has:link`, `has:poll`, `is:starred` (tap a chip to add one; mix them with words).
- **Drafts** tab in the chat list: every chat with something half-typed.
- **↑ in an empty message box** edits the last message you sent; **double-click** a message to reply
  (computer; phones keep swipe-to-reply).
- **Code blocks**: a ```block``` of several lines gets its own box with a Copy button; nothing inside it
  turns bold or into a link.
- **Email addresses and phone numbers** (written with +country code) in messages can be clicked.
- **Privacy blur** (Ctrl+Shift+B, or ⋮ in the chat list): messages, previews and pictures stay blurred
  until the pointer is on them. Remembered per account.

Fixes found in a code review:

- **Editing keeps what you were typing**: choosing Edit used to replace the half-written text in the box
  and lose it once the edit was sent; it now comes back after the edit is sent or cancelled.
- **Edit only while WhatsApp allows it** (15 minutes): older messages no longer offer Edit, because other
  phones ignore late edits while DarkHub showed them as edited.
- Up arrow also finds your last text when the newest thing you sent was a photo, and works on messages
  that haven't reported a delivery tick yet.

## 2.6.2 (2026-12-06)

Phone app: Microsoft Teams and other web accounts.

- **Teams starts again**: it stopped on a black loading screen because the phone app's hidden device
  hints still said "Android phone" while its name said "computer". Sites opened in computer mode (Teams,
  Slack, Discord, Messenger, Google Chat) now see a computer running Chrome everywhere, and no longer get
  DarkHub's app name in a header.
- **Signing in**: a company's own sign-in page (Okta, ADFS, Duo, Ping, OneLogin…) stays inside DarkHub
  instead of jumping to the browser; sign-in pop-ups open on top of the account (Back closes them); buttons
  that open Microsoft Authenticator or another app work instead of showing an error page; Teams' "open in
  the app" links are ignored, so it stays in DarkHub.
- Logins are saved to storage as soon as you leave the app, so Android closing it doesn't lose a sign-in.
- A video that hasn't started shows nothing instead of a grey robot picture.

## 2.6.1 (2026-12-06)

- **Settings in small windows**: below about 700 pixels the list of settings pages and the open page take
  turns filling the window (with a back arrow), instead of squeezing the page into a sliver. Rows move
  their buttons and boxes below the text when there's no room beside it; account rows no longer collapse.
- **Unified chat in smaller windows**: the all-in-one list takes 30% of the width (260–360 pixels) instead
  of a fixed 360, and the window can't be made narrower than 720 pixels while it's on, so the open chat
  always keeps room. Narrow windows no longer show an empty page beside the list.
- **Chats**: pictures, videos, voice messages, files and cards always fit inside their bubble (videos stuck
  out past the edge on small phones); a long file name no longer squeezes into a thin column (Open and Save
  move below it); the chat list's filters stay on one row; the chat list widens on big screens and stays
  beside the chat down to smaller windows; the archived count lines up with its label.
- **Account bar**: in short windows the selected account is scrolled into view, the bar fades where more
  accounts are hidden, and its buttons get a little smaller so more accounts fit.
- **Smoother picture zoom**: pinches, touchpads and dragging follow your fingers directly (no lag), each
  frame is drawn once, and the picture is redrawn sharp a moment after it stops. A mouse wheel click zooms
  about 30% (was 13%). A zoomed picture can't be dragged off the screen, small pictures and previews fill
  the viewer instead of opening tiny, and the picture stays clear of the top bar.
- **Picture viewer on phones**: its top bar takes two lines (name and ✕, then zoom, Save, Open with)
  instead of three.
- **Phone**: the message box says "Message" (it fits beside the buttons on small phones), and account
  details in the Accounts tab can take two lines instead of being cut off.
- Fixed: when Android interrupted a touch (pulling down the notification shade mid-swipe), an inbox
  row could stay half-swiped, a long-press menu could still pop up, and the picture viewer could be left
  shifted. Each now goes back to how it was.
- Fixed: on a tablet or Chromebook, right-clicking a message with a mouse now opens its menu (a long
  press still does on touch).

## 2.6.0 (2026-12-04)

- **Quick replies**: save phrases you send often (chat ⋮ → *Quick replies…*), then type `/` at the start
  of a message to pick one (`/thanks`, `/address`…). Computer and phone.
- **Swipe a chat in the phone's inbox**: right to mark it read or unread, left to archive (or unarchive),
  like Gmail and Beeper.
- **Mark all as read**: one button in the inbox (✓✓) marks every chat of every account as read.
- Fixed (found in the code review): a message that was still sending, or failed, while you went to
  another chat now stays with its chat when you come back, instead of only showing a short note.
- **Gestures in the picture viewer**: swipe left or right for the next or previous picture (it follows your
  finger, and springs back at the first or last one), swipe down to close, pinch to zoom, double-tap to zoom
  in or back out, drag a zoomed picture around. On the computer a trackpad's sideways swipe moves between
  pictures too.
- **Sounds in chats**: a short sound when your message is sent (when WhatsApp has it; pictures, files, voice
  messages and stickers when you send them) and a soft tone when a message arrives in the chat you have
  open. They're DarkHub's own tones, and a setting: Settings → Notifications → *Sounds in chats* (computer)
  or Settings → *Sounds in chats* (phone). On by default.

## 2.5.1 (2026-12-03)

Computer and Android now share one version number. A full check of every corner of the chat screen (every
kind of message, delivery ticks, sending, replies, edits, deletions, reactions, keyboard shortcuts, the
picture viewer, voice messages, phone gestures) found and fixed these:

- **Sending, like WhatsApp**: your message shows at once with a clock, turns into ✓ when WhatsApp has it,
  and messages go out in order in the background, so a slow connection no longer holds up incoming
  messages. A message that can't be sent **stays**, marked *Not sent · tap to try again* (before, it
  disappeared with only a short note); its menu offers Try again, Copy and Remove.
- The picture viewer's top bar fits a phone screen.
- Fixed (Android 2.3.1 and the computer): **missing profile pictures** in the unified inbox. Pictures were
  only fetched for chats showing in each WhatsApp account's own list, which unified chat hides; the inbox now
  asks for the pictures of the chats on screen, and a picture that can't load shows the initial instead.
- Fixed: **messages WhatsApp itself doesn't show**. People you've blocked in WhatsApp (DarkHub now reads your
  block list) no longer appear, and nothing new from them is shown or notified; channel posts stay out of the
  chat list (WhatsApp keeps them in Updates); messages sent to you through a broadcast list go in your chat
  with the sender instead of a separate one.
- **Tell accounts apart** (Android 2.3.0): Accounts → *Edit* gives each account a **nickname** (Work, Personal…)
  and a **colour**, and turns its notifications on or off. In the unified inbox every chat shows a coloured
  tag with its account's nickname (also on the computer's unified chat list), the network badge takes the
  account's colour, and notifications say which account a message came through.
- **Settings tab on Android**: unified chat, the account tag on chats, Enter key sends, spacing in chats,
  colours (from your wallpaper or DarkHub green), text size, message text in notifications, Android's
  notification settings, and running in the background.
- **Material 3 on Android** (2.2.0): the inbox and chats follow Google's Material 3 design: a top app bar,
  a search bar, filter chips with a check mark, Material list items and badges, the navigation bar's pill
  indicator, a bottom sheet with a drag handle, snackbars, rounded message bubbles and message box.
  **Material You** colours come from your wallpaper (Android 12 and newer); the background stays pure black.
  The computer's chat list picks up the same shapes in its own theme colours.
- Android 2.1.2: a **back arrow** beside the chat's picture (it does what Android's Back does: with unified
  chat on, straight back to the all-in-one list). The same arrow shows in narrow windows on the computer.
- Android: **Microsoft Teams no longer sends you to "download the app"**: Teams, Slack, Discord, Messenger and
  Google Chat now open as their computer web apps (zoomed to fit, pinch to zoom), and Teams' sign-in pages
  (including teams.live.com for personal accounts) stay inside DarkHub.

## 2.1.1 (2026-12-03)

- **No more slowing down over time** (computer and phone). Opening a chat used to draw
  every stored message (up to 2,000, so it got slower as chats filled up): now the newest 150 are shown and
  *Show older messages* brings more, from what's already here first. A chat left open for hours keeps at
  most about 400 messages on screen. The chat list is rebuilt at most four times a second instead of after
  every message, and the chat store is written at most every 20 seconds instead of every few seconds.
- Fixed: during a burst of new messages the chat could stop following the newest one.
- **Unified chat** (a setting, like Beeper): on the computer, Settings → Appearance → *Unified chat* puts every
  account's chats in one list on the left, newest first, with search and filters, and the chat you pick on
  the right (WhatsApp pages then show only the conversation). On the phone it's on by default: Back from a
  chat returns to the one list; turn it off in Accounts to go back to each account's own list.
- **Faster phone app** : web accounts (Telegram, Teams, Slack…) load the first time you open
  them instead of all at start-up, so they no longer slow down the inbox and chats; chat-list updates,
  which come in bursts while chats sync, are gathered off the screen's thread and drawn once per frame
  (300 updates: about 3 seconds of stutter before, one redraw now); the inbox is only redrawn while it's
  on screen; rows out of view aren't drawn; the WhatsApp engine is built for speed again.
- Computer: the chat list is drawn once per frame too.

## 2.0.0 (2026-12-02)

- **Unified inbox on the computer** (like Beeper): the inbox button in the left bar now shows every chat
  of every account in one list, newest first, with search, filters (Unread, Groups, each account,
  Archived) and network badges. Right-click a chat to mark it read or unread, pin, mute or archive (synced
  with the phone). It's the same inbox as the Android app.
- **Reminders**: right-click (or long-press) a chat → *Remind me in an hour / this evening / tomorrow
  morning / next week*. A notification comes when it's due, and ⏰ marks the chat until then.
- **Backups with a password**: Settings → Accounts → *Back up…* can lock the file with a password
  (Argon2id and AES-256-GCM). Restoring asks for it.
- Fixed: restoring a backup removed the account's data before checking the file, so a wrong file
  could empty the account. It's now unpacked separately first and only swapped in when it's good.
- Android 2.0.0 (same version as the computer from now on).

## 1.6.0 (2026-12-02)

- **Emoji, done properly**: every current emoji (about 1,900, Unicode's full list) in the picker, with
  **search** ("heart", "thumbs", "party"…), **skin tones** (✋ button, remembered), arrow keys and Enter in the
  picker, **Ctrl+Shift+E** to open it with search, and **`:word` suggestions** while typing (`:joy` → 😂; ↑ ↓ and
  Enter or Tab). Newer emoji a phone can't draw are hidden instead of showing empty boxes. Colour emoji
  everywhere; @mention suggestions now work with the keyboard too.
- Chats: a **scroll-to-newest button** with a count of new messages, an **"N unread messages" line** when
  opening a chat, **voice message speed** (1× / 1.5× / 2×), and the next voice message plays by itself.
- Android: **long-press** a message for reactions and its menu, **swipe right to reply**, Enter makes a new
  line (the send button sends), the keyboard no longer pops up when opening a chat; **record voice messages**;
  **notifications per chat** with **Reply** typed right in the notification and **Mark as read**; DarkHub
  **stays connected in the background** (a quiet notification) and can ask Android not to pause it;
  **share** photos, videos, files and links from other apps to a chat; in the inbox, **long-press a chat** to
  mark read or unread, pin, mute or archive, plus **Groups** and **Archived** filters and an unread count.
- Fixed: the Android message box could open far too tall.
- Android: the download is now about 6.5 MB instead of 22 MB (one APK per processor type, an engine
  built for size); changing the phone's font size or language no longer starts a second WhatsApp
  connection; DarkHub installs on devices without a camera or microphone. Android 0.3.0.
- **ZapDark is now DarkHub.** Your accounts, settings and logins move over by themselves the first time
  DarkHub starts (start with the system is moved too).
- **DarkHub for Android, first preview**: a Beeper-style unified inbox with no chat server in between.
  Native WhatsApp runs on the phone itself (QR or phone code), with the desktop's chat screen made for
  phones; Telegram, Google Messages, Teams, Slack, Discord, Messenger, Instagram, Google Chat and Element
  open their web apps inside DarkHub. Notifications, unread badges, Back to close a chat.
- Android: linking WhatsApp starts with the **8-character phone code** (a phone can't scan its own QR code);
  tap the code to copy it. A ready-to-install APK is built into `dist/`.
- Fixed: a refreshing QR code pulled you out of typing your phone number or reading the code.
- Fixed: the Linux release build stopped on a package conflict (libunwind) on the build server.

## 1.5.0 (2026-12-02)

- Native WhatsApp: **create polls** (⋮ → Create poll…) and **Alt+↑ / Alt+↓** to move between chats.
- Fixed: many group pictures were missing. A lookup that failed (WhatsApp refuses bursts of requests) was
  saved as "no picture" for a week; now pictures are fetched one at a time, failures are retried after about
  30 minutes, communities' pictures are found too, and chats further down the list get theirs as you scroll.
- Fixed: in Teams, Ctrl+V (and Shift+Insert, right-click → Paste) didn't paste — e.g. on the sign-in page.
  Copy, cut, paste, select all and undo now go through the desktop clipboard, both ways.
- Native WhatsApp: **profile pictures**; **group details** (members, admins, description) from the chat
  header; **@mentions** in groups; **link previews**, **locations** (with a map link) and **contact cards**;
  **polls** with results and voting; **starred messages** (synced); **message info** (who got and read it);
  **disappearing messages** timer; **status updates**; **search across all chats**; **scheduled messages**
  (right-click the send button); **send stickers** you've received; Ctrl+B / Ctrl+I / Ctrl+Shift+X /
  Ctrl+Shift+M formatting; spell-checking; compact layout; **back up and restore** (Settings → Accounts).
- Notifications: **Reply** and **Mark as read** buttons; a **sound per account**.
- **App lock** with a PIN (Settings → Privacy): on start, after being away, or Ctrl+L.
- **All unread**: one list of unread chats from every account (inbox button in the left bar).
- Teams: right-click menu with copy, paste and links.
- Native WhatsApp: **pin, mute and archive chats** and **mark as read / unread** (right-click a chat), plus
  "Mark all as read" — synced with your phone; muted chats don't notify or count in the badge; archived chats
  sit in an "Archived" folder. **Forward** messages to up to five chats. **Record voice messages** with the
  microphone button (up to 15 minutes). **Ctrl+K** jumps to any chat by name.
- **Do not disturb**: quiet hours for notifications, in Settings → Notifications.
- Native WhatsApp: filter the chat list (All / Unread / Groups / People); what you type stays with each
  chat until you send it ("Draft:" in the list); search in a chat with Ctrl+F or 🔍 (Enter for older matches).
- Fixed: recently used emoji are now remembered (they are kept with the account).
- **Emoji reactions in native WhatsApp, like the phone**: a ☺ button beside every message, right-click a
  message for quick reactions (👍 ❤️ 😂 😮 😢 🙏) plus Reply / Copy / Edit / Delete, and "+" for every emoji in
  categories with "Recently used". Hover a reaction to see who chose it; click yours again to take it back.
  You get a notification when someone reacts to your message. Messages of only a few emoji show big, and the
  composer's emoji picker has the same categories.
- Fixed: a chat with photos now opens at the newest message (it stopped short while previews loaded).
- **Teams calls inside ZapDark on Linux**: a Teams account is now drawn by a built-in Chromium engine
  (CEF), right in ZapDark's window like every other account, so calls and meetings, microphone, camera
  and notifications work. Each account keeps its own sign-in. The system's engine (WebKitGTK) has no
  calling support, so it stays for the other accounts, which are lighter that way. Choose per account in
  Settings → Accounts: "Engine: automatic", "system" or "Chromium". Sign in to Teams once after updating.
- Fixed: the SQLite built into ZapDark no longer replaces the system's copy inside other libraries (it
  crashed Chromium and caused "database is locked" warnings from the web engine).
- Web accounts can use the microphone and camera (for example, recording voice messages in WhatsApp Web),
  subject to Settings → Permissions; the browser engine had them switched off.
- Teams: the repeating "You can't receive or make calls right now" box is closed and replaced by a short
  note with an "Open in browser" button. Calls can't run inside ZapDark on Linux because the system's
  browser engine (WebKitGTK) is built without calling support (WebRTC); chats are unaffected.

## 1.1.0 (2026-11-30)

- **Native WhatsApp inside ZapDark (Linux)**: a "WhatsApp (native)" account now links and chats right
  in ZapDark's window, with no browser and no separate program. Link by scanning a QR code or with an
  8-character code typed on your phone; the phone lists it under *Linked devices* by ZapDark's name.
  Chat list with search, conversations, sending text, unread badges and notifications (click one to
  open the chat). Built on the [whatsapp-rust](https://github.com/oxidezap/whatsapp-rust) library (MIT).
- Native WhatsApp shows contact names: names saved in your phone's contacts first, then group names,
  then the name people gave themselves (marked "~"), then the phone number. Chats WhatsApp keeps under a
  hidden id are matched to the phone number and joined with that person's other chat. Accounts linked
  earlier fetch their contact names once, by themselves.
- Group chats: @mentions read as names instead of numbers, group members who aren't in your contacts
  show the WhatsApp name from their earlier messages, and disappearing or view-once messages from the
  history are no longer skipped.
- "Log out and link again" and "Remove" on a native account also remove it from the phone's list.
- ZapFast is no longer included or started; the download is smaller and builds faster.
- Pictures taken with `--screenshot` no longer come out empty when the window is in the background.
- **Native WhatsApp, much more of it** (features from ZapFast): pictures and stickers inside the chat;
  documents open with one click or save to Downloads; send pictures and files
  (button, drag and drop, or paste); replies with quotes; reactions; edit and delete your own messages;
  delivery and read ticks; chats you read here show as read on your phone (and the other way round);
  "typing…"; *bold*, _italic_, ~strike~, `code` and clickable links; an emoji picker; "Load older
  messages" from the phone; and "Save chat as text file".
- Native WhatsApp plays videos and voice messages inside the chat (with seeking), shows photo previews at
  once, and opens pictures in a full-window viewer (arrow keys for the next/previous picture, Save, or
  "Open with another app"). Documents such as PDFs still open in your usual app.
- The picture viewer zooms: Ctrl + scroll wheel (towards the mouse), the − / + buttons or keys, 0 to fit,
  double-click; drag to move around. Ctrl + scroll up on a picture in the chat opens it zoomed.

### Known limitations

- Native WhatsApp: no calls, polls or voice recording yet. Use a regular WhatsApp account for those.
- Native WhatsApp is Linux-only for now; Windows and macOS ask you to use a regular WhatsApp account.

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
