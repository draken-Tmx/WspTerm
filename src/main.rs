
mod stickers;
mod ui;
use ratatui::layout::Rect;
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{self, BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

use base64::{engine::general_purpose::STANDARD, Engine};

use crossterm::{
    event::{
        self, DisableMouseCapture, EnableMouseCapture,
        Event, KeyCode, KeyEventKind, KeyModifiers,
        MouseEventKind,
    },
    execute,
    terminal::{
        disable_raw_mode, enable_raw_mode,
        EnterAlternateScreen, LeaveAlternateScreen,
    },
};

use ratatui::{backend::CrosstermBackend, Terminal};
use ratatui_image::picker::{Picker, ProtocolType};
use ratatui_image::protocol::Protocol;
use ratatui_image::{FilterType, Resize};
use serde_json::{json, Value};

const STICKER_IMAGE_COLS: u16 = 18;
const STICKER_IMAGE_ROWS: u16 = 9;
const STICKER_PREVIEW_COLS: u16 = 22;
const STICKER_PREVIEW_ROWS: u16 = 11;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Chats,
    Estados,
    Llamadas,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Edition {
    Normal,
    Lite,
}

impl Tab {
    pub fn next(self) -> Self {
        match self {
            Self::Chats => Self::Estados,
            Self::Estados => Self::Llamadas,
            Self::Llamadas => Self::Chats,
        }
    }

    pub fn previous(self) -> Self {
        match self {
            Self::Chats => Self::Llamadas,
            Self::Estados => Self::Chats,
            Self::Llamadas => Self::Estados,
        }
    }
}
#[derive(Clone)]
pub struct Chat {
    pub id: String,
    pub name: String,
    pub pn_jid: Option<String>,
    explicit_name: Option<String>,
}

#[derive(Clone)]
pub struct Message {
    pub id: String,
    pub text: String,
    pub from_me: bool,
    pub timestamp: i64,
    pub status: u8,
}

#[derive(Clone)]
pub struct Status {
    pub id: String,
    pub sender_id: String,
    pub sender_name: String,
    pub text: String,
    pub timestamp: i64,
}

#[derive(Clone)]
pub struct StickerEntry {
    pub name: String,
    pub path: PathBuf,
    pub favorite: bool,
}

pub struct StickerPreview {
    pub protocol: Option<Protocol>,
    pub image: Option<stickers::StickerImage>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Home,
    Conversation,
    Linking,
    Status,
    Stickers,
}

pub struct App {
    pub edition: Edition,
    pub active_tab: Tab,
    pub screen: Screen,
    pub chats: Vec<Chat>,
    pub selected_chat: Option<usize>,
    pub selected_index: usize,
    pub search_active: bool,
    pub search_query: String,
    pub message_input: String,
    pub send_status: String,
    pub running: bool,
    pub messages: HashMap<String, Vec<Message>>,
    pub conversation_scroll: usize,
    pub qr_code: String,
    pub connection_status: String,
    pub statuses: Vec<Status>,
    pub selected_status: usize,
    pub status_scroll: usize,
    pub stickers: HashMap<String, stickers::StickerImage>,
    pub sticker_library: Vec<StickerEntry>,
    pub selected_sticker: usize,
    pub sticker_loading: bool,
    pub image_picker: Option<Picker>,
    pub sticker_protocols: HashMap<String, Protocol>,
    sticker_preview_cache: HashMap<PathBuf, StickerPreview>,
    pub pending_delete: Option<String>,
    contact_names: HashMap<String, String>,
    contact_numbers: HashMap<String, String>,
    chat_aliases: HashMap<String, String>,
    display_names: HashMap<String, String>,
    pub editing_display_name: bool,
    pub display_name_input: String,
    editing_chat_id: Option<String>,
}

impl App {
    pub fn new(edition:Edition) -> Self {
        Self {
            edition,
            active_tab: Tab::Chats,
            screen: Screen::Home,
            chats: Vec::new(),
            selected_chat: None,
            selected_index: 0,
            search_active: false,
            search_query: String::new(),
            message_input: String::new(),
            send_status: String::new(),
            running: true,
            messages: HashMap::new(),
            conversation_scroll: 0,
            qr_code: String::new(),
            connection_status: "Esperando conexión con WhatsApp...".to_string(),
            statuses: Vec::new(),
            selected_status: 0,
            status_scroll: 0,
            stickers: HashMap::new(),
            sticker_library: Vec::new(),
            selected_sticker: 0,
            sticker_loading: false,
            image_picker: None,
            sticker_protocols: HashMap::new(),
            sticker_preview_cache: HashMap::new(),
            pending_delete: None,
            contact_names: HashMap::new(),
            contact_numbers: HashMap::new(),
            chat_aliases: HashMap::new(),
            display_names: HashMap::new(),
            editing_display_name: false,
            display_name_input: String::new(),
            editing_chat_id: None,
        }
    }
    fn display_names_path() -> Option<PathBuf> {
        let home = std::env::var_os("HOME")?;
        Some(
            PathBuf::from(home)
                .join(".config")
                .join("wspterm")
                .join("aliases.json"),
        )
    }

    pub fn load_display_names(&mut self) {
        let Some(path) = Self::display_names_path() else {
            return;
        };

        let Ok(contents) = fs::read_to_string(path) else {
            return;
        };

        if let Ok(names) = serde_json::from_str::<HashMap<String, String>>(&contents) {
            self.display_names = names;
        }
    }

    fn save_display_names(&self) -> io::Result<()> {
        let path = Self::display_names_path()
            .ok_or_else(|| io::Error::other("No se encontró HOME"))?;

        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("Ruta de configuración inválida"))?;

        fs::create_dir_all(parent)?;

        let contents = serde_json::to_string_pretty(&self.display_names)
            .map_err(io::Error::other)?;

        fs::write(path, contents)
    }

    pub fn start_edit_display_name(&mut self) {
        let visible = self.visible_chat_indices();

        let Some(&chat_index) = visible.get(self.selected_index) else {
            return;
        };

        let Some(chat) = self.chats.get(chat_index) else {
            return;
        };

        let chat_id = chat.id.clone();
        let original_name = chat.name.clone();

        self.display_name_input = self
            .display_names
            .get(&chat_id)
            .cloned()
            .unwrap_or(original_name);

        self.editing_chat_id = Some(chat_id);
        self.editing_display_name = true;
    }

    pub fn cancel_edit_display_name(&mut self) {
        self.editing_display_name = false;
        self.display_name_input.clear();
        self.editing_chat_id = None;
    }

    pub fn confirm_edit_display_name(&mut self) {
        let Some(chat_id) = self.editing_chat_id.take() else {
            self.cancel_edit_display_name();
            return;
        };

        let name = self.display_name_input.trim().to_string();

        if name.is_empty() {
            self.display_names.remove(&chat_id);
        } else {
            self.display_names.insert(chat_id.clone(), name);
        }

        self.editing_display_name = false;
        self.display_name_input.clear();

        self.refresh_chat_names();

        let visible = self.visible_chat_indices();

        if let Some(index) = visible.iter().position(|&chat_index| {
            self.chats
                .get(chat_index)
                .is_some_and(|chat| chat.id == chat_id)
        }) {
            self.selected_index = index;
        }

        if let Err(error) = self.save_display_names() {
            self.send_status = format!("Error guardando alias: {error}");
        } else {
            self.send_status = "Nombre personalizado guardado".to_string();
        }
    }
    pub fn open_chat(&mut self) {
        let visible = self.visible_chat_indices();

        if visible.is_empty() {
            return;
        }

        self.selected_index = self.selected_index.min(visible.len() - 1);
        self.selected_chat = Some(visible[self.selected_index]);
        self.screen = Screen::Conversation;
        self.message_input.clear();
        self.send_status.clear();
        self.conversation_scroll = 0;
    }

    pub fn close_chat(&mut self) {
        if let Some(chat_index) = self.selected_chat {
            self.selected_index = self
                .visible_chat_indices()
                .iter()
                .position(|index| *index == chat_index)
                .unwrap_or(0);
        }

        self.screen = Screen::Home;
        self.selected_chat = None;
        self.message_input.clear();
        self.send_status.clear();
        self.conversation_scroll = 0;
    }

    pub fn scroll_conversation_up(&mut self, amount: usize) {
        self.conversation_scroll =
            self.conversation_scroll.saturating_add(amount);
    }

    pub fn scroll_conversation_down(&mut self, amount: usize) {
        self.conversation_scroll =
            self.conversation_scroll.saturating_sub(amount);
    }

    pub fn scroll_conversation_top(&mut self) {
        self.conversation_scroll = usize::MAX;
    }

    pub fn scroll_conversation_bottom(&mut self) {
        self.conversation_scroll = 0;
    }

    pub fn visible_chat_indices(&self) -> Vec<usize> {
        let query = self.search_query.trim().to_lowercase();

        if query.is_empty() {
            return self
                .chats
                .iter()
                .enumerate()
                .filter(|(_, chat)| {
                    !is_channel_jid(&chat.id)
                        && self
                            .messages
                            .get(&chat.id)
                            .is_some_and(|messages| !messages.is_empty())
                })
                .map(|(index, _)| index)
                .collect();
        }

        self.chats
            .iter()
            .enumerate()
            .filter(|(_, chat)| {
                !is_channel_jid(&chat.id)
                    && (chat.name.to_lowercase().contains(&query)
                        || chat.id.to_lowercase().contains(&query)
                        || chat
                            .pn_jid
                            .as_deref()
                            .is_some_and(|jid| jid.to_lowercase().contains(&query)))
            })
            .map(|(index, _)| index)
            .collect()
    }

    pub fn move_status_selection(&mut self, down: bool) {
        if self.statuses.is_empty() {
            self.selected_status = 0;
            return;
        }

        if self.selected_status >= self.statuses.len() {
            self.selected_status = self.statuses.len() - 1;
            return;
        }

        if down {
            self.selected_status =
                (self.selected_status + 1) % self.statuses.len();
        } else {
            self.selected_status = if self.selected_status == 0 {
                self.statuses.len() - 1
            } else {
                self.selected_status - 1
            };
        }

        self.status_scroll = 0;
    }

    pub fn open_status(&mut self) {
        if self.statuses.is_empty() {
            return;
        }

        self.selected_status =
            self.selected_status.min(self.statuses.len() - 1);
        self.status_scroll = 0;
        self.screen = Screen::Status;
    }

    pub fn close_status(&mut self) {
        self.screen = Screen::Home;
        self.status_scroll = 0;
    }

    pub fn selected_status(&self) -> Option<&Status> {
        self.statuses.get(self.selected_status)
    }

    pub fn scroll_status_up(&mut self, amount: usize) {
        self.status_scroll = self.status_scroll.saturating_add(amount);
    }

    pub fn scroll_status_down(&mut self, amount: usize) {
        self.status_scroll = self.status_scroll.saturating_sub(amount);
    }

    pub fn set_image_picker(&mut self, picker: Picker) {
        if self.edition == Edition::Lite {
            return;
        }
        let uses_protocol = !matches!(picker.protocol_type(), ProtocolType::Halfblocks);

        self.image_picker = Some(picker);

        if !uses_protocol {
            return;
        }

        self.stickers.clear();
        self.sticker_protocols.clear();

        let mut ids = Vec::new();

        for messages in self.messages.values() {
            for message in messages {
                if message.text.starts_with("[Sticker") && !ids.contains(&message.id) {
                    ids.push(message.id.clone());
                }
            }
        }

        for status in &self.statuses {
            if status.text.starts_with("[Sticker") && !ids.contains(&status.id) {
                ids.push(status.id.clone());
            }
        }

        for id in ids {
            self.load_sticker(&id);
        }

    }

    pub fn open_sticker_picker(&mut self) {
        if self.edition == Edition::Lite {
            return;
        }

        self.sticker_library.clear();
        self.selected_sticker = 0;
        self.sticker_loading = true;
        self.screen = Screen::Stickers;
    }

    pub fn close_sticker_picker(&mut self) {
        self.screen = Screen::Conversation;
    }

    pub fn move_sticker_selection(&mut self, down: bool) {
        if self.sticker_library.is_empty() {
            self.selected_sticker = 0;
            return;
        }

        if self.selected_sticker >= self.sticker_library.len() {
            self.selected_sticker = self.sticker_library.len() - 1;
        } else if down {
            self.selected_sticker =
                (self.selected_sticker + 1) % self.sticker_library.len();
        } else {
            self.selected_sticker = if self.selected_sticker == 0 {
                self.sticker_library.len() - 1
            } else {
                self.selected_sticker - 1
            };
        }

        self.refresh_sticker_preview();
    }

    pub fn selected_sticker_path(&self) -> Option<PathBuf> {
        self.sticker_library
            .get(self.selected_sticker)
            .map(|entry| entry.path.clone())
    }

    pub fn selected_sticker_preview_protocol(&self) -> Option<&Protocol> {
        let path = &self.sticker_library.get(self.selected_sticker)?.path;

        self.sticker_preview_cache
            .get(path)
            .and_then(|preview| preview.protocol.as_ref())
    }

    pub fn selected_sticker_preview_image(&self) -> Option<&stickers::StickerImage> {
        let path = &self.sticker_library.get(self.selected_sticker)?.path;

        self.sticker_preview_cache
            .get(path)
            .and_then(|preview| preview.image.as_ref())
    }

    fn refresh_sticker_preview(&mut self) {
        let Some(path) = self
            .sticker_library
            .get(self.selected_sticker)
            .map(|entry| entry.path.clone())
        else {
            return;
        };

        if self.sticker_preview_cache.contains_key(&path) {
            return;
        }

        if self.sticker_preview_cache.len() >= 160 {
            self.sticker_preview_cache.clear();
        }

        let mut preview = StickerPreview {
            protocol: None,
            image: None,
        };

        if let Some(picker) = &self.image_picker {
            if !matches!(picker.protocol_type(), ProtocolType::Halfblocks) {
                if let Some(image) = stickers::load_sticker_image(&path) {
                    if let Ok(protocol) = picker.new_protocol(
                        image,
                        Rect::new(0,0,STICKER_PREVIEW_COLS, STICKER_PREVIEW_ROWS),
                        Resize::Scale(Some(FilterType::Triangle)),
                    ) {
                        preview.protocol = Some(protocol);
                    }
                }
            }
        }

        if preview.protocol.is_none() {
            preview.image = stickers::decode_sticker_sized(&path, 60, 60);
        }

        self.sticker_preview_cache.insert(path, preview);
    }

    pub fn selected_chat(&self) -> Option<&Chat> {
        self.selected_chat.and_then(|index| self.chats.get(index))
    }

    pub fn selected_messages(&self) -> &[Message] {
        let Some(chat) = self.selected_chat() else {
            return &[];
        };

        self.messages
            .get(&chat.id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn request_delete_selected_chat(&mut self) {
        if self.active_tab != Tab::Chats {
            return;
        }

        self.send_status.clear();

        if let Some(chat) = self
            .visible_chat_indices()
            .get(self.selected_index)
            .and_then(|index| self.chats.get(*index))
        {
            self.pending_delete = Some(chat.id.clone());
        }
    }

    pub fn cancel_delete_chat(&mut self) {
        self.pending_delete = None;
    }

    pub fn pending_delete_chat(&self) -> Option<&Chat> {
        let id = self.pending_delete.as_deref()?;

        self.chats.iter().find(|chat| chat.id == id)
    }

    fn remove_chat(&mut self, chat_id: &str) {
        if self.pending_delete.as_deref() == Some(chat_id) {
            self.pending_delete = None;
        }
        self.display_names.remove(chat_id);
        let _ = self.save_display_names();

        self.messages.remove(chat_id);
        self.chats.retain(|chat| chat.id != chat_id);
        self.chat_aliases.retain(|_, id| id != chat_id);

        if self.selected_chat().is_none() {
            self.selected_chat = None;

            if self.screen == Screen::Conversation {
                self.screen = Screen::Home;
            }
        }

        let total = self.visible_chat_indices().len();

        self.selected_index = if total == 0 {
            0
        } else {
            self.selected_index.min(total - 1)
        };
    }

    pub fn move_selection(&mut self, down: bool) {
        self.send_status.clear();

        let total = self.visible_chat_indices().len();

        if total == 0 {
            self.selected_index = 0;
            return;
        }

        if self.selected_index >= total {
            self.selected_index = total - 1;
            return;
        }

        if down {
            self.selected_index = (self.selected_index + 1) % total;
        } else {
            self.selected_index = if self.selected_index == 0 {
                total - 1
            } else {
                self.selected_index - 1
            };
        }
    }

    fn handle_bridge_event(&mut self, event: Value) {
        let Some(event_type) = event.get("type").and_then(Value::as_str) else {
            return;
        };

        let Some(data) = event.get("data") else {
            return;
        };

        match event_type {
            "history" => {
                if let Some(contacts) = data.get("contacts") {
                    self.ingest_contacts(contacts);
                }

                if let Some(chats) = data.get("chats") {
                    self.ingest_chats(chats);
                }

                if let Some(messages) = data.get("messages") {
                    self.ingest_messages(messages);
                }
            }

            "chats.upsert" | "chats.update" => {
                self.ingest_chats(data);
            }

            "contacts.upsert" | "contacts.update" => {
                self.ingest_contacts(data);
            }

            "messages.upsert" => {
                if let Some(messages) = data.get("messages") {
                    self.ingest_messages(messages);
                } else {
                    self.ingest_messages(data);
                }
            }

            "messages.update" => {
                self.update_message_statuses(data);
            }

            "media.ready" => {
                if self.edition == Edition::Normal {
                    if let Some(id) = data.get("id").and_then(Value::as_str) {
                        self.load_sticker(id);
                    }
                }
            }

            "stickers.list" => {
                if self.edition == Edition::Lite{
                    return;
                }
                let Some(stickers) = data.get("stickers").and_then(Value::as_array) else {
                    return;
                };

                self.sticker_library = stickers
                    .iter()
                    .filter_map(|value| {
                        let path = PathBuf::from(
                            value.get("path").and_then(Value::as_str)?
                        );

                        if !path.is_file() {
                            return None;
                        }

                        let name = value
                            .get("name")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|name| !name.is_empty())
                            .unwrap_or("Sticker")
                            .to_string();

                        let favorite = value
                            .get("favorite")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);

                        Some(StickerEntry {
                            name,
                            path,
                            favorite,
                        })
                    })
                    .collect();

                self.sticker_loading = false;

                if self.sticker_library.is_empty() {
                    self.selected_sticker = 0;
                } else {
                    self.selected_sticker = self
                        .selected_sticker
                        .min(self.sticker_library.len() - 1);

                    if self.screen == Screen::Stickers {
                        self.refresh_sticker_preview();
                    }
                }
            }

            "delete.result" => {
                if data.get("ok").and_then(Value::as_bool) == Some(true) {
                    if let Some(chat_id) = data.get("chatId").and_then(Value::as_str) {
                        self.remove_chat(chat_id);
                    }

                    self.send_status = "Chat eliminado".to_string();
                } else {
                    let error = data
                        .get("error")
                        .and_then(Value::as_str)
                        .unwrap_or("No se pudo eliminar el chat");

                    self.send_status = format!("Error: {error}");
                }
            }

            "send.result" => {
                if data.get("ok").and_then(Value::as_bool) == Some(true) {
                    if let Some(message) = data.get("message") {
                        self.ingest_messages(&json!([message]));
                    }

                    self.send_status = "Mensaje enviado".to_string();
                } else {
                    let error = data
                        .get("error")
                        .and_then(Value::as_str)
                        .unwrap_or("No se pudo enviar el mensaje");

                    self.send_status = format!("Error: {error}");
                }
            }

            "qr" => {
                if let Some(code) = data.get("code").and_then(Value::as_str) {
                    self.qr_code = code.to_string();
                    self.connection_status =
                        "Escaneá el código QR desde WhatsApp".to_string();
                    self.screen = Screen::Linking;
                }
            }

            "connection" => {
                let status = data
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("");

                match status {
                    "connected" => {
                        self.qr_code.clear();
                        self.connection_status = "WhatsApp conectado".to_string();
                        self.screen = Screen::Home;
                    }

                    "disconnected" => {
                        self.connection_status =
                            "Conexión perdida. Esperando reconexión...".to_string();
                    }

                    _ => {}
                }
            }

            _ => {}
        }
    }

    fn update_message_statuses(&mut self, data: &Value) {
        let Some(updates) = data.as_array() else {
            return;
        };

        for item in updates {
            let Some(key) = item.get("key") else {
                continue;
            };

            let id = key
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("");

            if id.is_empty() {
                continue;
            }

            let status = item
                .get("update")
                .and_then(|update| update.get("status"))
                .and_then(parse_integer)
                .unwrap_or(0)
                .clamp(0, 5) as u8;

            if status == 0 {
                continue;
            }

            let remote_jid = key
                .get("remoteJid")
                .and_then(Value::as_str)
                .unwrap_or("");

            let remote_alt = key
                .get("remoteJidAlt")
                .and_then(Value::as_str)
                .unwrap_or("");

            let chat_id = self.chats.iter().find_map(|chat| {
                let aliases = [
                    chat.id.as_str(),
                    chat.pn_jid.as_deref().unwrap_or(""),
                ];

                aliases
                    .iter()
                    .any(|alias| {
                        !alias.is_empty()
                            && (normalize_jid(alias) == normalize_jid(remote_jid)
                                || normalize_jid(alias) == normalize_jid(remote_alt))
                    })
                    .then(|| chat.id.clone())
            });

            let Some(chat_id) = chat_id else {
                continue;
            };

            if let Some(messages) = self.messages.get_mut(&chat_id) {
                if let Some(message) = messages.iter_mut().find(|message| {
                    message.id == id && message.from_me
                }) {
                    message.status = message.status.max(status);
                }
            }
        }
    }

    fn ingest_messages(&mut self, data: &Value) {
        let Some(messages) = data.as_array() else {
            return;
        };

        for value in messages {
            let Some(key) = value.get("key") else {
                continue;
            };

            let remote_jid = key
                .get("remoteJid")
                .and_then(Value::as_str)
                .unwrap_or("");

            let remote_alt = key
                .get("remoteJidAlt")
                .and_then(Value::as_str)
                .unwrap_or("");

            if normalize_jid(remote_jid) == "status@broadcast" {
                self.ingest_status(key, value);
                continue;
            }

            if is_channel_jid(remote_jid) || is_channel_jid(remote_alt) {
                continue;
            }

            let Some(chat_id) = self.chats.iter().find_map(|chat| {
                let aliases = [
                    chat.id.as_str(),
                    chat.pn_jid.as_deref().unwrap_or(""),
                ];

                aliases
                    .iter()
                    .any(|alias| {
                        !alias.is_empty()
                            && (normalize_jid(alias) == normalize_jid(remote_jid)
                                || normalize_jid(alias) == normalize_jid(remote_alt))
                    })
                    .then(|| chat.id.clone())
            }) else {
                continue;
            };

            let Some(message_data) = value.get("message") else {
                continue;
            };

            let Some(text) = extract_message_text(message_data) else {
                continue;
            };

            let id = key
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();

            let from_me = key
                .get("fromMe")
                .and_then(Value::as_bool)
                .unwrap_or(false);

            let timestamp = value
                .get("messageTimestamp")
                .and_then(parse_integer)
                .unwrap_or(0);

            let status = value
                .get("status")
                .and_then(parse_integer)
                .unwrap_or(if from_me { 1 } else { 0 })
                .clamp(0, 5) as u8;

            let message = Message {
                id,
                text,
                from_me,
                timestamp,
                status,
            };

            if self.edition == Edition::Normal
                && message.text.starts_with("[Sticker")
            {
                self.load_sticker(&message.id);
            }

            let chat_messages = self.messages.entry(chat_id).or_default();

            if !message.id.is_empty() {
                if let Some(existing) = chat_messages.iter_mut().find(|existing| {
                    existing.id == message.id
                }) {
                    existing.status = existing.status.max(message.status);

                    if existing.text.is_empty() {
                        existing.text = message.text;
                    }

                    if existing.timestamp == 0 {
                        existing.timestamp = message.timestamp;
                    }

                    chat_messages.sort_by_key(|item| item.timestamp);
                    continue;
                }
            }

            chat_messages.push(message);
            chat_messages.sort_by_key(|item| item.timestamp);
        }
    }

    fn load_sticker(&mut self, id: &str) {
        if self.edition == Edition::Lite {
            return;
        }
        if id.is_empty()
            || self.stickers.contains_key(id)
            || self.sticker_protocols.contains_key(id)
        {
            return;
        }

        let path = stickers::media_path(id);

        if let Some(picker) = &self.image_picker {
            if !matches!(picker.protocol_type(), ProtocolType::Halfblocks) {
                if let Some(image) = stickers::load_sticker_image(&path) {
                    if let Ok(protocol) = picker.new_protocol(
                        image,
                        Rect::new(0,0,STICKER_IMAGE_COLS, STICKER_IMAGE_ROWS),
                        Resize::Scale(Some(FilterType::Lanczos3)),
                    ) {
                        self.sticker_protocols.insert(id.to_string(), protocol);
                        return;
                    }
                }
            }
        }

        if let Some(image) = stickers::decode_sticker(&path) {
            self.stickers.insert(id.to_string(), image);
        }
    }

    fn resolve_name(
        &self,
        id: &str,
        pn_jid: Option<&str>,
        explicit_name: Option<&str>,
    ) -> String {
        if let Some(name) = explicit_name.and_then(valid_name) {
            return name.to_string();
        }

        for alias in aliases_for(id, pn_jid) {
            if let Some(name) = self.contact_names.get(&alias) {
                return name.clone();
            }
        }

        for alias in aliases_for(id, pn_jid) {
            if let Some(number) = self.contact_numbers.get(&alias) {
                if let Some(name) = self.contact_names.get(number) {
                    return name.clone();
                }
            }
        }

        if let Some(pn) = pn_jid.filter(|value| is_phone_jid(value)) {
            return jid_label(pn);
        }

        if let Some(number) = self.contact_numbers.get(&normalize_jid(id)) {
            return jid_label(number);
        }

        jid_label(id)
    }

    fn ingest_chats(&mut self, data: &Value) {
        let Some(chats) = data.as_array() else {
            return;
        };

        for value in chats {
            let Some(id) = value.get("id").and_then(Value::as_str) else {
                continue;
            };

            if is_channel_jid(id) {
                continue;
            }

            let pn_jid = value
                .get("pnJid")
                .and_then(Value::as_str)
                .filter(|value| !value.trim().is_empty())
                .map(str::to_string);

            let explicit_name = ["name", "subject", "notify"]
                .iter()
                .find_map(|key| {
                    value.get(*key)
                        .and_then(Value::as_str)
                        .and_then(valid_name)
                        .map(str::to_string)
                });

            let incoming_aliases = aliases_for(id, pn_jid.as_deref());
            let existing_id = incoming_aliases
                .iter()
                .find_map(|alias| self.chat_aliases.get(alias).cloned());

            let target_id = if let Some(existing_id) = existing_id {
                if let Some(existing) = self
                    .chats
                    .iter_mut()
                    .find(|chat| chat.id == existing_id)
                {
                    if pn_jid.is_some() {
                        existing.pn_jid = pn_jid.clone();
                    }

                    if explicit_name.is_some() {
                        existing.explicit_name = explicit_name.clone();
                    }
                }

                existing_id
            } else {
                let name = self.resolve_name(
                    id,
                    pn_jid.as_deref(),
                    explicit_name.as_deref(),
                );

                self.chats.push(Chat {
                    id: id.to_string(),
                    name,
                    pn_jid: pn_jid.clone(),
                    explicit_name,
                });

                id.to_string()
            };

            for alias in incoming_aliases {
                self.chat_aliases.insert(alias, target_id.clone());
            }

            for alias in aliases_for(&target_id, pn_jid.as_deref()) {
                self.chat_aliases.insert(alias, target_id.clone());
            }
        }

        self.refresh_chat_names();
    }

    fn ingest_contacts(&mut self, data: &Value) {
        let Some(contacts) = data.as_array() else {
            return;
        };

        for contact in contacts {
            let Some(id) = contact.get("id").and_then(Value::as_str) else {
                continue;
            };

            if is_channel_jid(id) {
                continue;
            }

            let phone_number = contact
                .get("phoneNumber")
                .and_then(Value::as_str)
                .filter(|value| !value.trim().is_empty());

            let lid = contact
                .get("lid")
                .and_then(Value::as_str)
                .filter(|value| !value.trim().is_empty());

            let mut aliases = HashSet::new();

            add_alias(&mut aliases, id);

            if let Some(lid) = lid {
                add_alias(&mut aliases, lid);
            }

            if let Some(phone) = phone_number {
                add_alias(&mut aliases, phone);
            }

            let number = phone_number
                .filter(|value| is_phone_jid(value))
                .or_else(|| {
                    if is_phone_jid(id) {
                        Some(id)
                    } else {
                        None
                    }
                });

            let normalized_number = number.map(normalize_jid);

            if let Some(number) = &normalized_number {
                for alias in &aliases {
                    self.contact_numbers.insert(
                        alias.clone(),
                        number.clone(),
                    );
                }
            }

            let name = ["name", "notify", "verifiedName"]
                .iter()
                .find_map(|key| {
                    contact.get(*key)
                        .and_then(Value::as_str)
                        .and_then(valid_name)
                        .map(str::to_string)
                });

            if let Some(name) = &name {
                for alias in &aliases {
                    self.contact_names.insert(alias.clone(), name.clone());
                }
            }

            let exists = aliases
                .iter()
                .any(|alias| self.chat_aliases.contains_key(alias));

            if !exists {
                let chat_id = lid
                    .map(normalize_jid)
                    .unwrap_or_else(|| normalize_jid(id));

                if !chat_id.is_empty() {
                    let pn_jid = normalized_number.clone();
                    let resolved_name = self.resolve_name(
                        &chat_id,
                        pn_jid.as_deref(),
                        name.as_deref(),
                    );

                    self.chats.push(Chat {
                        id: chat_id.clone(),
                        name: resolved_name,
                        pn_jid: pn_jid.clone(),
                        explicit_name: name,
                    });

                    for alias in aliases {
                        self.chat_aliases.insert(alias, chat_id.clone());
                    }

                    for alias in aliases_for(&chat_id, pn_jid.as_deref()) {
                        self.chat_aliases.insert(alias, chat_id.clone());
                    }
                }
            }
        }

        self.refresh_chat_names();
    }

    fn refresh_chat_names(&mut self) {
        let resolved: Vec<(String, String)> = self.chats
            .iter()
            .map(|chat| {
                let original_name = self.resolve_name(
                    &chat.id,
                    chat.pn_jid.as_deref(),
                    chat.explicit_name.as_deref(),
                );

                let name = self
                    .display_names
                    .get(&chat.id)
                    .cloned()
                    .unwrap_or(original_name);

                (chat.id.clone(), name)
            })
            .collect();

        for chat in &mut self.chats {
            if let Some((_, name)) = resolved.iter().find(|(id, _)| id == &chat.id) {
                chat.name = name.clone();
            }
        }

    }
    fn ingest_status(&mut self, key: &Value, value: &Value) {
        let Some(message) = value.get("message") else {
            return;
        };

        let Some(text) = extract_message_text(message) else {
            return;
        };

        let id = key
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        let from_me = key
            .get("fromMe")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let mut sender_id = key
            .get("participant")
            .and_then(Value::as_str)
            .or_else(|| key.get("participantAlt").and_then(Value::as_str))
            .unwrap_or("")
            .to_string();

        if sender_id.is_empty() && from_me {
            sender_id = "me".to_string();
        }

        let sender_name = if sender_id == "me" {
            "Yo".to_string()
        } else {
            self.resolve_name(&sender_id, None, None)
        };

        let timestamp = value
            .get("messageTimestamp")
            .and_then(parse_integer)
            .unwrap_or(0);

        if text.starts_with("[Sticker") {
            self.load_sticker(&id);
        }

        if !id.is_empty() {
            if let Some(existing) = self.statuses.iter_mut().find(|status| {
                status.id == id
            }) {
                if existing.text.is_empty() {
                    existing.text = text;
                }

                if existing.timestamp == 0 {
                    existing.timestamp = timestamp;
                }

                if !sender_id.is_empty() {
                    existing.sender_id = sender_id;
                    existing.sender_name = sender_name;
                }

                self.sort_statuses();
                return;
            }
        }

        self.statuses.push(Status {
            id,
            sender_id,
            sender_name,
            text,
            timestamp,
        });

        self.sort_statuses();
    }

    fn sort_statuses(&mut self) {
        self.statuses.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));

        if self.statuses.is_empty() {
            self.selected_status = 0;
        } else {
            self.selected_status =
                self.selected_status.min(self.statuses.len() - 1);
        }
    

    }
}

