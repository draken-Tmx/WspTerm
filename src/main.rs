
mod stickers;
mod ui;
use ratatui::layout::Rect;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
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
const IMAGE_IMAGE_COLS: u16 = 28;
const IMAGE_IMAGE_ROWS: u16 = 14;
const STICKER_PREVIEW_COLS: u16 = 22;
const STICKER_PREVIEW_ROWS: u16 = 11;
const MAX_MEDIA_PROTOCOLS: usize = 64;
const MAX_STICKER_FALLBACKS: usize = 64;
const MAX_PREVIEW_CACHE: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Chats,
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
            Self::Chats => Self::Llamadas,
            Self::Llamadas => Self::Chats,
        }
    }

    pub fn previous(self) -> Self {
        match self {
            Self::Chats => Self::Llamadas,
            Self::Llamadas => Self::Chats,
        }
    }
}
#[derive(Clone)]
pub struct Chat {
    pub id: String,
    pub name: String,
    pub pn_jid: Option<String>,
    explicit_name: Option<String>,
    pub unread: u32,
}

#[derive(Clone)]
pub struct Notification {
    pub title: String,
    pub body: String,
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
pub struct StickerEntry {
    pub name: String,
    pub path: PathBuf,
    pub favorite: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Sticker,
    Image,
}

#[derive(Clone)]
pub struct MediaFile {
    pub path: PathBuf,
    pub kind: MediaKind,
}

pub struct StickerPreview {
    pub protocol: Option<Protocol>,
    pub image: Option<stickers::StickerImage>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Loading,
    Home,
    Conversation,
    Linking,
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
    notifications: Vec<Notification>,
    pub messages: HashMap<String, Vec<Message>>,
    pub conversation_scroll: usize,
    pub qr_code: String,
    pub connection_status: String,
    pub sync_state: String,
    pub sync_message: String,
    pub last_sync: i64,
    pub sync_messages: usize,
    pub sync_chats: usize,
    pub backfill_done: usize,
    pub backfill_total: usize,
    pub media: HashMap<String, MediaFile>,
    pub stickers: HashMap<String, stickers::StickerImage>,
    media_protocols: HashMap<String, Protocol>,
    media_protocol_order: VecDeque<String>,
    sticker_order: VecDeque<String>,
    requested_media: HashSet<String>,
    failed_media: HashSet<String>,
    pub sticker_library: Vec<StickerEntry>,
    pub selected_sticker: usize,
    pub sticker_loading: bool,
    pub image_picker: Option<Picker>,
    sticker_preview_cache: HashMap<PathBuf, StickerPreview>,
    sticker_preview_order: VecDeque<PathBuf>,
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
            screen: Screen::Loading,
            chats: Vec::new(),
            selected_chat: None,
            selected_index: 0,
            search_active: false,
            search_query: String::new(),
            message_input: String::new(),
            send_status: String::new(),
            running: true,
            notifications: Vec::new(),
            messages: HashMap::new(),
            conversation_scroll: 0,
            qr_code: String::new(),
            connection_status: "Waiting for WhatsApp connection...".to_string(),
            sync_state: "connecting".to_string(),
            sync_message: String::new(),
            last_sync: 0,
            sync_messages: 0,
            sync_chats: 0,
            backfill_done: 0,
            backfill_total: 0,
            media: HashMap::new(),
            stickers: HashMap::new(),
            media_protocols: HashMap::new(),
            media_protocol_order: VecDeque::new(),
            sticker_order: VecDeque::new(),
            requested_media: HashSet::new(),
            failed_media: HashSet::new(),
            sticker_library: Vec::new(),
            selected_sticker: 0,
            sticker_loading: false,
            image_picker: None,
            sticker_preview_cache: HashMap::new(),
            sticker_preview_order: VecDeque::new(),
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
            .ok_or_else(|| io::Error::other("HOME was not found"))?;

        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("Invalid configuration path"))?;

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
            self.send_status = format!("Error saving alias: {error}");
        } else {
            self.send_status = "Custom name saved".to_string();
        }
    }
    pub fn open_chat(&mut self) {
        let visible = self.visible_chat_indices();

        if visible.is_empty() {
            return;
        }

        self.selected_index = self.selected_index.min(visible.len() - 1);
        let chat_index = visible[self.selected_index];
        self.selected_chat = Some(chat_index);
        self.screen = Screen::Conversation;
        self.message_input.clear();
        self.send_status.clear();
        self.conversation_scroll = 0;
        self.requested_media.clear();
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
        self.requested_media.clear();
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

    fn sort_chats_by_recent(&mut self) {
        let selected_chat_id = self
            .selected_chat
            .and_then(|index| self.chats.get(index))
            .map(|chat| chat.id.clone());
        let selected_visible_id = self
            .visible_chat_indices()
            .get(self.selected_index)
            .and_then(|index| self.chats.get(*index))
            .map(|chat| chat.id.clone());
        let messages = &self.messages;

        self.chats.sort_by(|left, right| {
            let left_time = messages
                .get(&left.id)
                .and_then(|items| items.last())
                .map(|message| message.timestamp)
                .unwrap_or(0);
            let right_time = messages
                .get(&right.id)
                .and_then(|items| items.last())
                .map(|message| message.timestamp)
                .unwrap_or(0);

            right_time
                .cmp(&left_time)
                .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
        });

        if let Some(id) = selected_chat_id {
            self.selected_chat = self.chats.iter().position(|chat| chat.id == id);
        }

        if let Some(id) = selected_visible_id {
            self.selected_index = self
                .visible_chat_indices()
                .iter()
                .position(|index| {
                    self.chats
                        .get(*index)
                        .is_some_and(|chat| chat.id == id)
                })
                .unwrap_or(0);
        }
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

    pub fn set_image_picker(&mut self, picker: Picker) {
        if self.edition == Edition::Lite {
            return;
        }

        self.image_picker = Some(picker);
        self.media_protocols.clear();
        self.media_protocol_order.clear();
        self.stickers.clear();
        self.sticker_order.clear();
        self.failed_media.clear();
    }

    fn has_native_images(&self) -> bool {
        self.image_picker.as_ref().is_some_and(|picker| {
            !matches!(picker.protocol_type(), ProtocolType::Halfblocks)
        })
    }

    fn insert_media_protocol(&mut self, id: String, protocol: Protocol) {
        self.media_protocols.insert(id.clone(), protocol);
        self.media_protocol_order.push_back(id);

        while self.media_protocol_order.len() > MAX_MEDIA_PROTOCOLS {
            if let Some(oldest) = self.media_protocol_order.pop_front() {
                if !self.media_protocol_order.contains(&oldest) {
                    self.media_protocols.remove(&oldest);
                }
            }
        }
    }

    fn insert_sticker_fallback(&mut self, id: String, image: stickers::StickerImage) {
        self.stickers.insert(id.clone(), image);
        self.sticker_order.push_back(id);

        while self.sticker_order.len() > MAX_STICKER_FALLBACKS {
            if let Some(oldest) = self.sticker_order.pop_front() {
                if !self.sticker_order.contains(&oldest) {
                    self.stickers.remove(&oldest);
                }
            }
        }
    }

    pub fn media_protocol(&self, id: &str) -> Option<&Protocol> {
        self.media_protocols.get(id)
    }

    fn load_media(&mut self, id: &str) {
        if self.edition != Edition::Normal
            || id.is_empty()
            || self.media_protocols.contains_key(id)
            || self.stickers.contains_key(id)
            || self.failed_media.contains(id)
        {
            return;
        }

        let Some(media) = self.media.get(id).cloned() else {
            return;
        };

        if self.has_native_images() {
            if let Some(image) = stickers::load_sticker_image(&media.path) {
                let (cols, rows) = match media.kind {
                    MediaKind::Sticker => (STICKER_IMAGE_COLS, STICKER_IMAGE_ROWS),
                    MediaKind::Image => (IMAGE_IMAGE_COLS, IMAGE_IMAGE_ROWS),
                };

                if let Some(picker) = &self.image_picker {
                    if let Ok(protocol) = picker.new_protocol(
                        image,
                        Rect::new(0, 0, cols, rows),
                        Resize::Scale(Some(FilterType::Lanczos3)),
                    ) {
                        self.insert_media_protocol(id.to_string(), protocol);
                        return;
                    }
                }
            }
        }

        if media.kind == MediaKind::Sticker {
            if let Some(image) = stickers::decode_sticker(&media.path) {
                self.insert_sticker_fallback(id.to_string(), image);
                return;
            }
        }

        self.failed_media.insert(id.to_string());
    }

    fn estimate_message_height(&self, message: &Message, columns: u16) -> usize {
        let tick_rows = usize::from(message.from_me);

        if self.edition == Edition::Normal {
            if let Some(protocol) = self.media_protocols.get(&message.id) {
                let size = protocol.area();
                let caption_rows = if is_image_text(&message.text) {
                    image_caption_rows(&message.text, size.width.max(16) as usize)
                } else {
                    0
                };

                return size.height as usize + caption_rows + tick_rows;
            }

            if is_sticker_text(&message.text) {
                if let Some(image) = self.stickers.get(&message.id) {
                    return (image.height as usize).div_ceil(4).max(1) + tick_rows;
                }

                return STICKER_IMAGE_ROWS as usize + tick_rows;
            }

            if is_image_text(&message.text) {
                return IMAGE_IMAGE_ROWS as usize
                    + image_caption_rows(&message.text, columns as usize)
                    + tick_rows;
            }
        }

        let max_width = ((columns as usize).saturating_sub(8) * 90 / 100)
            .max(12)
            .min(columns.saturating_sub(4).max(1) as usize);
        let content_width = max_width.saturating_sub(4).max(1);

        message
            .text
            .split('\n')
            .map(|line| line.chars().count().max(1).div_ceil(content_width))
            .sum::<usize>()
            .max(1)
            + 2
    }

    pub fn prepare_visible_media(&mut self) -> Vec<(String, String)> {
        if self.edition != Edition::Normal {
            return Vec::new();
        }

        let (columns, rows) = crossterm::terminal::size().unwrap_or((80, 24));
        let mut visible_targets: Vec<(String, String)> = Vec::new();
        let mut preload_targets: Vec<(String, String)> = Vec::new();

        if self.screen == Screen::Conversation {
            let Some(chat_id) = self.selected_chat().map(|chat| chat.id.clone()) else {
                return Vec::new();
            };
            let messages = self.selected_messages();
            let viewport = rows.saturating_sub(8).max(5) as usize;
            let mut heights = Vec::with_capacity(messages.len());
            let mut total = 0usize;

            for message in messages {
                let height = self.estimate_message_height(message, columns);
                heights.push(height);
                total += height + 1;
            }

            let max_scroll = total.saturating_sub(viewport);
            let scroll = max_scroll.saturating_sub(
                self.conversation_scroll.min(max_scroll),
            );
            let visible_start = scroll;
            let visible_end = scroll + viewport;
            let mut position = 0usize;

            for (index, message) in messages.iter().enumerate() {
                let start = position;
                let end = position + heights[index];

                if is_media_text(&message.text) {
                    preload_targets.push((message.id.clone(), chat_id.clone()));

                    if end > visible_start && start < visible_end {
                        visible_targets.push((message.id.clone(), chat_id.clone()));
                    }
                }

                position += heights[index] + 1;
            }
        }

        for (id, _) in &visible_targets {
            if self.media.contains_key(id) {
                self.load_media(id);
            }
        }

        let mut requests = Vec::new();

        for (id, chat_id) in preload_targets.into_iter().rev().take(300).rev() {
            if !self.media.contains_key(&id)
                && !self.requested_media.contains(&id)
                && !self.failed_media.contains(&id)
            {
                self.requested_media.insert(id.clone());
                requests.push((id, chat_id));
            }
        }

        requests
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
            if let Some(position) = self
                .sticker_preview_order
                .iter()
                .position(|item| item == &path)
            {
                self.sticker_preview_order.remove(position);
            }

            self.sticker_preview_order.push_back(path);
            return;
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

        self.sticker_preview_order.push_back(path.clone());
        self.sticker_preview_cache.insert(path, preview);

        while self.sticker_preview_order.len() > MAX_PREVIEW_CACHE {
            if let Some(oldest) = self.sticker_preview_order.pop_front() {
                if !self.sticker_preview_order.contains(&oldest) {
                    self.sticker_preview_cache.remove(&oldest);
                }
            }
        }
    }

    pub fn selected_chat(&self) -> Option<&Chat> {
        self.selected_chat.and_then(|index| self.chats.get(index))
    }

    pub fn total_unread(&self) -> u32 {
        self.chats
            .iter()
            .filter(|chat| !is_channel_jid(&chat.id))
            .map(|chat| chat.unread)
            .sum()
    }

    pub fn take_notifications(&mut self) -> Vec<Notification> {
        std::mem::take(&mut self.notifications)
    }

    pub fn request_mark_unread(&mut self) -> Option<String> {
        if self.active_tab != Tab::Chats {
            return None;
        }

        self.send_status.clear();

        let chat_index = *self
            .visible_chat_indices()
            .get(self.selected_index)?;
        let chat = self.chats.get(chat_index)?;

        Some(chat.id.clone())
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
                    self.ingest_messages(messages, false);
                }

                if matches!(self.screen, Screen::Loading | Screen::Linking) {
                    self.screen = Screen::Home;
                }
            }

            "chats.upsert" | "chats.update" => {
                self.ingest_chats(data);
            }

            "contacts.upsert" | "contacts.update" => {
                self.ingest_contacts(data);
            }

            "messages.upsert" => {
                let live = data
                    .get("type")
                    .and_then(Value::as_str)
                    .is_some_and(|kind| kind == "notify");

                if let Some(messages) = data.get("messages") {
                    self.ingest_messages(messages, live);
                } else {
                    self.ingest_messages(data, live);
                }
            }

            "sync.status" => {
                if let Some(state) = data.get("state").and_then(Value::as_str) {
                    self.sync_state = state.to_string();
                }

                if let Some(message) = data.get("message").and_then(Value::as_str) {
                    self.sync_message = message.to_string();
                }

                if let Some(timestamp) = data.get("timestamp").and_then(parse_integer) {
                    self.last_sync = timestamp;
                }

                if let Some(count) = data.get("messages").and_then(parse_integer) {
                    self.sync_messages = count.max(0) as usize;
                }

                if let Some(count) = data.get("chats").and_then(parse_integer) {
                    self.sync_chats = count.max(0) as usize;
                }

                if let Some(count) = data.get("backfillDone").and_then(parse_integer) {
                    self.backfill_done = count.max(0) as usize;
                }

                if let Some(count) = data.get("backfillTotal").and_then(parse_integer) {
                    self.backfill_total = count.max(0) as usize;
                }
            }

            "messages.update" => {
                self.update_message_statuses(data);
            }

            "media.ready" => {
                if self.edition == Edition::Normal {
                    let id = data.get("id").and_then(Value::as_str).unwrap_or("");
                    let file = data.get("file").and_then(Value::as_str).unwrap_or("");

                    if !id.is_empty() && !file.is_empty() {
                        let kind = match data.get("kind").and_then(Value::as_str) {
                            Some("image") => MediaKind::Image,
                            _ => MediaKind::Sticker,
                        };
                        let path = PathBuf::from("bridge/data/media").join(file);

                        if path.is_file() {
                            self.media.insert(
                                id.to_string(),
                                MediaFile { path, kind },
                            );
                            self.requested_media.remove(id);
                            self.failed_media.remove(id);
                        }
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

            "read.result" => {
                if data.get("ok").and_then(Value::as_bool) != Some(true) {
                    let error = data
                        .get("error")
                        .and_then(Value::as_str)
                        .unwrap_or("Could not update read state");

                    self.send_status = format!("Error: {error}");
                }
            }

            "delete.result" => {
                if data.get("ok").and_then(Value::as_bool) == Some(true) {
                    if let Some(chat_id) = data.get("chatId").and_then(Value::as_str) {
                        self.remove_chat(chat_id);
                    }

                    self.send_status = "Chat deleted".to_string();
                } else {
                    let error = data
                        .get("error")
                        .and_then(Value::as_str)
                        .unwrap_or("Could not delete the chat");

                    self.send_status = format!("Error: {error}");
                }
            }

            "send.result" => {
                if data.get("ok").and_then(Value::as_bool) == Some(true) {
                    if let Some(message) = data.get("message") {
                        self.ingest_messages(&json!([message]), false);
                    }

                    self.send_status = "Message sent".to_string();
                } else {
                    let error = data
                        .get("error")
                        .and_then(Value::as_str)
                        .unwrap_or("Could not send the message");

                    self.send_status = format!("Error: {error}");
                }
            }

            "qr" => {
                if let Some(code) = data.get("code").and_then(Value::as_str) {
                    self.qr_code = code.to_string();
                    self.connection_status =
                        "Scan the QR code from WhatsApp".to_string();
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
                        self.connection_status = "WhatsApp connected".to_string();
                        self.screen = Screen::Home;
                        self.requested_media.clear();
                    }

                    "disconnected" => {
                        self.connection_status =
                            "Connection lost. Waiting to reconnect...".to_string();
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

    fn ingest_messages(&mut self, data: &Value, live: bool) {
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

            let chat_index = self
                .chats
                .iter()
                .position(|chat| chat.id == chat_id);
            let chat_open = chat_index.is_some_and(|index| {
                self.screen == Screen::Conversation
                    && self.selected_chat == Some(index)
            });
            let notification = if live && !message.from_me && !chat_open {
                chat_index
                    .and_then(|index| self.chats.get(index))
                    .map(|chat| Notification {
                        title: chat.name.clone(),
                        body: message.text.clone(),
                    })
            } else {
                None
            };
            let mut inserted = false;

            {
                let chat_messages = self.messages.entry(chat_id.clone()).or_default();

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
                    } else {
                        chat_messages.push(message);
                        chat_messages.sort_by_key(|item| item.timestamp);
                        inserted = true;
                    }
                } else {
                    chat_messages.push(message);
                    chat_messages.sort_by_key(|item| item.timestamp);
                    inserted = true;
                }
            }

            if inserted {
                if let Some(notification) = notification {
                    self.notifications.push(notification);
                }
            }
        }

        self.sort_chats_by_recent();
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

            let unread = parse_unread(value);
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

                    if let Some(unread) = unread {
                        existing.unread = unread;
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
                    unread: unread.unwrap_or(0),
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
        self.sort_chats_by_recent();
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
                        unread: 0,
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
}

fn parse_integer(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_u64().and_then(|number| i64::try_from(number).ok()))
        .or_else(|| value.as_str().and_then(|text| text.parse::<i64>().ok()))
        .or_else(|| {
            let low = value.get("low").and_then(Value::as_i64)?;
            let high = value.get("high").and_then(Value::as_i64).unwrap_or(0);

            Some(high.saturating_mul(4_294_967_296).saturating_add(low))
        })
}

fn parse_unread(value: &Value) -> Option<u32> {
    let raw = value.get("unreadCount").and_then(parse_integer)?;

    Some(if raw < 0 {
        1
    } else {
        raw.min(u32::MAX as i64) as u32
    })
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
                "[Sticker animated]"
            } else {
                "[Sticker]"
            }
            .to_string(),
        );
    }

    if let Some(content) = message.get("imageMessage") {
        return Some(with_caption("[Image]", content));
    }

    if let Some(content) = message.get("videoMessage") {
        return Some(with_caption("[Video]", content));
    }

    if message.get("audioMessage").is_some() {
        return Some("[Audio]".to_string());
    }

    if let Some(content) = message.get("documentMessage") {
        return Some(with_caption("[Document]", content));
    }

    None
}

