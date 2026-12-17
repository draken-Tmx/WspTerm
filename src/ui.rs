
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders,BorderType, Clear, Padding, Paragraph, Wrap},
};

use std::time::{SystemTime, UNIX_EPOCH};

use ratatui_image::picker::ProtocolType;
use ratatui_image::Image as StickerWidget;

use crate::{App, Edition, Screen, Tab, image_caption, is_image_text, is_sticker_text};

const GREEN: Color = Color::Rgb(37, 211, 102);
const ACCENT: Color = Color::Rgb(96, 165, 250);
const WARNING: Color = Color::Rgb(245, 190, 92);
const DANGER: Color = Color::Rgb(255, 107, 107);

const BACKGROUND: Color = Color::Rgb(11, 12, 15);
const PANEL: Color = Color::Rgb(18, 20, 25);
const PANEL_LIGHT: Color = Color::Rgb(26, 29, 36);
const SELECTED: Color = Color::Rgb(32, 37, 46);

const BORDER: Color = Color::Rgb(46, 51, 62);
const TEXT: Color = Color::Rgb(238, 241, 246);
const MUTED: Color = Color::Rgb(139, 147, 162);

const INCOMING: Color = Color::Rgb(30, 33, 41);
const OUTGOING: Color = Color::Rgb(20, 70, 50);
const INCOMING_BORDER: Color = Color::Rgb(54, 60, 73);
const OUTGOING_BORDER: Color = Color::Rgb(34, 124, 83);
pub fn render(frame: &mut Frame, app: &App) {
    let area = frame.area();

    frame.render_widget(
        Block::default().style(Style::default().bg(BACKGROUND)),
        area,
    );

    if area.width < 30 || area.height < 10 {
        render_small_screen(frame, area);
        return;
    }

    match app.screen {
        Screen::Loading => render_loading(frame, area, app),
        Screen::Home => render_home(frame, area, app),
        Screen::Conversation => render_conversation(frame, area, app),
        Screen::Linking => render_linking(frame, area, app),
        Screen::Stickers => render_sticker_picker(frame, area, app),
    }

    if app.screen == Screen::Home {
        if app.pending_delete.is_some() {
            render_delete_confirm(frame, area, app);
        } else if app.editing_display_name {
            render_display_name_editor(frame, area, app);
        }
    }
}
fn render_display_name_editor(frame: &mut Frame, area: Rect, app: &App) {
let popup_width = area.width.saturating_sub(4).clamp(30, 64).min(area.width);
let popup_height = 7u16.min(area.height);

let popup = Rect {
    x: area.x + area.width.saturating_sub(popup_width) / 2,
    y: area.y + area.height.saturating_sub(popup_height) / 2,
    width: popup_width,
    height: popup_height,
};

let dialog = Paragraph::new(vec![
    Line::from(Span::styled(
        "Enter the name to display:",
        Style::default().fg(TEXT),
    )),
    Line::from(""),
    Line::from(Span::styled(
        format!("> {}_", app.display_name_input),
        Style::default().fg(GREEN).add_modifier(Modifier::BOLD),
    )),
    Line::from(""),
    Line::from(Span::styled(
        "ENTER save | ESC cancel",
        Style::default().fg(MUTED),
    )),
    Line::from(Span::styled(
        "Leave empty to restore the original name.",
        Style::default().fg(MUTED),
    )),
])
.block(
    Block::default()
        .title(Span::styled(
            " EDIT NAME ",
            Style::default().fg(GREEN).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(GREEN))
        .style(Style::default().bg(PANEL))
        .padding(Padding::uniform(1)),
)
.wrap(Wrap { trim: true });

frame.render_widget(Clear, popup);
frame.render_widget(dialog, popup);
    
}

fn render_delete_confirm(frame: &mut Frame, area: Rect, app: &App) {
    let name = app
        .pending_delete_chat()
        .map(|chat| chat.name.as_str())
        .unwrap_or("this chat");

    let popup_width = area.width.saturating_sub(4).clamp(30, 64).min(area.width);
    let popup_height = 5u16.min(area.height);
    let popup = Rect {
        x: area.x + area.width.saturating_sub(popup_width) / 2,
        y: area.y + area.height.saturating_sub(popup_height) / 2,
        width: popup_width,
        height: popup_height,
    };

    let max_name = popup_width.saturating_sub(6) as usize;
    let text = format!("Delete chat with {}?", truncate_text(name, max_name));

    let dialog = Paragraph::new(vec![
        Line::from(Span::styled(
            text,
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled(
            "ENTER confirm | ESC cancel",
            Style::default().fg(MUTED),
        )),
    ])
    .alignment(Alignment::Center)
    .wrap(Wrap { trim: true })
    .block(
        Block::default()
            .title(Span::styled(
                " DELETE CHAT ",
                Style::default()
                    .fg(Color::Rgb(255, 100, 100))
                    .add_modifier(Modifier::BOLD),
            ))
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::Rgb(255, 100, 100)))
            .style(Style::default().bg(PANEL)),
    );

    frame.render_widget(Clear, popup);
    frame.render_widget(dialog, popup);
}

fn render_home(frame: &mut Frame, area: Rect, app: &App) {
    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(5),
            Constraint::Length(1),
        ])
        .split(area);

    render_header(frame, layout[0], app, area.width);
    render_search(frame, layout[1], app);
    render_content(frame, layout[2], app);
    render_footer(frame, layout[3], app);
}

fn input_height(app: &App, width: u16) -> u16 {
    let available_width = width.saturating_sub(6).max(1) as usize;
    let mut lines = 0usize;

    for line in app.message_input.split('\n') {
        let chars = line.chars().count().max(1);
        lines += chars.div_ceil(available_width);
    }

    (lines as u16 + 2).clamp(3, 7)
}

