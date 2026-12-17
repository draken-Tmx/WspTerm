# WspTerm

**A lightweight WhatsApp client for the terminal, built with Rust and Baileys.**

WspTerm is a keyboard-driven WhatsApp client that runs in your terminal. It uses [Ratatui](https://github.com/ratatui/ratatui) for the TUI and [Baileys](https://github.com/WhiskeySockets/Baileys) as its WhatsApp bridge.

## Why WspTerm?

WhatsApp Web is heavy, and Electron clients use hundreds of megabytes just to read a message. WspTerm stays out of your way: it starts in the terminal you already have open, works with the keyboard, and gives you two modes depending on what you need.

- **Normal mode** is for people who want a full terminal WhatsApp client: images, stickers and chat history without a browser tab.
- **Lite mode** is for people working in the terminal who just need to reply fast: messages only, no media downloads, no sticker sync and no image rendering.

No browser, no Electron, no account changes. Your WhatsApp session stays local in `bridge/auth-data/`.

## Features

- Browse chats and conversations from your WhatsApp account.
- Search chats and contacts with `/`.
- Read and send messages.
- Unread counters per chat and in the header, with automatic read receipts when opening a conversation and `u` to mark a chat unread.
- Desktop notifications for new messages in chats that are not open.
- Continuous synchronization with the linked phone (app-state refresh every 15 seconds plus full history sync requests), with a `Syncing...` / `Synced` indicator and message count in the header, and chats ordered by most recent message.
- Initial synchronization collects the full snapshot on a loading screen, backfills older chat history from the phone with on-demand history requests, and delivers all chats and messages at once instead of streaming them incrementally; later history sync batches are also flushed together.
- Send images with a graphical file chooser (`Ctrl+O` or `/image`).
- View received images and stickers inline when the terminal supports images.
- Browse and send stickers from your WhatsApp account.
- Customize chat display names.
- Delete chats with confirmation.
- Keyboard and Vim-style navigation.
- Two modes: **Normal** (full multimedia) and **Lite** (messages only).
- Lazy media loading with bounded caches: hundreds of stickers do not get loaded into memory at startup.

## Built With

- [Rust](https://www.rust-lang.org/)
- [Ratatui](https://ratatui.rs/)
- [Crossterm](https://github.com/crossterm-rs/crossterm)
- [ratatui-image](https://github.com/benjajaja/ratatui-image)
- [Node.js](https://nodejs.org/)
- [Baileys](https://github.com/WhiskeySockets/Baileys)

## Requirements

- Linux with a graphical session (for the image file chooser).
- Rust 1.85 or newer (the project uses the 2024 edition).
- Node.js 20 or newer and npm.
- `thunar` and `zenity` for the graphical image picker on Xfce (or `kdialog` on KDE).
- `notify-send` (`libnotify`) for desktop notifications.
- A terminal with image support for inline media:
  - VS Code integrated terminal: enable `terminal.integrated.enableImages`.
  - Kitty, WezTerm, iTerm2, foot, Ghostty, Konsole, or a Sixel-capable terminal.

## Installation

### Quick install

```bash
git clone https://github.com/draken-Tmx/WspTerm.git
cd WspTerm
chmod +x install.sh
./install.sh
```

`install.sh` checks for Node.js, npm, Rust, Thunar, Zenity and `notify-send`, installs missing packages with your system package manager when possible, installs the bridge dependencies, builds the release binary, and creates a `wspterm` launcher in `~/.local/bin`.

If `~/.local/bin` is not in your `PATH`, add it to your shell configuration:

```bash
export PATH="$HOME/.local/bin:$PATH"
```

Then run:

```bash
wspterm
```

You can also pass a mode directly to skip the mode selector:

```bash
wspterm --normal
wspterm --lite
```

### Manual installation

1. Install the dependencies.

   Arch Linux:

   ```bash
  sudo pacman -S --needed nodejs npm thunar zenity libnotify
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
   source "$HOME/.cargo/env"
   ```

   Debian / Ubuntu:

   ```bash
   sudo apt update
  sudo apt install -y nodejs npm thunar zenity libnotify-bin
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
   source "$HOME/.cargo/env"
   ```

   Make sure `node --version` reports 20 or newer. If your distribution ships an older version, install Node.js 20+ with your preferred version manager or NodeSource.

2. Install the bridge dependencies and build:

   ```bash
   cd WspTerm
   cd bridge && npm install && cd ..
   cargo build --release
   ```

3. Run WspTerm from the repository root:

   ```bash
   ./target/release/WspTerm
   ```

   WspTerm launches the Node bridge with relative paths from the repository root, so run the binary from there unless you use the installed `wspterm` launcher.

## First connection

1. Start WspTerm and choose **Normal** or **Lite**.
2. The linking screen shows a QR code.
3. On your phone open **WhatsApp → Linked devices → Link a device** and scan the QR.
4. The session is stored in `bridge/auth-data/`. On later runs WspTerm reconnects automatically.

To link a different account, stop WspTerm and remove or back up `bridge/auth-data/` before starting it again.

## Modes

| Mode | What it does |
|---|---|
| **Normal** | Full multimedia: images, stickers, inline previews and media downloads on demand. |
| **Lite** | Messages only: no media downloads, no sticker sync and no image rendering. Starts faster and uses less memory. |

Both modes use the same WhatsApp session and chat history. In Lite mode, the bridge skips sticker and media work entirely.

## Sending images

Open a conversation and use either:

- `Ctrl+O`
- `/image` to pick an image and send it.
- `/image <caption>` to pick an image and send it with a caption.

WspTerm opens the system file chooser for images (`png`, `jpg`, `jpeg`, `webp`), sends the selected image through the bridge, and shows it in the conversation. Images are only available in **Normal** mode.

> **Note about Thunar:** Thunar does not provide a file-chooser dialog or a way to return a selected file path to another process. WspTerm therefore uses the standard GTK file chooser (`zenity`, with `kdialog`/`yad` fallbacks), which is the dialog Xfce applications use. Thunar is still installed and used as the Xfce file manager; the picker opens the same GTK file dialog.

## Stickers

- Press `Tab` in a conversation or type `/stickers` to open the sticker picker.
- Stickers come from your linked WhatsApp account: favorites, recent stickers and stickers seen in chats.
- Stickers are downloaded lazily. Opening the picker lists already cached stickers immediately and syncs favorites/recent stickers in the background.
- In chat, stickers and images are loaded only when they are visible on screen. The TUI keeps a bounded LRU cache so hundreds of stickers do not stay in memory.
- Send a local image as a sticker with `/sticker <path>`.

## Keyboard Shortcuts

### Global

| Key | Action |
|---|---|
| `q` | Quit WspTerm |
| `Ctrl + C` | Quit WspTerm |
| `↑` / `k` | Move up |
| `↓` / `j` | Move down |
| `Enter` | Open selected item |
| `←` / `→` | Previous / next tab (Normal mode) |
| `/` | Search chats and contacts |
| `Esc` | Clear search or close the current screen |
| `e` | Edit chat display name |
| `u` | Mark selected chat as unread |
| `Delete` / `Backspace` | Request chat deletion (with confirmation) |

### Conversations

| Key | Action |
|---|---|
| `Esc` | Close conversation |
| `↑` / `↓` | Scroll one line |
| `PageUp` / `PageDown` | Scroll eight lines |
| `Home` | Go to the beginning |
| `End` | Go to the latest messages |
| `Enter` | Send message |
| `Shift + Enter` | Insert a new line |
| `Backspace` | Delete the previous character |
| `Tab` | Open sticker picker (Normal mode) |
| `Ctrl + O` | Pick and send an image (Normal mode) |
| `Ctrl + C` | Quit WspTerm |

### Stickers

| Key | Action |
|---|---|
| `↑` / `k` | Select previous sticker |
| `↓` / `j` | Select next sticker |
| `Enter` | Select and send sticker |
| `Esc` | Close sticker picker |

### Search

| Key | Action |
|---|---|
| Type | Enter search text |
| `Backspace` | Delete previous character |
| `Enter` | Finish search |
| `Esc` | Cancel search |

### Message Commands

| Command | Action |
|---|---|
| `/sticker` | Open sticker picker |
| `/stickers` | Open sticker picker |
| `/sticker <path>` | Send a local image as a sticker |
| `/image` | Pick and send an image |
| `/image <caption>` | Pick and send an image with a caption |

## VS Code integrated terminal

Inline images use the iTerm2 image protocol in VS Code. Enable image support in your settings:

```json
{
  "terminal.integrated.enableImages": true
}
```

Then reload the VS Code window or close and reopen the integrated terminal. Without this setting, WspTerm falls back to text labels and braille stickers.

## Data and configuration

| Path | Purpose |
|---|---|
| `bridge/auth-data/` | WhatsApp session credentials (ignored by git). |
| `bridge/data/snapshot.json` | Local chat/message cache (ignored by git). |
| `bridge/data/media/` | Downloaded images and stickers (ignored by git). |
| `bridge/data/stickers.json` | Cached sticker metadata (ignored by git). |
| `bridge/data/bridge.log` | Bridge log file (ignored by git). |
| `~/.config/wspterm/aliases.json` | Custom chat display names. |

## Troubleshooting

**The QR code does not appear.** Make sure Node.js 20+ is installed and run `cd bridge && npm install`.

**Images do not render in VS Code.** Enable `terminal.integrated.enableImages` and reopen the terminal.

**The image picker does not open.** Check that `zenity` (or `kdialog`) is installed and that `DISPLAY` or `WAYLAND_DISPLAY` is available in the terminal.

**Desktop notifications do not appear.** Check that `notify-send` is installed (`libnotify` on Arch, `libnotify-bin` on Debian/Ubuntu).

**The app does not start from another directory.** Run it from the repository root or use the `wspterm` launcher created by `install.sh`.

**Stickers are slow the first time.** Sticker files and previews are loaded on demand. The first preview of a sticker takes a few milliseconds to encode; cached previews are instant.

## Project Status

WspTerm is under active development. Features, controls and installation steps may change as development continues.

## License

License information will be added later.