pub fn is_sticker_text(text: &str) -> bool {
    text.starts_with("[Sticker")
}

pub fn is_image_text(text: &str) -> bool {
    text.starts_with("[Image")
}

pub fn is_media_text(text: &str) -> bool {
    is_sticker_text(text) || is_image_text(text)
}

pub fn image_caption(text: &str) -> &str {
    text.strip_prefix("[Image]")
        .map(str::trim)
        .unwrap_or("")
}

fn image_caption_rows(text: &str, width: usize) -> usize {
    let caption = image_caption(text);

    if caption.is_empty() {
        return 0;
    }

    let width = width.max(1);

    caption
        .split('\n')
        .map(|line| line.chars().count().max(1).div_ceil(width))
        .sum::<usize>()
        .max(1)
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
        return "Group".to_string();
    }

    "Contact".to_string()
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
                format!("Invalid snapshot JSON: {error}"),
            )
        })?;

    if let Some(contacts) = snapshot.get("contacts") {
        app.ingest_contacts(contacts);
    }

    if let Some(chats) = snapshot.get("chats") {
        app.ingest_chats(chats);
    }

    if let Some(messages) = snapshot.get("messages") {
        app.ingest_messages(messages, false);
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
        io::Error::other("Could not capture bridge stdout")
    })?;

    let stdin = child.stdin.take().ok_or_else(|| {
        io::Error::other("Could not open bridge stdin")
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

fn chat_open(stdin: &mut ChildStdin, chat_id: &str) -> io::Result<()> {
    let command = json!({
        "type": "chat.open",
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

fn chat_close(stdin: &mut ChildStdin, chat_id: &str) -> io::Result<()> {
    let command = json!({
        "type": "chat.close",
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

fn mark_unread(stdin: &mut ChildStdin, chat_id: &str) -> io::Result<()> {
    let command = json!({
        "type": "markUnread",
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

fn notify_desktop(notification: &Notification) {
    let body: String = notification
        .body
        .chars()
        .take(180)
        .collect();

    let _ = Command::new("notify-send")
        .args([
            "-a",
            "WspTerm",
            "-u",
            "normal",
            &notification.title,
            &body,
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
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

fn send_image(
    stdin: &mut ChildStdin,
    chat_id: &str,
    data: &str,
    mimetype: &str,
    caption: Option<&str>,
) -> io::Result<()> {
    let command = json!({
        "type": "sendImage",
        "data": {
            "chatId": chat_id,
            "data": data,
            "mimetype": mimetype,
            "caption": caption.unwrap_or(""),
        }
    });

    serde_json::to_writer(&mut *stdin, &command)
        .map_err(io::Error::other)?;

    stdin.write_all(b"\n")?;
    stdin.flush()?;

    Ok(())
}

fn request_media(
    stdin: &mut ChildStdin,
    items: &[(String, String)],
) -> io::Result<()> {
    let items: Vec<Value> = items
        .iter()
        .map(|(id, chat_id)| {
            json!({
                "id": id,
                "chatId": chat_id,
            })
        })
        .collect();

    let command = json!({
        "type": "media.request",
        "data": {
            "items": items,
        }
    });

    serde_json::to_writer(&mut *stdin, &command)
        .map_err(io::Error::other)?;

    stdin.write_all(b"\n")?;
    stdin.flush()?;

    Ok(())
}

fn pick_image_path() -> Result<Option<PathBuf>, String> {
    if std::env::var_os("DISPLAY").is_none()
        && std::env::var_os("WAYLAND_DISPLAY").is_none()
    {
        return Err("No graphical display is available for the file chooser.".to_string());
    }

    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    let attempts = [
        (
            "zenity",
            vec![
                "--file-selection".to_string(),
                "--title=Select an image".to_string(),
                "--file-filter=Images | *.png *.jpg *.jpeg *.webp".to_string(),
            ],
        ),
        (
            "kdialog",
            vec![
                "--getopenfilename".to_string(),
                home,
                "Images (*.png *.jpg *.jpeg *.webp)".to_string(),
                "--title".to_string(),
                "Select an image".to_string(),
            ],
        ),
        (
            "yad",
            vec![
                "--file".to_string(),
                "--title=Select an image".to_string(),
                "--file-filter=Images | *.png *.jpg *.jpeg *.webp".to_string(),
            ],
        ),
    ];

    for (program, args) in attempts {
        let output = match Command::new(program).args(&args).output() {
            Ok(output) => output,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("Could not open file chooser: {error}")),
        };

        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

        if output.status.success() {
            if stdout.is_empty() {
                return Ok(None);
            }

            return Ok(Some(PathBuf::from(stdout)));
        }

        if output.status.code() == Some(1) && stderr.is_empty() {
            return Ok(None);
        }

        return Err(format!(
            "File chooser failed: {}",
            if stderr.is_empty() {
                format!("exit {}", output.status)
            } else {
                stderr
            }
        ));
    }

    Err("No graphical file chooser found. Install zenity or kdialog.".to_string())
}

fn send_image_file(
    app: &mut App,
    stdin: &mut ChildStdin,
    chat_id: &str,
    path: &Path,
    caption: Option<&str>,
) {
    let (bytes, mimetype) = match stickers::prepare_image(path) {
        Ok(prepared) => prepared,
        Err(error) => {
            app.send_status = format!("Error: {error}");
            return;
        }
    };

    let encoded = STANDARD.encode(bytes);

    match send_image(stdin, chat_id, &encoded, mimetype, caption) {
        Ok(()) => {
            app.send_status = "Sending image...".to_string();
        }
        Err(error) => {
            app.send_status = format!("Error writing to bridge: {error}");
        }
    }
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
            write!(stdout, "Choose a mode:\r\n\r\n")?;

            if selected == 0 {
                write!(stdout, "  > WspTerm Normal\r\n")?;
            } else {
                write!(stdout, "    WspTerm Normal\r\n")?;
            }

            write!(stdout, "    Full multimedia: images and stickers\r\n\r\n")?;

            if selected == 1 {
                write!(stdout, "  > WspTerm Lite\r\n")?;
            } else {
                write!(stdout, "    WspTerm Lite\r\n")?;
            }

            write!(stdout, "    Messages only\r\n")?;
            write!(stdout, "    No media downloads or stickers\r\n\r\n")?;

            write!(stdout, "--------------------\r\n")?;
            write!(stdout, "  ↑ / ↓  Move\r\n")?;
            write!(stdout, "  ENTER  Select\r\n")?;
            write!(stdout, "  Q/ESC  Quit\r\n")?;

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

fn edition_from_args() -> Option<Edition> {
    for argument in std::env::args().skip(1) {
        match argument.as_str() {
            "--lite" | "-l" => return Some(Edition::Lite),
            "--normal" | "-n" => return Some(Edition::Normal),
            _ => {}
        }
    }

    None
}

fn main() -> io::Result<()> {
    let edition = if let Some(edition) = edition_from_args() {
        edition
    } else {
        let Some(edition) = select_edition()? else {
            return Ok(());
        };
        edition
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
    let mut media_dirty = true;
    let mut last_draw = Instant::now();

    while app.running {
        while let Ok(bridge_event) = bridge_rx.try_recv() {
            app.handle_bridge_event(bridge_event);
            dirty = true;
            media_dirty = true;
        }

        for notification in app.take_notifications() {
            notify_desktop(&notification);
        }

        if media_dirty {
            let requests = app.prepare_visible_media();

            if !requests.is_empty() {
                if let Err(error) = request_media(&mut bridge_stdin, &requests) {
                    app.send_status = format!("Error requesting media: {error}");
                }
            }

            media_dirty = false;
        }

        if app.screen == Screen::Loading
            && last_draw.elapsed() >= Duration::from_millis(80)
        {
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
                Event::Resize(_, _) => {
                    media_dirty = true;
                }

                Event::Mouse(mouse) if app.screen == Screen::Conversation => {
                    match mouse.kind {
                        MouseEventKind::ScrollUp => {
                            app.scroll_conversation_up(3);
                            media_dirty = true;
                        }

                        MouseEventKind::ScrollDown => {
                            app.scroll_conversation_down(3);
                            media_dirty = true;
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
                                                "Deleting chat...".to_string();
                                        }

                                        Err(error) => {
                                            app.pending_delete = Some(chat_id);
                                            app.send_status = format!(
                                                "Error writing to bridge: {error}"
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
                                        "No chat selected".to_string();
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
                                        app.send_status = "Sending sticker...".to_string();
                                    }
                                    Err(error) => {
                                        app.close_sticker_picker();
                                        app.send_status =
                                            format!("Error writing to bridge: {error}");
                                    }
                                }
                            }

                            _ => {}
                        }

                        continue;
                    }

                    if app.screen == Screen::Loading {
                        match key.code {
                            KeyCode::Char('q')
                            | KeyCode::Char('Q')
                            | KeyCode::Esc => {
                                app.running = false;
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
                                let closing = app
                                    .selected_chat()
                                    .map(|chat| chat.id.clone());

                                app.close_chat();

                                if let Some(chat_id) = closing {
                                    let _ = chat_close(&mut bridge_stdin, &chat_id);
                                }

                                media_dirty = true;
                            }

                            KeyCode::Up => {
                                app.scroll_conversation_up(1);
                                media_dirty = true;
                            }

                            KeyCode::Down => {
                                app.scroll_conversation_down(1);
                                media_dirty = true;
                            }

                            KeyCode::PageUp => {
                                app.scroll_conversation_up(8);
                                media_dirty = true;
                            }

                            KeyCode::PageDown => {
                                app.scroll_conversation_down(8);
                                media_dirty = true;
                            }

                            KeyCode::Home => {
                                app.scroll_conversation_top();
                                media_dirty = true;
                            }

                            KeyCode::End => {
                                app.scroll_conversation_bottom();
                                media_dirty = true;
                            }

                            KeyCode::Char('o')
                                if key.modifiers.contains(KeyModifiers::CONTROL) =>
                            {
                                if app.edition == Edition::Lite {
                                    app.send_status =
                                        "Images are not available in WspTerm Lite".to_string();
                                    continue;
                                }

                                let Some(chat_id) = app.selected_chat()
                                    .map(|chat| chat.id.clone())
                                else {
                                    app.send_status =
                                        "No chat selected".to_string();
                                    continue;
                                };

                                match pick_image_path() {
                                    Ok(Some(path)) => {
                                        send_image_file(
                                            &mut app,
                                            &mut bridge_stdin,
                                            &chat_id,
                                            &path,
                                            None,
                                        );
                                    }
                                    Ok(None) => {}
                                    Err(error) => {
                                        app.send_status = format!("Error: {error}");
                                    }
                                }

                                dirty = true;
                                media_dirty = true;
                            }

                            KeyCode::Tab => {
                                if app.edition == Edition::Lite {
                                    app.send_status =
                                        "Stickers are not available in WspTerm Lite".to_string();
                                    continue;
                                }

                                match request_stickers(&mut bridge_stdin) {
                                    Ok(()) => app.open_sticker_picker(),
                                    Err(error) => {
                                        app.send_status =
                                            format!("Error requesting stickers: {error}");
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
                                                "Stickers are not available in WspTerm Lite".to_string();
                                            continue;
                                        }

                                        app.message_input.clear();
                                        app.send_status.clear();

                                        match request_stickers(&mut bridge_stdin) {
                                            Ok(()) => app.open_sticker_picker(),
                                            Err(error) => {
                                                app.send_status =
                                                    format!("Error requesting stickers: {error}");
                                            }
                                        }

                                        continue;
                                    }

                                    let is_image_command = text == "/image"
                                        || text == "/img"
                                        || text.starts_with("/image ")
                                        || text.starts_with("/img ");

                                    if is_image_command {
                                        if app.edition == Edition::Lite {
                                            app.send_status =
                                                "Images are not available in WspTerm Lite".to_string();
                                            continue;
                                        }

                                        let Some(chat_id) = app.selected_chat()
                                            .map(|chat| chat.id.clone())
                                        else {
                                            app.send_status =
                                                "No chat selected".to_string();
                                            continue;
                                        };

                                        let caption = text
                                            .split_once(' ')
                                            .map(|(_, rest)| rest.trim())
                                            .filter(|caption| !caption.is_empty());

                                        app.message_input.clear();
                                        app.send_status.clear();

                                        match pick_image_path() {
                                            Ok(Some(path)) => {
                                                send_image_file(
                                                    &mut app,
                                                    &mut bridge_stdin,
                                                    &chat_id,
                                                    &path,
                                                    caption,
                                                );
                                            }
                                            Ok(None) => {}
                                            Err(error) => {
                                                app.send_status =
                                                    format!("Error: {error}");
                                            }
                                        }

                                        dirty = true;
                                        media_dirty = true;
                                        continue;
                                    }

                                    let Some(chat_id) = app.selected_chat()
                                        .map(|chat| chat.id.clone())
                                    else {
                                        app.send_status =
                                            "No chat selected".to_string();
                                        continue;
                                    };

                                    if let Some(path) = text.strip_prefix("/sticker ") {
                                        if app.edition == Edition::Lite {
                                            app.send_status =
                                                "Stickers are not available in WspTerm Lite".to_string();
                                            continue;
                                        }

                                        let path = path.trim();

                                        if path.is_empty() {
                                            app.send_status =
                                                "Usage: /sticker <path>".to_string();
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
                                                    "Sending sticker...".to_string();
                                            }
                                            Err(error) => {
                                                app.send_status = format!(
                                                    "Error writing to bridge: {error}"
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
                                            app.send_status = "Sending...".to_string();
                                        }
                                        Err(error) => {
                                            app.send_status = format!(
                                                "Error writing to bridge: {error}"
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
                            app.move_selection(true);
                        }

                        KeyCode::Up | KeyCode::Char('k') => {
                            app.move_selection(false);
                        }

                        KeyCode::Char('u') | KeyCode::Char('U') => {
                            if app.active_tab == Tab::Chats {
                                if let Some(chat_id) = app.request_mark_unread() {
                                    if let Err(error) =
                                        mark_unread(&mut bridge_stdin, &chat_id)
                                    {
                                        app.send_status = format!(
                                            "Error writing to bridge: {error}"
                                        );
                                    }
                                }
                            }
                        }

                        KeyCode::Delete | KeyCode::Backspace => {
                            if app.active_tab == Tab::Chats {
                                app.request_delete_selected_chat();
                            }
                        }

                        KeyCode::Enter => match app.active_tab {
                            Tab::Chats => {
                                app.open_chat();

                                if let Some(chat_id) = app
                                    .selected_chat()
                                    .map(|chat| chat.id.clone())
                                {
                                    if let Err(error) =
                                        chat_open(&mut bridge_stdin, &chat_id)
                                    {
                                        app.send_status = format!(
                                            "Error writing to bridge: {error}"
                                        );
                                    }
                                }

                                media_dirty = true;
                            }
                            Tab::Llamadas => {}
                        },

                        KeyCode::Right => {
                            if app.edition == Edition::Normal {
                                app.active_tab = app.active_tab.next();
                            }
                        }

                        KeyCode::Left => {
                            if app.edition == Edition::Normal {
                                app.active_tab = app.active_tab.previous();
                            }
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