fn render_conversation(frame: &mut Frame, area: Rect, app: &App) {
    let input_height = input_height(app, area.width);

    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),
            Constraint::Min(1),
            Constraint::Length(input_height),
            Constraint::Length(1),
        ])
        .split(area);

    render_conversation_header(frame, layout[0], app);
    render_message_area(frame, layout[1], app);
    render_message_input(frame, layout[2], app);
    render_conversation_footer(frame, layout[3], app);
}

fn render_loading(frame: &mut Frame, area: Rect, app: &App) {
    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(1),
            Constraint::Length(10),
            Constraint::Min(1),
        ])
        .split(area);

    let panel_width = area.width.saturating_sub(8).clamp(34, 64).min(area.width);
    let horizontal = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Min(0),
            Constraint::Length(panel_width),
            Constraint::Min(0),
        ])
        .split(layout[1]);

    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as usize;
    let bar_width = 34usize;
    let cycle = bar_width + 12;
    let head = (millis / 70) % cycle;
    let start = head.saturating_sub(10);
    let end = head.min(bar_width);
    let mut bar = String::with_capacity(bar_width);

    for index in 0..bar_width {
        if index >= start && index < end {
            bar.push('█');
        } else {
            bar.push('░');
        }
    }

    let status = match app.sync_state.as_str() {
        "offline" => "Connection lost — waiting to reconnect",
        "synced" => "Finishing up",
        "connecting" => "Connecting to WhatsApp",
        _ if !app.sync_message.is_empty() => app.sync_message.as_str(),
        _ => "Syncing all messages",
    };
    let counts = if app.sync_messages > 0 || app.sync_chats > 0 {
        format!(
            "{} messages · {} chats",
            app.sync_messages,
            app.sync_chats
        )
    } else {
        "Preparing your chats".to_string()
    };
    let progress_line = if app.backfill_total > 0 {
        format!(
            "{} / {} chats checked",
            app.backfill_done,
            app.backfill_total
        )
    } else {
        "Loading everything at once...".to_string()
    };

    let content = Paragraph::new(vec![
        Line::from(Span::styled(
            "WspTerm",
            Style::default()
                .fg(GREEN)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled(
            status,
            Style::default()
                .fg(TEXT)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            bar,
            Style::default().fg(GREEN).bg(PANEL),
        )),
        Line::from(Span::styled(
            counts,
            Style::default().fg(MUTED),
        )),
        Line::from(Span::styled(
            progress_line,
            Style::default().fg(MUTED),
        )),
    ])
    .alignment(Alignment::Center)
    .style(Style::default().bg(PANEL))
    .block(
        Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(BORDER))
            .style(Style::default().bg(PANEL))
            .padding(Padding::uniform(1)),
    );

    frame.render_widget(content, horizontal[1]);
}

fn render_linking(frame: &mut Frame, area: Rect, app: &App) {
    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(2),
            Constraint::Min(1),
            Constraint::Length(1),
        ])
        .split(area);

    render_header(frame, layout[0], app, area.width);

    let instructions = Paragraph::new(vec![
        Line::from(Span::styled(
            "Link your WhatsApp",
            Style::default()
                .fg(GREEN)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            app.connection_status.as_str(),
            Style::default().fg(MUTED),
        )),
    ])
    .alignment(Alignment::Center)
    .style(Style::default().bg(BACKGROUND));

    frame.render_widget(instructions, layout[1]);

    let qr = Paragraph::new(app.qr_code.as_str())
        .alignment(Alignment::Center)
        .style(Style::default().fg(TEXT).bg(PANEL))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(BORDER))
                .style(Style::default().bg(PANEL))
                .padding(Padding::uniform(1)),
        );

    frame.render_widget(qr, layout[2]);

    let footer = Paragraph::new(" ESC back | Q quit ")
        .alignment(Alignment::Center)
        .style(Style::default().fg(MUTED).bg(PANEL));

    frame.render_widget(footer, layout[3]);
}

fn render_small_screen(frame: &mut Frame, area: Rect) {
    let message = Paragraph::new(vec![
        Line::from(Span::styled(
            "WspTerm",
            Style::default().fg(GREEN).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled(
            "Terminal too small",
            Style::default().fg(TEXT),
        )),
        Line::from(Span::styled(
            "Resize the terminal window.",
            Style::default().fg(MUTED),
        )),
    ])
    .alignment(Alignment::Center)
    .block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(BORDER)),
    );

    frame.render_widget(message, area);
}

fn render_header(frame: &mut Frame, area: Rect, app: &App, width: u16) {
    frame.render_widget(
        Block::default().style(Style::default().bg(PANEL)),
        area,
    );

    let right_width = if width >= 84 {
        46
    } else if width >= 60 {
        34
    } else {
        20
    }
    .min(width);
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Min(0),
            Constraint::Length(right_width),
        ])
        .split(area);

    let mut left = vec![
        Span::styled(
            "  Wsp",
            Style::default().fg(GREEN).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            "Term",
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        ),
    ];

    if app.screen == Screen::Home {
        let tabs: Vec<(Tab, &str)> = if app.edition == Edition::Lite {
            vec![(Tab::Chats, "Chats")]
        } else {
            vec![(Tab::Chats, "Chats"), (Tab::Llamadas, "Calls")]
        };

        left.push(Span::styled(
            "   ",
            Style::default().fg(BORDER),
        ));

        for (index, (tab, label)) in tabs.iter().enumerate() {
            if index > 0 {
                left.push(Span::styled(" ", Style::default().bg(PANEL)));
            }

            let selected = app.active_tab == *tab;

            left.push(Span::styled(
                format!(" {label} "),
                if selected {
                    Style::default()
                        .fg(GREEN)
                        .bg(SELECTED)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(MUTED).bg(PANEL)
                },
            ));
        }
    }

    frame.render_widget(
        Paragraph::new(Line::from(left)).style(Style::default().bg(PANEL)),
        chunks[0],
    );

    let mut right = Vec::new();
    let total_unread = app.total_unread();

    if total_unread > 0 {
        right.push(Span::styled(
            format!(" {} unread ", total_unread),
            Style::default()
                .fg(BACKGROUND)
                .bg(GREEN)
                .add_modifier(Modifier::BOLD),
        ));
        right.push(Span::styled(" ", Style::default().bg(PANEL)));
    }

    let (dot_color, sync_label) = match app.sync_state.as_str() {
        "synced" => {
            let age = relative_time(app.last_sync);
            let base = if age.is_empty() || age == "now" {
                "Synced now".to_string()
            } else {
                format!("Synced {age} ago")
            };
            let label = if width >= 84 && app.sync_messages > 0 {
                format!("{base} · {} msgs", app.sync_messages)
            } else {
                base
            };

            (GREEN, label)
        }
        "syncing" => (WARNING, "Syncing...".to_string()),
        "offline" => (DANGER, "Offline".to_string()),
        _ => (MUTED, "Connecting...".to_string()),
    };

    right.push(Span::styled("● ", Style::default().fg(dot_color)));
    right.push(Span::styled(
        sync_label,
        Style::default().fg(if app.sync_state == "synced" { MUTED } else { dot_color }),
    ));
    right.push(Span::styled("  ", Style::default().bg(PANEL)));

    frame.render_widget(
        Paragraph::new(Line::from(right))
            .alignment(Alignment::Right)
            .style(Style::default().bg(PANEL)),
        chunks[1],
    );
}