fn parse_integer(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_u64().and_then(|number| i64::try_from(number).ok()))
        .or_else(|| value.as_str().and_then(|text| text.parse::<i64>().ok()))
}

fn unwrap_message(message: &Value) -> &Value {
    for key in [
        "ephemeralMessage",
        "viewOnceMessage",
        "viewOnceMessageV2",
        "viewOnceMessageV2Extension",
        "documentWithCaptionMessage",
        "editedMessage",
        "deviceSentMessage",
    ] {
        if let Some(inner) = message
            .get(key)
            .and_then(|value| value.get("message"))
        {
            return unwrap_message(inner);
        }
    }

    message
}

fn with_caption(label: &str, content: &Value) -> String {
    let caption = content
        .get("caption")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|caption| !caption.is_empty());

    match caption {
        Some(caption) => format!("{label} {caption}"),
        None => label.to_string(),
    }
}

fn extract_message_text(message: &Value) -> Option<String> {
    let message = unwrap_message(message);

    if let Some(text) = message
        .get("conversation")
        .and_then(Value::as_str)
    {
        return Some(text.to_string());
    }

    if let Some(text) = message
        .get("extendedTextMessage")
        .and_then(|value| value.get("text"))
        .and_then(Value::as_str)
    {
        return Some(text.to_string());
    }

    if let Some(sticker) = message.get("stickerMessage") {
        let animated = sticker
            .get("isAnimated")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        return Some(
            if animated {
                "[Sticker animado]"
            } else {
                "[Sticker]"
            }
            .to_string(),
        );
    }

    if let Some(content) = message.get("imageMessage") {
        return Some(with_caption("[Imagen]", content));
    }

    if let Some(content) = message.get("videoMessage") {
        return Some(with_caption("[Video]", content));
    }

    if message.get("audioMessage").is_some() {
        return Some("[Audio]".to_string());
    }

    if let Some(content) = message.get("documentMessage") {
        return Some(with_caption("[Documento]", content));
    }

    None
}

