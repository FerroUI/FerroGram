# FerroGram

A Telegram client written in Rust with [FerroUI](https://github.com/wieslawsoltes/FerroUI). It runs in the
browser and on macOS, Linux and Windows, talks to Telegram directly and draws everything on the GPU.

**Open it:** https://ferroui.com/FerroGram/ &nbsp;·&nbsp; **With the demo workspace:** https://ferroui.com/FerroGram/?demo=1

There is no server between the client and Telegram. The protocol, its encryption and the sign-in are part of
this repository, and the session stays on the device.

## Sign in

Telegram asks every client for an API id of its own. Create one at https://my.telegram.org, under
*API development tools*, and enter the `api_id` and the `api_hash` on the first page. Then scan the QR code
with Telegram on a phone, or use a phone number or a bot token. Accounts with a second password are supported.

The demo workspace needs no account: its people and messages are invented, and nothing of it leaves the device.

## What it does

| | |
| :--- | :--- |
| **Chats** | Folders, also ones shared by a link, archive, pinned and muted chats, unread marks, drafts kept on all devices, search in all chats and in one, a background and a theme for a single chat, what is known about a stranger who writes, the bot that answers for a business, the export of a whole chat |
| **Saved Messages** | By the chats they came from, and by tags with names |
| **Messages** | Text with formatting and custom emoji, replies with quotes, edits, forwards, reactions, pins, links between messages, scheduled and silent messages, effects that play over a message, translation, who has read a message, checks of links that hide their address |
| **Media** | Photos and albums, video, voice messages with waveform and recording, music, files, GIFs, stickers that move, favorites, a search for stickers and sets. Photos can be cropped, turned and drawn on, voice messages shown as text, video messages made with the camera, and photos, videos and both kinds of messages sent to be seen once or for a few seconds. Files are pasted and dropped |
| **Stories** | Watching, reactions, posting and deleting, who has seen them, the ones that stay on a profile, with their albums and the ones that stand first, and the archive |
| **More content** | Polls and quizzes with who voted, checklists to finish together, contacts, places, dice, previews of links, also while writing, articles to read in place (Instant View) |
| **Bots** | Commands, keyboards and buttons, results in the input with `@name`, mini apps and games in a card over the chats, apps of bots in the menus |
| **Groups and channels** | Topics, comments, members, administrators, permissions, slow mode, invite links with their own rules, requests to join, allowed reactions, signatures, discussion groups, writing in the name of a channel, recent actions, creation and editing, similar channels, statistics with graphs, also of a post and of a story, sponsored messages |
| **Accounts** | Up to six on one device. One is connected, the others wait with their sessions |
| **People** | Contacts, profiles with their photos, blocking, groups in common, reports |
| **Notifications** | One for each chat or topic, with the picture of who wrote, answers and buttons; settings for every kind of chat, chat and topic; sounds of the account; a count on the icon |
| **Settings** | Profile, privacy, a passcode that locks the application, devices, connected websites, timers, the second password, storage, appearance and animations, an on-screen keyboard, language of translations, folders, stickers |
| **Previews** | Source code with colours, Markdown and PDF files open from the chat they are in |

Two panels stand beside the chats: the list on the left, the details on the right. Each one is pinned, waits at
the edge of the window or is hidden. Chats and documents open as tabs that can be moved, split and floated. On a
phone the same views are shown one at a time. What is typed goes into the chat in front, wherever the focus is,
and the keys are listed in Settings, under Shortcuts.

### Links

Links to Telegram open in the application, whether they begin with `https://t.me/` or with `tg://`: chats, messages,
topics, comments, stories and their albums, profiles, invitations, shared folders, sticker sets, the pages, apps and
games of bots, contacts and the chats of businesses. A link may bring words along. They are put where the user writes,
and the user sends them. A link that adds a bot to a group or a channel first says what the bot may do there. Links to
what this application does not have, such as payments and calls, open in the browser.

### Notifications

New messages, mentions, pinned messages, reactions, stories and contacts who join appear as notifications of the
system while another window or tab is in front, and as a banner inside of the window for the chats that are not
open. Each chat and each topic of a forum has one notification, which grows with new messages, changes when a
message is edited and goes away when it is deleted or when the chat is read, here or on another device. A muted
chat is silent, apart from a mention by somebody who is not muted. Silent and scheduled messages make no sound.

The settings of private chats, groups, channels, stories and reactions, the exceptions of single chats and topics,
and the sounds are kept in the Telegram account, so they are the same on all devices. What a notification may
show, the banners and the count on the icon are settings of the device.

| | Browser | Windows | macOS | Linux |
| :--- | :--- | :--- | :--- | :--- |
| Open the message, mark as read, mute for an hour | Yes | Yes | In a bundle | Yes |
| Answer in the notification | Not offered by browsers | Yes | In a bundle | In KDE Plasma |
| Count on the icon | Installed as an app | Yes | Yes | In docks that show one |

macOS shows notifications only for an application in a bundle, which `cargo run` does not make. See
[Build](#build).

In the browser notifications come while FerroGram is open in a tab, also one in the background. The ones that are
already shown keep working after the tab is closed: a press opens FerroGram at the message. New ones need a tab.
Telegram can send them to a closed page (`account.registerDevice`, token type 10), but Chrome, Edge and Safari
accept that only with the public key of the server that sends them, and the documentation of Telegram names none.

The demo workspace has a card in *Settings, Notifications and sounds* that lets messages, mentions, reactions and
stories arrive, so that all of this can be tried without an account.

### Sound and menus on the desktop

| | macOS | Windows | Linux |
| :--- | :--- | :--- | :--- |
| Voice messages, music and the tones of notifications | Yes | Yes | With GStreamer |
| Recording a voice message | Opus | AAC | Opus, with GStreamer |
| Making a video message with the camera | No | No | No |
| Menus, and questions such as before deleting | Of the system | Drawn | Drawn |

Video messages are made in Chrome, Edge and Safari, which write the kind of file that every application of Telegram
plays. Firefox does not. They are played everywhere.

On Linux sound and video need GStreamer 1.24 or later with its base and good plugins. Without them everything
else works. Recording on Windows and Linux has not been tried with a real microphone yet.

The menu of a message is drawn on every system, because it begins with the row of reactions, and
*Settings, Appearance* can turn the menus and questions of macOS off. A question with an option to tick is drawn too.

### For every eye

With *more contrast* set in the system, all text has a contrast of at least 7 to 1, and cards, messages and fields
have an edge. The text follows the size that is set in Windows, and every row grows with it. Both can be chosen in
*Settings, Appearance* too, up to one and a half times the usual size. Where the system asks for less motion,
nothing flies or grows. Buttons that show only a picture have a name for screen readers.

### The passcode

With a passcode the accounts on the device are encrypted with it. It locks by itself after the chosen time, or at once
with the lock beside the chats. Photos and files that were loaded stay in the cache of the device as they are.

### The export of a chat

The menu of a chat writes all of its messages, or those of the last week, month or year, into
one archive: as pages that open in any browser, or as data. Photos, videos, voice messages and files come with it,
up to the size that is chosen and 1 GB in all. What can be seen only once is left out, and a chat that forbids saving cannot be exported. The messages
are asked for page by page, with pauses, so a long chat takes its time and goes on while other chats are read.

### What it does not do

- Calls, group calls and live streams.
- Secret chats, which exist only between two devices.
- Payments of bots. They are shown, and open in Telegram.
- Stickers made of video move in browsers that play them with their alpha channel. Elsewhere they are shown as
  their still picture.
- In the browser, files above 500 MB, and notifications while no tab is open.

## Build

```bash
git clone --recurse-submodules https://github.com/FerroUI/FerroGram
cd FerroGram

# The desktop
cargo run --release -p ferrogram-desktop

# On Linux the video is built with the packages of GStreamer, and left out without them
sudo apt install libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev libgles-dev \
    gstreamer1.0-plugins-base gstreamer1.0-plugins-good

# FerroGram.app for macOS, in target/macos, signed for this computer only
scripts/bundle-macos.sh

# The site, in target/browser/ferrogram-browser
FERROUI_BROWSER_WORKSPACE=$PWD FerroUI/scripts/build-browser.sh ferrogram-browser --brotli
```

The tools for the browser are described in `FerroUI/docs/apps.md`. A build that has
`FERROGRAM_API_ID` and `FERROGRAM_API_HASH` in its environment starts with the QR code.

The address of the site takes the parameters `demo=1`, `theme=light` or `theme=dark`, `api_id` and `api_hash`.

### Checks

```bash
cargo test --workspace --exclude ferrogram-browser -- --test-threads=1
bash scripts/check-renderer.sh wasm32-unknown-emscripten
python3 scripts/check-hooks.py
node tests/browser-smoke.mjs target/browser/ferrogram-browser
```

`ferrogram-desktop --shot` draws any place of the interface to a picture without a window, for example:

```bash
cargo run --release -p ferrogram-desktop -- --shot chat.png --size=1440x900 --go=demo --go=chat:0 --go=info
```

## How it is made

| Crate | What it is |
| :--- | :--- |
| `ferrogram-mtproto` | MTProto 2.0: the exchange of keys, encrypted messages, the schema, the second password, QR codes |
| `ferrogram-core` | The model and its store, formatted text, search, and the demo workspace |
| `ferrogram-client` | The client: connections, sign-in, updates, files and every action, on top of a `Host` |
| `ferrogram-theme` | Colours, sizes and styles on the WinUI 3 theme |
| `ferrogram-controls` | Avatars, pictures, message text, lists, icons, and glyphs drawn with the fonts of the device |
| `ferrogram-dock` | The side panels and the tabs |
| `ferrogram-code`, `ferrogram-markdown` | The previews of source code and Markdown |
| `ferrogram-app` | The views |
| `ferrogram-desktop`, `ferrogram-browser` | The two hosts: sockets, storage, files, sound, video and notifications |

The views are declarative FerroUI components that read signals, so a change redraws only what shows it.
ProGPU draws them with Metal, Vulkan, Direct3D or WebGPU. In the browser the site brings the letters of most
European languages, and takes emoji and all other writing systems from the fonts of the device.

Every push to `main` is tested and deployed by [the workflow](.github/workflows/ci.yml).

## License

MIT, see [LICENSE](LICENSE). Third-party parts are listed in [NOTICE.md](NOTICE.md). FerroGram is an independent
client that uses the Telegram API. It is not made or endorsed by Telegram.