fn render_search(frame: &mut Frame, area: Rect, app: &App) {
    let mut spans = vec![Span::styled(
        "  /  ",
        Style::default()
            .fg(if app.search_active { GREEN } else { MUTED })
            .bg(PANEL_LIGHT)
            .add_modifier(Modifier::BOLD),
    )];

    if app.search_active {
        spans.push(Span::styled(
            app.search_query.clone(),
            Style::default().fg(TEXT).bg(PANEL_LIGHT),
        ));
        spans.push(Span::styled(
            "_",
            Style::default().fg(GREEN).bg(PANEL_LIGHT),
        ));
    } else if app.search_query.is_empty() {
        spans.push(Span::styled(
            "Search chats and contacts...",
            Style::default().fg(MUTED).bg(PANEL_LIGHT),
        ));
    } else {
        spans.push(Span::styled(
            app.search_query.clone(),
            Style::default().fg(TEXT).bg(PANEL_LIGHT),
        ));
    }

    let search = Paragraph::new(Line::from(spans))
        .style(Style::default().bg(PANEL_LIGHT));

    frame.render_widget(search, area);
}
fn render_content(frame: &mut Frame, area: Rect, app: &App) {
    let active_tab = if app.edition == Edition::Lite {
        Tab::Chats
    } else {
        app.active_tab
    };
    let panel_title = match active_tab {
        Tab::Chats => "  Chats  ",
        Tab::Llamadas => "  Calls  ",
    };
    let block = Block::default()
        .title(Span::styled(
            panel_title,
            Style::default().fg(MUTED).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(BORDER))
        .style(Style::default().bg(PANEL));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let (title, description) = match active_tab {
        Tab::Chats => {
            if !app.visible_chat_indices().is_empty() {
                render_chat_list(frame, inner, app);
                return;
            }

            if !app.search_query.trim().is_empty() {
                (
                    "No results",
                    "No chats or contacts match your search.",
                )
            } else {
                (
                    "No conversations",
                    "Your chats will appear here once WhatsApp connects.",
                )
            }
        }
        Tab::Llamadas => (
            "Calls",
            "Your call history will appear here.",
        ),
    };

    let centered = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(1),
            Constraint::Length(4),
            Constraint::Min(1),
        ])
        .split(inner);

    let empty_state = Paragraph::new(vec![
        Line::from(Span::styled(
            title,
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled(description, Style::default().fg(MUTED))),
    ])
    .alignment(Alignment::Center)
    .wrap(Wrap { trim: true });

    frame.render_widget(empty_state, centered[1]);
}

fn avatar_color(name: &str) -> Color {
    const COLORS: [Color; 6] = [
        ACCENT,
        Color::Rgb(167, 139, 250),
        Color::Rgb(251, 146, 60),
        Color::Rgb(45, 212, 191),
        Color::Rgb(244, 114, 182),
        Color::Rgb(250, 204, 21),
    ];

    let hash = name.bytes().fold(0usize, |acc, byte| {
        acc.wrapping_mul(31).wrapping_add(byte as usize)
    });

    COLORS[hash % COLORS.len()]
}

fn relative_time(timestamp: i64) -> String {
    if timestamp <= 0 {
        return String::new();
    }

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;

    let difference = now.saturating_sub(timestamp);

    if difference < 0 {
        return String::new();
    }

    match difference {
        0..=59 => "now".to_string(),
        60..=3599 => format!("{}m", difference / 60),
        3600..=86399 => format!("{}h", difference / 3600),
        86400..=172799 => "yesterday".to_string(),
        _ => format!("{}d", difference / 86400),
    }
}

fn truncate_text(text: &str, max_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();

    if chars.len() <= max_chars {
        return text.to_string();
    }

    if max_chars <= 3 {
        return ".".repeat(max_chars);
    }

    let mut result: String = chars.into_iter().take(max_chars - 3).collect();
    result.push_str("...");
    result
}

fn chat_preview(app: &App, chat_id: &str) -> (String, String) {
    let Some(messages) = app.messages.get(chat_id) else {
        return ("No messages yet".to_string(), String::new());
    };

    let Some(message) = messages.last() else {
        return ("No messages yet".to_string(), String::new());
    };

    let mut preview = message.text.replace('\n', " ");

    if message.from_me {
        preview = format!("You: {}", preview);
    }

    if preview.trim().is_empty() {
        preview = "Message".to_string();
    }

    (preview, relative_time(message.timestamp))
}