fn is_channel_jid(value: &str) -> bool {
    let normalized = normalize_jid(value);
    normalized.ends_with("@newsletter") || normalized.ends_with("@broadcast")
}

fn add_alias(aliases: &mut HashSet<String>, value: &str) {
    let normalized = normalize_jid(value);

    if !normalized.is_empty() {
        aliases.insert(normalized);
    }
}

fn aliases_for(id: &str, pn_jid: Option<&str>) -> Vec<String> {
    let mut aliases = vec![normalize_jid(id)];

    if let Some(pn) = pn_jid {
        let normalized = normalize_jid(pn);

        if !normalized.is_empty() {
            aliases.push(normalized);
        }
    }

    aliases
}

fn normalize_jid(value: &str) -> String {
    let value = value.trim();

    if let Some((local, domain)) = value.split_once('@') {
        let local = local.split(':').next().unwrap_or(local);
        format!("{}@{}", local, domain.to_lowercase())
    } else {
        value.to_string()
    }
}

fn valid_name(name: &str) -> Option<&str> {
    let name = name.trim();

    if name.is_empty()
        || name.contains("@lid")
        || name.contains("@s.whatsapp.net")
    {
        None
    } else {
        Some(name)
    }
}

fn is_phone_jid(value: &str) -> bool {
    let normalized = normalize_jid(value);

    let Some((local, domain)) = normalized.split_once('@') else {
        return false;
    };

    domain == "s.whatsapp.net"
        && !local.is_empty()
        && local.chars().all(|c| c.is_ascii_digit())
}

