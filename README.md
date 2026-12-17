# WspTerm

**A WhatsApp client for the terminal, built with Rust and Baileys.**

WspTerm is a terminal-based WhatsApp client with a keyboard-driven interface. It uses [Ratatui](https://github.com/ratatui/ratatui) for the TUI and [Baileys](https://github.com/WhiskeySockets/Baileys) as its WhatsApp connection bridge.

## Features

- Browse WhatsApp chats and conversations.
- Read and send messages.
- Search through chats.
- View WhatsApp statuses.
- Browse and send stickers.
- Customize chat and contact display names.
- Navigate using arrow keys or Vim-style bindings.
- Lightweight terminal interface.

## Built With

- [Rust](https://www.rust-lang.org/)
- [Ratatui](https://ratatui.rs/)
- [Crossterm](https://github.com/crossterm-rs/crossterm)
- [Node.js](https://nodejs.org/)
- [Baileys](https://github.com/WhiskeySockets/Baileys)

## Installation

Installation instructions and automated setup will be added soon.

For now, WspTerm is under active development.

## Keyboard Shortcuts

### Global

| Key | Action |
|---|---|
| `q` | Quit WspTerm |
| `Ctrl + C` | Quit WspTerm |
| `↑` / `k` | Move up |
| `↓` / `j` | Move down |
| `Enter` | Open selected item |
| `←` | Previous tab |
| `→` | Next tab |
| `/` | Search chats |
| `Esc` | Clear search or close the current screen |
| `e` | Edit contact or group display name |
| `Delete` / `Backspace` | Request chat deletion |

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
| `Tab` | Open sticker picker |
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

### Statuses

| Key | Action |
|---|---|
| `↑` / `↓` | Scroll status |
| `PageUp` / `PageDown` | Scroll eight lines |
| `←` / `→` | Change selected status |
| `Esc` | Close statuses |

### Message Commands

| Command | Action |
|---|---|
| `/sticker` | Open sticker picker |
| `/stickers` | Open sticker picker |
| `/sticker <path>` | Send an image as a sticker |

> **Note:** Sticker features are not available in WspTerm Lite.

## Project Status

WspTerm is a work in progress. Features, controls and installation instructions may change as development continues.

## License

License information will be added later.