fn render_chat_list(frame: &mut Frame, area: Rect, app: &App) {
    if area.height == 0 || area.width == 0 {
        return;
    }

    let width = area.width as usize;
    let visible = app.visible_chat_indices();
    let mut lines = Vec::with_capacity(visible.len() * 2);

    for (position, chat_index) in visible.iter().enumerate() {
        let Some(chat) = app.chats.get(*chat_index) else {
            continue;
        };

        let selected = position == app.selected_index;
        let background = if selected { SELECTED } else { PANEL };
        let (preview, time) = chat_preview(app, &chat.id);
        let color = avatar_color(&chat.name);
        let initial = chat
            .name
            .chars()
            .find(|c| c.is_alphabetic())
            .unwrap_or('?')
            .to_uppercase()
            .to_string();
        let unread = chat.unread;
        let badge = if unread > 0 {
            format!(" {} ", unread)
        } else {
            String::new()
        };
        let time_part = if time.is_empty() {
            String::new()
        } else {
            format!("{} ", time)
        };
        let reserved = 2 + 3 + 1 + badge.chars().count() + time_part.chars().count() + 2;
        let name = truncate_text(
            &chat.name,
            width.saturating_sub(reserved).max(1),
        );

        let mut row = vec![
            Span::styled(
                if selected { "▌ " } else { "  " },
                Style::default()
                    .fg(if selected { GREEN } else { background })
                    .bg(background),
            ),
            Span::styled(
                format!(" {} ", initial),
                Style::default()
                    .fg(TEXT)
                    .bg(color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(" ", Style::default().bg(background)),
            Span::styled(
                name,
                Style::default()
                    .fg(if selected { GREEN } else { TEXT })
                    .bg(background)
                    .add_modifier(Modifier::BOLD),
            ),
        ];

        if unread > 0 {
            row.push(Span::styled(
                badge,
                Style::default()
                    .fg(BACKGROUND)
                    .bg(GREEN)
                    .add_modifier(Modifier::BOLD),
            ));
        }

        let used: usize = row
            .iter()
            .map(|span| span.content.chars().count())
            .sum();
        let pad = width
            .saturating_sub(used + time_part.chars().count())
            .max(1);

        row.push(Span::styled(" ".repeat(pad), Style::default().bg(background)));

        if !time_part.is_empty() {
            row.push(Span::styled(
                time_part,
                Style::default().fg(MUTED).bg(background),
            ));
        }

        lines.push(Line::from(row));

        let preview = truncate_text(&preview, width.saturating_sub(6).max(1));
        let used_preview = 5 + preview.chars().count();
        let mut second = vec![
            Span::styled("     ", Style::default().bg(background)),
            Span::styled(
                preview,
                Style::default()
                    .fg(if unread > 0 { TEXT } else { MUTED })
                    .bg(background)
                    .add_modifier(if unread > 0 {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    }),
            ),
        ];

        second.push(Span::styled(
            " ".repeat(width.saturating_sub(used_preview).max(1)),
            Style::default().bg(background),
        ));

        lines.push(Line::from(second));
    }

    let visible_height = area.height as usize;
    let selected_line = app.selected_index.saturating_mul(2);
    let scroll = selected_line
        .saturating_sub(visible_height.saturating_sub(2))
        .min(u16::MAX as usize) as u16;

    let list = Paragraph::new(lines)
        .scroll((scroll, 0))
        .style(Style::default().bg(PANEL));

    frame.render_widget(list, area);
}

fn render_sticker_picker(frame: &mut Frame, area: Rect, app: &App) {
    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(1),
            Constraint::Length(1),
        ])
        .split(area);

    let chat_name = app
        .selected_chat()
        .map(|chat| chat.name.as_str())
        .unwrap_or("Chat");

    let header = Paragraph::new(Line::from(vec![
        Span::styled(
            " ‹ ",
            Style::default().fg(GREEN).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("Stickers for {}", chat_name),
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        ),
    ]))
    .style(Style::default().bg(PANEL))
    .block(
        Block::default()
            .borders(Borders::BOTTOM)
            .border_style(Style::default().fg(BORDER)),
    );

    frame.render_widget(header, layout[0]);

    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(38),
            Constraint::Percentage(62),
        ])
        .split(layout[1]);

    let list_block = Block::default()
        .title(Span::styled(
            format!(" STICKERS ({}) ", app.sticker_library.len()),
            Style::default().fg(GREEN).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(BORDER))
        .style(Style::default().bg(PANEL));

    let list_inner = list_block.inner(columns[0]);
    frame.render_widget(list_block, columns[0]);

    let preview_block = Block::default()
        .title(Span::styled(
            " PREVIEW ",
            Style::default().fg(GREEN).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(BORDER))
        .style(Style::default().bg(PANEL));

    let preview_inner = preview_block.inner(columns[1]);
    frame.render_widget(preview_block, columns[1]);

    if app.sticker_loading && app.sticker_library.is_empty() {
        let loading = Paragraph::new(vec![
            Line::from(Span::styled(
                "Loading WhatsApp stickers...",
                Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
            )),
            Line::from(""),
            Line::from(Span::styled(
                "Reading your favorites and chat stickers.",
                Style::default().fg(MUTED),
            )),
        ])
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: true });

        let centered = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Min(1),
                Constraint::Length(4),
                Constraint::Min(1),
            ])
            .split(preview_inner);

        frame.render_widget(loading, centered[1]);
    } else if app.sticker_library.is_empty() {
        let hint = Paragraph::new(vec![
            Line::from(Span::styled(
                "No stickers in your account",
                Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
            )),
            Line::from(""),
            Line::from(Span::styled(
                "Stickers you send, receive or mark as",
                Style::default().fg(MUTED),
            )),
            Line::from(Span::styled(
                "favorites will appear here.",
                Style::default().fg(MUTED),
            )),
        ])
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: true });

        let centered = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Min(1),
                Constraint::Length(4),
                Constraint::Min(1),
            ])
            .split(preview_inner);

        frame.render_widget(hint, centered[1]);
    } else {
        let max_width = (list_inner.width as usize).saturating_sub(3).max(1);
        let visible_height = list_inner.height as usize;
        let start = if visible_height == 0 {
            0
        } else {
            app.selected_sticker
                .saturating_sub(visible_height.saturating_sub(1))
        };
        let end = app
            .sticker_library
            .len()
            .min(start.saturating_add(visible_height.max(1)));
        let mut lines = Vec::with_capacity(end.saturating_sub(start));

        for (index, entry) in app
            .sticker_library
            .iter()
            .enumerate()
            .skip(start)
            .take(end.saturating_sub(start))
        {
            let selected = index == app.selected_sticker;
            let background = if selected { PANEL_LIGHT } else { PANEL };
            let label = if entry.favorite {
                format!("★ {}", entry.name)
            } else {
                entry.name.clone()
            };
            let name = truncate_text(&label, max_width);

            lines.push(Line::from(vec![
                Span::styled(
                    if selected { "▌ " } else { "  " },
                    Style::default().fg(GREEN).bg(background),
                ),
                Span::styled(
                    name,
                    Style::default()
                        .fg(if selected { GREEN } else { TEXT })
                        .bg(background)
                        .add_modifier(if selected {
                            Modifier::BOLD
                        } else {
                            Modifier::empty()
                        }),
                ),
            ]));
        }

        let list = Paragraph::new(lines).style(Style::default().bg(PANEL));

        frame.render_widget(list, list_inner);

        if let Some(protocol) = app.selected_sticker_preview_protocol() {
            let image_area = protocol.area();

            let left = preview_inner
                .width
                .saturating_sub(image_area.width)
                / 2;

            let top = preview_inner
                .height
                .saturating_sub(image_area.height)
                / 2;

            let target = Rect {
                x: preview_inner.x.saturating_add(left),
                y: preview_inner.y.saturating_add(top),
                width: image_area.width.min(preview_inner.width),
                height: image_area.height.min(preview_inner.height),
            };

            frame.render_widget(StickerWidget::new(protocol), target);
        } else if let Some(image) = app.selected_sticker_preview_image() {
            let lines = sticker_lines(image, PANEL);
            let content = Paragraph::new(Text::from(lines))
                .alignment(Alignment::Center)
                .style(Style::default().bg(PANEL));

            let image_rows = (image.height as usize).div_ceil(4).max(1) as u16;
            let top = preview_inner
                .height
                .saturating_sub(image_rows)
                / 2;

            let target = Rect {
                x: preview_inner.x,
                y: preview_inner.y.saturating_add(top),
                width: preview_inner.width,
                height: preview_inner.height.saturating_sub(top),
            };

            frame.render_widget(content, target);
        } else {
            let name = app
                .sticker_library
                .get(app.selected_sticker)
                .map(|entry| entry.name.as_str())
                .unwrap_or("");

            let error = Paragraph::new(vec![
                Line::from(Span::styled(
                    "Could not show preview",
                    Style::default().fg(MUTED),
                )),
                Line::from(""),
                Line::from(Span::styled(
                    name.to_string(),
                    Style::default().fg(TEXT),
                )),
            ])
            .alignment(Alignment::Center)
            .wrap(Wrap { trim: true });

            let centered = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Min(1),
                    Constraint::Length(3),
                    Constraint::Min(1),
                ])
                .split(preview_inner);

            frame.render_widget(error, centered[1]);
        }
    }

    let native_images = app
        .image_picker
        .as_ref()
        .is_some_and(|picker| {
            !matches!(picker.protocol_type(), ProtocolType::Halfblocks)
        });

    let footer_text = if native_images {
        " ↑↓ select | ENTER send | ESC back "
    } else {
        " ↑↓ | ENTER send | ESC | Images: enable terminal.integrated.enableImages "
    };

    let footer = Paragraph::new(footer_text)
        .alignment(Alignment::Center)
        .style(Style::default().fg(MUTED).bg(PANEL));

    frame.render_widget(footer, layout[2]);
}
fn render_conversation_header(frame: &mut Frame, area: Rect, app: &App) {
    let chat = app.selected_chat();
    let name = chat
        .map(|chat| chat.name.as_str())
        .unwrap_or("Conversation");
    let color = avatar_color(name);
    let initial = name
        .chars()
        .find(|c| c.is_alphabetic())
        .unwrap_or('?')
        .to_uppercase()
        .to_string();
    let count = app.selected_messages().len();

    let block = Block::default()
        .borders(Borders::BOTTOM)
        .border_style(Style::default().fg(BORDER))
        .style(Style::default().bg(PANEL));

    frame.render_widget(block, area);

    let inner = Rect {
        x: area.x,
        y: area.y,
        width: area.width,
        height: area.height.saturating_sub(1),
    };
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(4),
            Constraint::Min(0),
            Constraint::Length(14),
        ])
        .split(inner);

    frame.render_widget(
        Paragraph::new(" ‹ ")
            .style(
                Style::default()
                    .fg(GREEN)
                    .bg(PANEL)
                    .add_modifier(Modifier::BOLD),
            ),
        chunks[0],
    );

    frame.render_widget(
        Paragraph::new(format!(" {} ", initial))
            .style(
                Style::default()
                    .fg(TEXT)
                    .bg(color)
                    .add_modifier(Modifier::BOLD),
            ),
        chunks[1],
    );

    frame.render_widget(
        Paragraph::new(format!("  {}", name))
            .style(
                Style::default()
                    .fg(TEXT)
                    .bg(PANEL)
                    .add_modifier(Modifier::BOLD),
            ),
        chunks[2],
    );

    frame.render_widget(
        Paragraph::new(format!("{} msgs ", count))
            .alignment(Alignment::Right)
            .style(Style::default().fg(MUTED).bg(PANEL)),
        chunks[3],
    );
}
fn message_status(status: u8) -> (&'static str, Color) {
    match status {
        4 | 5 => ("✔✔", GREEN),
        3 => ("✔✔", MUTED),
        2 => ("✔", MUTED),
        _ => ("◷", MUTED),
    }
}