fn jid_label(id: &str) -> String {
    if is_phone_jid(id) {
        return normalize_jid(id)
            .split('@')
            .next()
            .unwrap_or(id)
            .to_string();
    }

    if id.ends_with("@g.us") {
        return "Grupo".to_string();
    }

    "Contacto".to_string()
}

fn load_snapshot(app: &mut App) -> io::Result<()> {
    let contents = match fs::read_to_string("bridge/data/snapshot.json") {
        Ok(contents) => contents,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };

    let snapshot: Value = serde_json::from_str(&contents)
        .map_err(|error| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Snapshot JSON inválido: {error}"),
            )
        })?;

    if let Some(contacts) = snapshot.get("contacts") {
        app.ingest_contacts(contacts);
    }

    if let Some(chats) = snapshot.get("chats") {
        app.ingest_chats(chats);
    }

    if let Some(messages) = snapshot.get("messages") {
        app.ingest_messages(messages);
    }

    Ok(())
}

fn start_bridge(edition: Edition) -> io::Result<(Child, Receiver<Value>, ChildStdin)> {
    fs::create_dir_all("bridge/data")?;

    let log_file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open("bridge/data/bridge.log")?;

    let mut child = Command::new("node")
        .arg("index-test.js")
        .current_dir("bridge")
        .env(
            "WSPTERM_LITE",
            if edition == Edition::Lite { "1" } else { "0" },
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::from(log_file))
        .spawn()?;

    let stdout = child.stdout.take().ok_or_else(|| {
        io::Error::other("No se pudo capturar stdout del bridge")
    })?;

    let stdin = child.stdin.take().ok_or_else(|| {
        io::Error::other("No se pudo abrir stdin del bridge")
    })?;

    let (tx, rx) = mpsc::channel();

    thread::spawn(move || {
        let reader = BufReader::new(stdout);

        for line in reader.lines() {
            let Ok(line) = line else {
                break;
            };

            if let Ok(value) = serde_json::from_str::<Value>(&line) {
                if tx.send(value).is_err() {
                    break;
                }
            }
        }
    });

    Ok((child, rx, stdin))
}

