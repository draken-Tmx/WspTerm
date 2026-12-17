
mod ui;

use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{self, BufRead, BufReader, Write},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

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
use serde_json::{json, Value};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Chats,
    Estados,
    Llamadas,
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Home,
    Conversation,
    Linking,
    Status,
}

pub struct App {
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
    contact_names: HashMap<String, String>,
    contact_numbers: HashMap<String, String>,
}

impl App {
    pub fn new() -> Self {
        Self {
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
            contact_names: HashMap::new(),
            contact_numbers: HashMap::new(),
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

    pub fn move_selection(&mut self, down: bool) {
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

            let chat_aliases = aliases_for(id, pn_jid.as_deref());

            if let Some(existing) = self.chats.iter_mut().find(|chat| {
                aliases_for(&chat.id, chat.pn_jid.as_deref())
                    .iter()
                    .any(|alias| chat_aliases.contains(alias))
            }) {
                if pn_jid.is_some() {
                    existing.pn_jid = pn_jid;
                }

                if explicit_name.is_some() {
                    existing.explicit_name = explicit_name;
                }
            } else {
                let name = self.resolve_name(
                    id,
                    pn_jid.as_deref(),
                    explicit_name.as_deref(),
                );

                self.chats.push(Chat {
                    id: id.to_string(),
                    name,
                    pn_jid,
                    explicit_name,
                });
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

            let exists = self.chats.iter().any(|chat| {
                aliases_for(&chat.id, chat.pn_jid.as_deref())
                    .iter()
                    .any(|alias| aliases.contains(alias))
            });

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
                        id: chat_id,
                        name: resolved_name,
                        pn_jid,
                        explicit_name: name,
                    });
                }
            }
        }

        self.refresh_chat_names();
    }

    fn refresh_chat_names(&mut self) {
        let resolved: Vec<(String, String)> = self.chats
            .iter()
            .map(|chat| {
                let name = self.resolve_name(
                    &chat.id,
                    chat.pn_jid.as_deref(),
                    chat.explicit_name.as_deref(),
                );

                (chat.id.clone(), name)
            })
            .collect();

        for chat in &mut self.chats {
            if let Some((_, name)) = resolved.iter().find(|(id, _)| id == &chat.id) {
                chat.name = name.clone();
            }
        }

        let status_names: Vec<String> = self
            .statuses
            .iter()
            .map(|status| {
                if status.sender_id == "me" {
                    "Yo".to_string()
                } else {
                    self.resolve_name(&status.sender_id, None, None)
                }
            })
            .collect();

        for (status, name) in self.statuses.iter_mut().zip(status_names) {
            status.sender_name = name;
        }

        self.sort_chats();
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

    fn sort_chats(&mut self) {
        let selected_id = if self.screen == Screen::Conversation {
            self.selected_chat().map(|chat| chat.id.clone())
        } else {
            self.visible_chat_indices()
                .get(self.selected_index)
                .and_then(|index| self.chats.get(*index))
                .map(|chat| chat.id.clone())
        };

        self.chats.sort_by(|a, b| {
            a.name.to_lowercase().cmp(&b.name.to_lowercase())
        });

        if let Some(id) = selected_id {
            if let Some(index) = self.chats.iter().position(|chat| chat.id == id) {
                if self.screen == Screen::Conversation {
                    self.selected_chat = Some(index);
                }

                if let Some(position) = self
                    .visible_chat_indices()
                    .iter()
                    .position(|visible| *visible == index)
                {
                    self.selected_index = position;
                }

                return;
            }
        }

        let total = self.visible_chat_indices().len();

        if total > 0 {
            self.selected_index = self.selected_index.min(total - 1);
        } else {
            self.selected_index = 0;

            if self.screen != Screen::Conversation {
                self.selected_chat = None;
            }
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

fn start_bridge() -> io::Result<(Child, Receiver<Value>, ChildStdin)> {
    fs::create_dir_all("bridge/data")?;

    let log_file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open("bridge/data/bridge.log")?;

    let mut child = Command::new("node")
        .arg("index-test.js")
        .current_dir("bridge")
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

fn main() -> io::Result<()> {
    let mut app = App::new();
    load_snapshot(&mut app)?;

    let (mut bridge, bridge_rx, mut bridge_stdin) = start_bridge()?;

    enable_raw_mode()?;

    let mut stdout = io::stdout();

    execute!(
        stdout,
        EnterAlternateScreen,
        EnableMouseCapture
    )?;

    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    while app.running {
        while let Ok(bridge_event) = bridge_rx.try_recv() {
            app.handle_bridge_event(bridge_event);
        }

        terminal.draw(|frame| ui::render(frame, &app))?;

        if event::poll(Duration::from_millis(100))? {
            match event::read()? {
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

                            KeyCode::Enter => {
                                if key.modifiers.contains(KeyModifiers::SHIFT) {
                                    app.message_input.push('\n');
                                    app.send_status.clear();
                                } else {
                                    let text = app.message_input.trim().to_string();

                                    if text.is_empty() {
                                        continue;
                                    }

                                    let chat_id = app.selected_chat()
                                        .map(|chat| chat.id.clone());

                                    if let Some(chat_id) = chat_id {
                                        match send_message(
                                            &mut bridge_stdin,
                                            &chat_id,
                                            &text,
                                        ) {
                                            Ok(()) => {
                                                app.message_input.clear();
                                                app.send_status =
                                                    "Enviando...".to_string();
                                            }

                                            Err(error) => {
                                                app.send_status = format!(
                                                    "Error escribiendo al bridge: {error}"
                                                );
                                            }
                                        }
                                    } else {
                                        app.send_status =
                                            "No hay un chat seleccionado".to_string();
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