const BRAILLE_BITS: [[u8; 2]; 4] = [
    [0x01, 0x08],
    [0x02, 0x10],
    [0x04, 0x20],
    [0x40, 0x80],
];

fn sticker_rgb(
    image: &crate::stickers::StickerImage,
    x: usize,
    y: usize,
    background: [u8; 3],
) -> [u8; 3] {
    if x >= image.width as usize || y >= image.height as usize {
        return background;
    }

    let pixel = image.pixels[y * image.width as usize + x];

    if pixel[3] == 0 {
        return background;
    }

    let alpha = pixel[3] as u32;
    let inverse = 255 - alpha;

    [
        ((pixel[0] as u32 * alpha + background[0] as u32 * inverse) / 255) as u8,
        ((pixel[1] as u32 * alpha + background[1] as u32 * inverse) / 255) as u8,
        ((pixel[2] as u32 * alpha + background[2] as u32 * inverse) / 255) as u8,
    ]
}

fn distance_sq(a: [u8; 3], b: [u8; 3]) -> u32 {
    let red = a[0] as i32 - b[0] as i32;
    let green = a[1] as i32 - b[1] as i32;
    let blue = a[2] as i32 - b[2] as i32;

    (red * red + green * green + blue * blue) as u32
}

fn average_rgb(sum: [u32; 3], count: u32) -> [u8; 3] {
    [
        (sum[0] / count) as u8,
        (sum[1] / count) as u8,
        (sum[2] / count) as u8,
    ]
}