fn send_message(
    stdin: &mut ChildStdin,
    chat_id: &str,
    text: &str,
) -> io::Result<()> {
    let command = json!({
        "type": "send",
        "data": {
            "chatId": chat_id,
            "text": text,
        }
    });

    serde_json::to_writer(&mut *stdin, &command)
        .map_err(io::Error::other)?;

    stdin.write_all(b"\n")?;
    stdin.flush()?;

    Ok(())
}

fn request_stickers(stdin: &mut ChildStdin) -> io::Result<()> {
    let command = json!({
        "type": "stickers.request",
        "data": {}
    });

    serde_json::to_writer(&mut *stdin, &command)
        .map_err(io::Error::other)?;

    stdin.write_all(b"\n")?;
    stdin.flush()?;

    Ok(())
}

fn delete_chat(stdin: &mut ChildStdin, chat_id: &str) -> io::Result<()> {
    let command = json!({
        "type": "deleteChat",
        "data": {
            "chatId": chat_id,
        }
    });

    serde_json::to_writer(&mut *stdin, &command)
        .map_err(io::Error::other)?;

    stdin.write_all(b"\n")?;
    stdin.flush()?;

    Ok(())
}

fn send_sticker(
    stdin: &mut ChildStdin,
    chat_id: &str,
    data: &str,
) -> io::Result<()> {
    let command = json!({
        "type": "sendSticker",
        "data": {
            "chatId": chat_id,
            "data": data,
        }
    });

    serde_json::to_writer(&mut *stdin, &command)
        .map_err(io::Error::other)?;

    stdin.write_all(b"\n")?;
    stdin.flush()?;

    Ok(())
}