fn rgba_color(rgb: [u8; 3]) -> Color {
    Color::Rgb(rgb[0], rgb[1], rgb[2])
}

fn sticker_lines(
    image: &crate::stickers::StickerImage,
    background: Color,
) -> Vec<Line<'static>> {
    let background_rgb = match background {
        Color::Rgb(r, g, b) => [r, g, b],
        _ => [0, 0, 0],
    };

    let cell_cols = (image.width as usize).div_ceil(2);
    let cell_rows = (image.height as usize).div_ceil(4);
    let mut lines = Vec::with_capacity(cell_rows);

    for cell_y in 0..cell_rows {
        let mut spans = Vec::with_capacity(cell_cols);

        for cell_x in 0..cell_cols {
            let mut pixels = [[0u8; 3]; 8];

            for sub_y in 0..4 {
                for sub_x in 0..2 {
                    pixels[sub_y * 2 + sub_x] = sticker_rgb(
                        image,
                        cell_x * 2 + sub_x,
                        cell_y * 4 + sub_y,
                        background_rgb,
                    );
                }
            }

            let mut sums = [0u32; 3];

            for pixel in &pixels {
                sums[0] += pixel[0] as u32;
                sums[1] += pixel[1] as u32;
                sums[2] += pixel[2] as u32;
            }

            let mean = average_rgb(sums, 8);
            let mut farthest = mean;
            let mut max_distance = 0;

            for pixel in &pixels {
                let distance = distance_sq(*pixel, mean);

                if distance > max_distance {
                    max_distance = distance;
                    farthest = *pixel;
                }
            }

            if max_distance < 12 {
                let color = rgba_color(mean);

                spans.push(Span::styled(
                    " ",
                    Style::default().fg(color).bg(color),
                ));
                continue;
            }

            let mut color_a = mean;
            let mut color_b = farthest;
            let mut count_a = 8u32;
            let mut count_b = 0u32;

            for _ in 0..3 {
                let mut sum_a = [0u32; 3];
                let mut sum_b = [0u32; 3];
                let mut total_a = 0u32;
                let mut total_b = 0u32;

                for pixel in &pixels {
                    if distance_sq(*pixel, color_a) <= distance_sq(*pixel, color_b) {
                        sum_a[0] += pixel[0] as u32;
                        sum_a[1] += pixel[1] as u32;
                        sum_a[2] += pixel[2] as u32;
                        total_a += 1;
                    } else {
                        sum_b[0] += pixel[0] as u32;
                        sum_b[1] += pixel[1] as u32;
                        sum_b[2] += pixel[2] as u32;
                        total_b += 1;
                    }
                }

                if total_a > 0 {
                    color_a = average_rgb(sum_a, total_a);
                }

                if total_b > 0 {
                    color_b = average_rgb(sum_b, total_b);
                }

                count_a = total_a;
                count_b = total_b;
            }

            if count_b == 0 {
                let color = rgba_color(color_a);

                spans.push(Span::styled(
                    " ",
                    Style::default().fg(color).bg(color),
                ));
                continue;
            }

            let (background_color, foreground_color) = if count_a >= count_b {
                (color_a, color_b)
            } else {
                (color_b, color_a)
            };

            let mut mask = 0u8;

            for sub_y in 0..4 {
                for sub_x in 0..2 {
                    let pixel = pixels[sub_y * 2 + sub_x];

                    if distance_sq(pixel, foreground_color)
                        < distance_sq(pixel, background_color)
                    {
                        mask |= BRAILLE_BITS[sub_y][sub_x];
                    }
                }
            }

            let cell_background = rgba_color(background_color);
            let foreground = rgba_color(foreground_color);

            if mask == 0 {
                spans.push(Span::styled(
                    " ",
                    Style::default().fg(cell_background).bg(cell_background),
                ));
                continue;
            }

            let symbol = char::from_u32(0x2800 + mask as u32).unwrap_or(' ');

            spans.push(Span::styled(
                symbol.to_string(),
                Style::default().fg(foreground).bg(cell_background),
            ));
        }

        lines.push(Line::from(spans));
    }

    lines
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