fn select_edition() -> io::Result<Option<Edition>> {
    let mut stdout = io::stdout();
    let mut selected = 0usize;

    enable_raw_mode()?;

    let result = (|| -> io::Result<Option<Edition>> {
        loop {
            write!(stdout, "\x1b[2J\x1b[H")?;

            write!(stdout, "WspTerm\r\n")?;
            write!(stdout, "--------------------\r\n")?;
            write!(stdout, "Seleccioná una edición:\r\n\r\n")?;

            if selected == 0 {
                write!(stdout, "  > WspTerm Normal\r\n")?;
            } else {
                write!(stdout, "    WspTerm Normal\r\n")?;
            }

            write!(stdout, "    Stickers y multimedia\r\n\r\n")?;

            if selected == 1 {
                write!(stdout, "  > WspTerm Lite\r\n")?;
            } else {
                write!(stdout, "    WspTerm Lite\r\n")?;
            }

            write!(stdout, "    Solo mensajes\r\n")?;
            write!(stdout, "    Sin descargas ni multimedia\r\n\r\n")?;

            write!(stdout, "--------------------\r\n")?;
            write!(stdout, "  ↑ / ↓  Moverse\r\n")?;
            write!(stdout, "  ENTER  Seleccionar\r\n")?;
            write!(stdout, "  Q/ESC  Salir\r\n")?;

            stdout.flush()?;

            if event::poll(Duration::from_millis(100))? {
                if let Event::Key(key) = event::read()? {
                    if key.kind != KeyEventKind::Press {
                        continue;
                    }

                    match key.code {
                        KeyCode::Up | KeyCode::Char('k') => {
                            selected = 0;
                        }

                        KeyCode::Down | KeyCode::Char('j') => {
                            selected = 1;
                        }

                        KeyCode::Enter => {
                            return Ok(Some(if selected == 0 {
                                Edition::Normal
                            } else {
                                Edition::Lite
                            }));
                        }

                        KeyCode::Char('q')
                        | KeyCode::Char('Q')
                        | KeyCode::Esc => {
                            return Ok(None);
                        }

                        _ => {}
                    }
                }
            }
        }
    })();

    disable_raw_mode()?;

    write!(stdout, "\x1b[2J\x1b[H")?;
    stdout.flush()?;

    result
}

fn main() -> io::Result<()> {
    let Some(edition) = select_edition()? else {
        return Ok(());
    };

    let mut app = App::new(edition);

    load_snapshot(&mut app)?;
    app.load_display_names();
    app.refresh_chat_names();

    let (mut bridge, bridge_rx, mut bridge_stdin) = start_bridge(edition)?;

    enable_raw_mode()?;

    let mut stdout = io::stdout();

    execute!(
        stdout,
        EnterAlternateScreen,
        EnableMouseCapture
    )?;
    if edition == Edition::Normal {
        let is_vscode = std::env::var("TERM_PROGRAM")
            .is_ok_and(|value| value == "vscode");

        let mut picker = Picker::from_query_stdio()
            .unwrap_or_else(|_| Picker::halfblocks());

        if is_vscode {
            picker.set_protocol_type(ProtocolType::Iterm2);
        }

        app.set_image_picker(picker);
    }

    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    let mut dirty = true;
    let mut last_draw = Instant::now();

    while app.running {
        while let Ok(bridge_event) = bridge_rx.try_recv() {
            app.handle_bridge_event(bridge_event);
            dirty = true;
        }

        if dirty || last_draw.elapsed() >= Duration::from_secs(30) {
            terminal.draw(|frame| ui::render(frame, &app))?;
            dirty = false;
            last_draw = Instant::now();
        }

        if event::poll(Duration::from_millis(100))? {
            let event = event::read()?;
            dirty = true;

            match event {
                Event::Mouse(mouse) if app.screen == Screen::Conversation => {
                    match mouse.kind {
                        MouseEventKind::ScrollUp => {
                            app.scroll_conversation_up(3);
                        }

                        MouseEventKind::ScrollDown => {
                            app.scroll_conversation_down(3);
                        }

                        _ => {}
                    }
                }

                Event::Key(key) => {
                    if key.kind != KeyEventKind::Press {
                        continue;
                    }

                    if key.modifiers.contains(KeyModifiers::CONTROL)
                        && key.code == KeyCode::Char('c')
                    {
                        app.running = false;
                        continue;
                    }
                    if app.editing_display_name {
                        match key.code {
                            KeyCode::Enter => {
                                app.confirm_edit_display_name();
                            }

                            KeyCode::Esc => {
                                app.cancel_edit_display_name();
                            }

                            KeyCode::Backspace => {
                                app.display_name_input.pop();
                            }

                            KeyCode::Char(c)
                                if !key.modifiers.contains(KeyModifiers::CONTROL)
                                    && !key.modifiers.contains(KeyModifiers::ALT) =>
                            {
                                app.display_name_input.push(c);
                            }

                            _ => {}
                        }

                        continue;
                    }

                    if app.pending_delete.is_some() {
                        match key.code {
                            KeyCode::Enter
                            | KeyCode::Char('y')
                            | KeyCode::Char('Y')
                            | KeyCode::Char('s')
                            | KeyCode::Char('S') => {
                                if let Some(chat_id) = app.pending_delete.take() {
                                    match delete_chat(&mut bridge_stdin, &chat_id) {
                                        Ok(()) => {
                                            app.send_status =
                                                "Eliminando chat...".to_string();
                                        }

                                        Err(error) => {
                                            app.pending_delete = Some(chat_id);
                                            app.send_status = format!(
                                                "Error escribiendo al bridge: {error}"
                                            );
                                        }
                                    }
                                }
                            }

                            KeyCode::Esc
                            | KeyCode::Char('n')
                            | KeyCode::Char('N') => {
                                app.cancel_delete_chat();
                                app.send_status.clear();
                            }

                            _ => {}
                        }

                        continue;
                    }

                    if app.search_active {
                        match key.code {
                            KeyCode::Esc => {
                                app.search_active = false;
                                app.search_query.clear();
                                app.selected_index = 0;
                            }

                            KeyCode::Enter => {
                                app.search_active = false;
                            }

                            KeyCode::Backspace => {
                                app.search_query.pop();
                                app.selected_index = 0;
                            }

                            KeyCode::Char(c)
                                if !key.modifiers.contains(KeyModifiers::CONTROL)
                                    && !key.modifiers.contains(KeyModifiers::ALT) =>
                            {
                                app.search_query.push(c);
                                app.selected_index = 0;
                            }

                            _ => {}
                        }

                        continue;
                    }

                    if app.screen == Screen::Stickers {
                        if app.edition == Edition::Lite {
                            app.screen = Screen::Conversation;
                            continue;
                        }

                        match key.code {
                            KeyCode::Esc => {
                                app.close_sticker_picker();
                            }

                            KeyCode::Up | KeyCode::Char('k') => {
                                app.move_sticker_selection(false);
                            }

                            KeyCode::Down | KeyCode::Char('j') => {
                                app.move_sticker_selection(true);
                            }

                            KeyCode::Enter => {
                                let Some(path) = app.selected_sticker_path() else {
                                    continue;
                                };

                                let Some(chat_id) = app.selected_chat()
                                    .map(|chat| chat.id.clone())
                                else {
                                    app.close_sticker_picker();
                                    app.send_status =
                                        "No hay un chat seleccionado".to_string();
                                    continue;
                                };

                                let bytes = match stickers::prepare_sticker(&path) {
                                    Ok(bytes) => bytes,
                                    Err(error) => {
                                        app.close_sticker_picker();
                                        app.send_status = format!("Error: {error}");
                                        continue;
                                    }
                                };

                                let encoded = STANDARD.encode(bytes);

                                match send_sticker(&mut bridge_stdin, &chat_id, &encoded) {
                                    Ok(()) => {
                                        app.close_sticker_picker();
                                        app.message_input.clear();
                                        app.send_status = "Enviando sticker...".to_string();
                                    }
                                    Err(error) => {
                                        app.close_sticker_picker();
                                        app.send_status =
                                            format!("Error escribiendo al bridge: {error}");
                                    }
                                }
                            }

                            _ => {}
                        }

                        continue;
                    }

                    if app.screen == Screen::Status {
                        match key.code {
                            KeyCode::Esc => {
                                app.close_status();
                            }

                            KeyCode::Up => {
                                app.scroll_status_up(1);
                            }

                            KeyCode::Down => {
                                app.scroll_status_down(1);
                            }

                            KeyCode::PageUp => {
                                app.scroll_status_up(8);
                            }

                            KeyCode::PageDown => {
                                app.scroll_status_down(8);
                            }

                            KeyCode::Left => {
                                app.move_status_selection(false);
                            }

                            KeyCode::Right => {
                                app.move_status_selection(true);
                            }

                            _ => {}
                        }

                        continue;
                    }

                    if app.screen == Screen::Linking {
                        match key.code {
                            KeyCode::Esc => {
                                app.screen = Screen::Home;
                            }

                            KeyCode::Char('q') => {
                                app.running = false;
                            }

                            _ => {}
                        }

                        continue;
                    }

                    if app.screen == Screen::Conversation {
                        match key.code {
                            KeyCode::Esc => {
                                app.close_chat();
                            }

                            KeyCode::Up => {
                                app.scroll_conversation_up(1);
                            }

                            KeyCode::Down => {
                                app.scroll_conversation_down(1);
                            }

                            KeyCode::PageUp => {
                                app.scroll_conversation_up(8);
                            }

                            KeyCode::PageDown => {
                                app.scroll_conversation_down(8);
                            }

                            KeyCode::Home => {
                                app.scroll_conversation_top();
                            }

                            KeyCode::End => {
                                app.scroll_conversation_bottom();
                            }

                            KeyCode::Tab => {
                                if app.edition == Edition::Lite {
                                    app.send_status =
                                        "Los stickers no están disponibles en WspTerm Lite".to_string();
                                    continue;
                                }

                                match request_stickers(&mut bridge_stdin) {
                                    Ok(()) => app.open_sticker_picker(),
                                    Err(error) => {
                                        app.send_status =
                                            format!("Error pidiendo stickers: {error}");
                                    }
                                }
                            }

                            KeyCode::Enter => {
                                if key.modifiers.contains(KeyModifiers::SHIFT) {
                                    app.message_input.push('\n');
                                    app.send_status.clear();
                                } else {
                                    let text = app.message_input.trim().to_string();

                                    if text.is_empty() {
                                        continue;
                                    }

                                    if text == "/sticker" || text == "/stickers" {
                                        if app.edition == Edition::Lite {
                                            app.send_status =
                                                "Los stickers no están disponibles en WspTerm Lite".to_string();
                                            continue;
                                        }

                                        app.message_input.clear();
                                        app.send_status.clear();

                                        match request_stickers(&mut bridge_stdin) {
                                            Ok(()) => app.open_sticker_picker(),
                                            Err(error) => {
                                                app.send_status =
                                                    format!("Error pidiendo stickers: {error}");
                                            }
                                        }

                                        continue;
                                    }

                                    let Some(chat_id) = app.selected_chat()
                                        .map(|chat| chat.id.clone())
                                    else {
                                        app.send_status =
                                            "No hay un chat seleccionado".to_string();
                                        continue;
                                    };

                                    if let Some(path) = text.strip_prefix("/sticker ") {
                                        if app.edition == Edition::Lite {
                                            app.send_status =
                                                "Los stickers no están disponibles en WspTerm Lite".to_string();
                                            continue;
                                        }

                                        let path = path.trim();

                                        if path.is_empty() {
                                            app.send_status =
                                                "Uso: /sticker <ruta>".to_string();
                                            continue;
                                        }

                                        let bytes = match stickers::prepare_sticker(
                                            std::path::Path::new(path),
                                        ) {
                                            Ok(bytes) => bytes,
                                            Err(error) => {
                                                app.send_status = format!("Error: {error}");
                                                continue;
                                            }
                                        };

                                        let encoded = STANDARD.encode(bytes);

                                        match send_sticker(
                                            &mut bridge_stdin,
                                            &chat_id,
                                            &encoded,
                                        ) {
                                            Ok(()) => {
                                                app.message_input.clear();
                                                app.send_status =
                                                    "Enviando sticker...".to_string();
                                            }
                                            Err(error) => {
                                                app.send_status = format!(
                                                    "Error escribiendo al bridge: {error}"
                                                );
                                            }
                                        }

                                        continue;
                                    }

                                    match send_message(
                                        &mut bridge_stdin,
                                        &chat_id,
                                        &text,
                                    ) {
                                        Ok(()) => {
                                            app.message_input.clear();
                                            app.send_status = "Enviando...".to_string();
                                        }
                                        Err(error) => {
                                            app.send_status = format!(
                                                "Error escribiendo al bridge: {error}"
                                            );
                                        }
                                    }
                                }
                            }

                            KeyCode::Backspace => {
                                app.message_input.pop();
                                app.send_status.clear();
                            }

                            KeyCode::Char(c)
                                if !key.modifiers.contains(KeyModifiers::CONTROL)
                                    && !key.modifiers.contains(KeyModifiers::ALT) =>
                            {
                                app.message_input.push(c);
                                app.send_status.clear();
                            }

                            _ => {}
                        }

                        continue;
                    }

                    match key.code {
                        KeyCode::Char('q') => {
                            app.running = false;
                        }
                        KeyCode::Char('e') | KeyCode::Char('E') => {
                            if app.active_tab == Tab::Chats {
                                app.start_edit_display_name();
                            }
                        }

                        KeyCode::Esc => {
                            app.search_query.clear();
                            app.selected_index = 0;
                        }

                        KeyCode::Char('/') => {
                            app.active_tab = Tab::Chats;
                            app.search_active = true;
                            app.search_query.clear();
                            app.selected_index = 0;
                        }

                        KeyCode::Down | KeyCode::Char('j') => {
                            if app.active_tab == Tab::Estados {
                                app.move_status_selection(true);
                            } else {
                                app.move_selection(true);
                            }
                        }

                        KeyCode::Up | KeyCode::Char('k') => {
                            if app.active_tab == Tab::Estados {
                                app.move_status_selection(false);
                            } else {
                                app.move_selection(false);
                            }
                        }

                        KeyCode::Delete | KeyCode::Backspace => {
                            if app.active_tab == Tab::Chats {
                                app.request_delete_selected_chat();
                            }
                        }

                        KeyCode::Enter => match app.active_tab {
                            Tab::Chats => app.open_chat(),
                            Tab::Estados => app.open_status(),
                            Tab::Llamadas => {}
                        },

                        KeyCode::Right => {
                            app.active_tab = app.active_tab.next();
                        }

                        KeyCode::Left => {
                            app.active_tab = app.active_tab.previous();
                        }

                        _ => {}
                    }
                }

                _ => {}
            }
        }

        if bridge.try_wait()?.is_some() {
            app.running = false;
        }
    }

    disable_raw_mode()?;

    execute!(
        terminal.backend_mut(),
        DisableMouseCapture,
        LeaveAlternateScreen
    )?;

    terminal.show_cursor()?;

    let _ = bridge.kill();
    let _ = bridge.wait();

    Ok(())
}