fn message_lines(
    message: &crate::Message,
    app: &App,
    background: Color,
) -> Vec<Line<'static>> {
    if app.edition == Edition::Normal {
        if app.media_protocol(&message.id).is_some() {
            return Vec::new();
        }

        if is_sticker_text(&message.text) {
            if let Some(image) = app.stickers.get(&message.id) {
                return sticker_lines(image, background);
            }
        }
    }

    let mut lines: Vec<Vec<Span<'static>>> = message
        .text
        .split('\n')
        .map(|line| {
            vec![Span::styled(
                line.to_string(),
                Style::default().fg(TEXT),
            )]
        })
        .collect();

    if lines.is_empty() {
        lines.push(vec![Span::styled(
            String::new(),
            Style::default().fg(TEXT),
        )]);
    }

    if message.from_me {
        let (ticks, color) = message_status(message.status);

        if let Some(last_line) = lines.last_mut() {
            last_line.push(Span::raw("  "));
            last_line.push(Span::styled(
                ticks.to_string(),
                Style::default()
                    .fg(color)
                    .add_modifier(Modifier::BOLD),
            ));
        }
    }

    lines.into_iter().map(Line::from).collect()
}

fn render_message_area(frame: &mut Frame, area: Rect, app: &App) {
    let area = Rect {
        x: area.x.saturating_add(2),
        y: area.y.saturating_add(1),
        width: area.width.saturating_sub(4),
        height: area.height.saturating_sub(2),
    };
    let messages = app.selected_messages();

    if messages.is_empty() {
        let empty = Paragraph::new(vec![
            Line::from(Span::styled(
                "No messages yet",
                Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
            )),
            Line::from(""),
            Line::from(Span::styled(
                "Type below to start the conversation.",
                Style::default().fg(MUTED),
            )),
        ])
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: true });

        frame.render_widget(empty, area);
        return;
    }

    let max_bubble_width = ((area.width as usize * 90) / 100)
        .max(12)
        .min(area.width as usize);

    let mut heights = Vec::with_capacity(messages.len());
    let mut total_height = 0usize;

    for message in messages {
        let tick_rows = usize::from(message.from_me);

        if app.edition == Edition::Normal {
            if let Some(protocol) = app.media_protocol(&message.id) {
                let size = protocol.area();
                let content_width = (size.width as usize)
                    .max(16)
                    .min(max_bubble_width);
                let caption_rows = if is_image_text(&message.text) {
                    image_caption_rows(&message.text, content_width)
                } else {
                    0
                };
                let bubble_height = size.height.max(1) as usize
                    + caption_rows
                    + tick_rows;

                heights.push((content_width as u16, bubble_height));
                total_height += bubble_height + 1;
                continue;
            }

            if is_sticker_text(&message.text) {
                if let Some(image) = app.stickers.get(&message.id) {
                    let cell_cols = (image.width as usize).div_ceil(2);
                    let cell_rows = (image.height as usize).div_ceil(4);
                    let bubble_width = cell_cols.max(1).min(max_bubble_width);
                    let bubble_height = cell_rows.max(1) + tick_rows;

                    heights.push((bubble_width as u16, bubble_height));
                    total_height += bubble_height + 1;
                    continue;
                }
            }
        }

        let status_width = if message.from_me { 4 } else { 0 };

        let text_width = message
            .text
            .split('\n')
            .map(|line| line.chars().count())
            .max()
            .unwrap_or(1);

        let bubble_width = (text_width + status_width + 4)
            .max(16)
            .min(max_bubble_width);

        let content_width = bubble_width.saturating_sub(4).max(1);

        let mut text_height = 0usize;
        let text_lines: Vec<&str> = message.text.split('\n').collect();

        for (index, line) in text_lines.iter().enumerate() {
            let mut line_width = line.chars().count().max(1);

            if message.from_me && index == text_lines.len() - 1 {
                line_width += status_width;
            }

            text_height += line_width.div_ceil(content_width);
        }

        let bubble_height = text_height.max(1) + 2;

        heights.push((bubble_width as u16, bubble_height));
        total_height += bubble_height + 1;
    }

    let max_scroll = total_height.saturating_sub(area.height as usize);

    let scroll = max_scroll.saturating_sub(
        app.conversation_scroll.min(max_scroll),
    );

    let mut current_y = 0usize;

    for (index, message) in messages.iter().enumerate() {
        let (bubble_width, bubble_height) = heights[index];

        let message_start = current_y;
        let message_end = current_y + bubble_height;

        let visible_start = message_start.saturating_sub(scroll);
        let visible_end = message_end.saturating_sub(scroll);

        if visible_end > 0 && visible_start < area.height as usize {
            let top = visible_start;
            let bottom = visible_end.min(area.height as usize);

            if bottom > top {
                let row_area = Rect {
                    x: area.x,
                    y: area.y + top as u16,
                    width: area.width,
                    height: (bottom - top) as u16,
                };

                let columns = if message.from_me {
                    Layout::default()
                        .direction(Direction::Horizontal)
                        .constraints([
                            Constraint::Min(0),
                            Constraint::Length(bubble_width),
                        ])
                        .split(row_area)
                } else {
                    Layout::default()
                        .direction(Direction::Horizontal)
                        .constraints([
                            Constraint::Length(bubble_width),
                            Constraint::Min(0),
                        ])
                        .split(row_area)
                };

                let bubble_area = if message.from_me {
                    columns[1]
                } else {
                    columns[0]
                };

                let background = if message.from_me {
                    OUTGOING
                } else {
                    INCOMING
                };

                let skipped_rows = scroll
                    .saturating_sub(message_start)
                    .min(u16::MAX as usize) as u16;

                let protocol = if app.edition == Edition::Normal {
                    app.media_protocol(&message.id)
                } else {
                    None
                };

                let sticker_image = if app.edition == Edition::Normal
                    && is_sticker_text(&message.text)
                {
                    app.stickers.get(&message.id)
                } else {
                    None
                };

                if protocol.is_some() || sticker_image.is_some() {
                    let caption = if is_image_text(&message.text) {
                        image_caption(&message.text)
                    } else {
                        ""
                    };
                    let caption_rows = if caption.is_empty() {
                        0
                    } else {
                        image_caption_rows(&message.text, bubble_width as usize)
                    };
                    let image_height = bubble_height
                        .saturating_sub(usize::from(message.from_me))
                        .saturating_sub(caption_rows)
                        as u16;

                    if skipped_rows == 0 {
                        if let Some(protocol) = protocol {
                            let size = protocol.area();

                            if bubble_area.width >= size.width
                                && bubble_area.height >= size.height
                            {
                                let image_area = Rect {
                                    x: if message.from_me {
                                        bubble_area.x
                                            + bubble_area.width.saturating_sub(size.width)
                                    } else {
                                        bubble_area.x
                                    },
                                    y: bubble_area.y,
                                    width: size.width,
                                    height: size.height,
                                };

                                frame.render_widget(
                                    StickerWidget::new(protocol),
                                    image_area,
                                );
                            }
                        } else if let Some(image) = sticker_image {
                            let image_area = Rect {
                                x: bubble_area.x,
                                y: bubble_area.y,
                                width: bubble_area.width,
                                height: image_height.min(bubble_area.height),
                            };

                            let lines = sticker_lines(image, BACKGROUND);
                            let paragraph = Paragraph::new(Text::from(lines))
                                .style(Style::default().bg(BACKGROUND));

                            frame.render_widget(paragraph, image_area);
                        }

                        if !caption.is_empty() {
                            let caption_area = Rect {
                                x: bubble_area.x,
                                y: bubble_area.y.saturating_add(image_height),
                                width: bubble_area.width,
                                height: caption_rows as u16,
                            };
                            let caption_paragraph = Paragraph::new(caption.to_string())
                                .style(Style::default().fg(TEXT).bg(BACKGROUND))
                                .wrap(Wrap { trim: false });

                            frame.render_widget(caption_paragraph, caption_area);
                        }

                        if message.from_me
                            && bubble_area.height > image_height
                        {
                            let (ticks, color) = message_status(message.status);
                            let tick_area = Rect {
                                x: bubble_area.x,
                                y: bubble_area
                                    .y
                                    .saturating_add(image_height)
                                    .saturating_add(caption_rows as u16),
                                width: bubble_area.width,
                                height: 1,
                            };

                            let tick_line = Paragraph::new(Line::from(Span::styled(
                                ticks,
                                Style::default()
                                    .fg(color)
                                    .add_modifier(Modifier::BOLD),
                            )))
                            .alignment(Alignment::Right)
                            .style(Style::default().bg(BACKGROUND));

                            frame.render_widget(tick_line, tick_area);
                        }
                    }
                } else {
                    let lines = message_lines(message, app, background);

                    let border_color = if message.from_me {
                        OUTGOING_BORDER
                    } else {
                        INCOMING_BORDER
                    };

                    let bubble = Paragraph::new(Text::from(lines))
                        .style(Style::default().fg(TEXT).bg(background))
                        .scroll((skipped_rows, 0))
                        .wrap(Wrap { trim: true })
                        .block(
                            Block::default()
                                .borders(Borders::ALL)
                                .border_type(BorderType::Rounded)
                                .border_style(Style::default().fg(border_color))
                                .style(Style::default().bg(background))
                                .padding(Padding::new(1, 1, 0, 0)),
                        );

                    frame.render_widget(bubble, bubble_area);
                }
            }
        }

        current_y += bubble_height + 1;
    }
}

fn render_message_input(frame: &mut Frame, area: Rect, app: &App) {
    let content = if app.message_input.is_empty() {
        "Type a message...".to_string()
    } else {
        app.message_input.clone()
    };

    let border_color = if app.message_input.is_empty() {
        BORDER
    } else {
        GREEN
    };

    let inner_width = area.width.saturating_sub(4).max(1) as usize;

    let total_lines: usize = content
        .split('\n')
        .map(|line| {
            line.chars()
                .count()
                .max(1)
                .div_ceil(inner_width)
        })
        .sum();

    let visible_lines = area.height.saturating_sub(2) as usize;

    let scroll = total_lines
        .saturating_sub(visible_lines)
        .min(u16::MAX as usize) as u16;

    let input = Paragraph::new(content)
        .style(
            Style::default()
                .fg(if app.message_input.is_empty() {
                    MUTED
                } else {
                    TEXT
                })
                .bg(PANEL_LIGHT),
        )
        .wrap(Wrap { trim: false })
        .scroll((scroll, 0))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(border_color))
                .padding(Padding::new(1, 1, 0, 0)),
        );

    frame.render_widget(input, area);
}

fn render_conversation_footer(frame: &mut Frame, area: Rect, app: &App) {
    let text = if !app.send_status.is_empty() {
        format!(" {} ", app.send_status)
    } else if app.edition == crate::Edition::Lite {
        " ↑↓ scroll · ENTER send · ESC back ".to_string()
    } else {
        " ↑↓ scroll · ENTER send · TAB stickers · CTRL+O image · ESC back "
            .to_string()
    };

    let footer = Paragraph::new(text)
        .alignment(Alignment::Center)
        .style(
            Style::default()
                .fg(if app.send_status.starts_with("Error") {
                    Color::Rgb(255, 100, 100)
                } else {
                    MUTED
                })
                .bg(PANEL),
        );

    frame.render_widget(footer, area);
}

fn render_footer(frame: &mut Frame, area: Rect, app: &App) {
    let text = if app.search_active {
        " ENTER confirm | ESC cancel ".to_string()
    } else if !app.send_status.is_empty() {
        format!(" {} ", app.send_status)
    } else {
        " ↑↓ select · ENTER open · U unread · DEL delete · / search · Q quit · E alias "
            .to_string()
    };

    let color = if app.send_status.starts_with("Error") {
        Color::Rgb(255, 100, 100)
    } else {
        MUTED
    };

    let footer = Paragraph::new(text)
        .alignment(Alignment::Center)
        .style(Style::default().fg(color).bg(PANEL));

    frame.render_widget(footer, area);
}

