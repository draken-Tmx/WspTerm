
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Padding, Paragraph, Wrap},
};

use std::time::{SystemTime, UNIX_EPOCH};

use crate::{App, Screen, Tab};

const GREEN: Color = Color::Rgb(37, 211, 102);
const BACKGROUND: Color = Color::Rgb(10, 14, 17);
const PANEL: Color = Color::Rgb(19, 26, 30);
const PANEL_LIGHT: Color = Color::Rgb(27, 36, 41);
const BORDER: Color = Color::Rgb(42, 54, 60);
const TEXT: Color = Color::Rgb(232, 238, 240);
const MUTED: Color = Color::Rgb(125, 143, 150);

const INCOMING: Color = Color::Rgb(32, 44, 51);
const OUTGOING: Color = Color::Rgb(0, 92, 75);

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
        Screen::Home => render_home(frame, area, app),
        Screen::Conversation => render_conversation(frame, area, app),
        Screen::Linking => render_linking(frame, area, app),
        Screen::Status => render_status(frame, area, app),
    }
}

fn render_home(frame: &mut Frame, area: Rect, app: &App) {
    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Min(5),
            Constraint::Length(1),
        ])
        .split(area);

    render_header(frame, layout[0], area.width);
    render_tabs(frame, layout[1], app, area.width);
    render_search(frame, layout[2], app);
    render_content(frame, layout[3], app);
    render_footer(frame, layout[4], app);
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
            Constraint::Length(3),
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

fn render_linking(frame: &mut Frame, area: Rect, app: &App) {
    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Min(1),
            Constraint::Length(1),
        ])
        .split(area);

    render_header(frame, layout[0], area.width);

    let instructions = Paragraph::new(vec![
        Line::from(Span::styled(
            "VINCULAR DISPOSITIVO",
            Style::default()
                .fg(GREEN)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            app.connection_status.as_str(),
            Style::default().fg(TEXT),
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

    let footer = Paragraph::new(" ESC volver | Q salir ")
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
            "Terminal demasiado pequeña",
            Style::default().fg(TEXT),
        )),
        Line::from(Span::styled(
            "Agrandá el área de la terminal.",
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

fn render_header(frame: &mut Frame, area: Rect, width: u16) {
    let subtitle = if width >= 55 {
        "  WHATSAPP TERMINAL CLIENT"
    } else {
        ""
    };

    let header = Paragraph::new(Line::from(vec![
        Span::styled(
            " Wsp",
            Style::default().fg(GREEN).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            "Term",
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            subtitle,
            Style::default().fg(MUTED).add_modifier(Modifier::BOLD),
        ),
    ]))
    .style(Style::default().bg(PANEL))
    .block(
        Block::default()
            .borders(Borders::BOTTOM)
            .border_style(Style::default().fg(BORDER)),
    );

    frame.render_widget(header, area);
}

fn render_tabs(frame: &mut Frame, area: Rect, app: &App, width: u16) {
    let compact = width < 42;

    let labels = if compact {
        ["CHATS", "ESTADOS", "LLAMADAS"]
    } else {
        ["  CHATS  ", "  ESTADOS  ", "  LLAMADAS  "]
    };

    let tabs = [Tab::Chats, Tab::Estados, Tab::Llamadas];

    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(34),
            Constraint::Percentage(33),
            Constraint::Percentage(33),
        ])
        .split(area);

    for index in 0..3 {
        let selected = app.active_tab == tabs[index];
        let color = if selected { GREEN } else { MUTED };

        let label = Paragraph::new(vec![
            Line::from(Span::styled(
                labels[index],
                Style::default().fg(color).add_modifier(if selected {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
            )),
            Line::from(Span::styled(
                if selected { "━━━━" } else { "    " },
                Style::default().fg(GREEN),
            )),
        ])
        .alignment(Alignment::Center)
        .style(Style::default().bg(PANEL));

        frame.render_widget(label, chunks[index]);
    }
}

fn render_search(frame: &mut Frame, area: Rect, app: &App) {
    let content = if app.search_active {
        format!("  > {}_", app.search_query)
    } else if app.search_query.is_empty() {
        "  Buscar conversaciones...".to_string()
    } else {
        format!("  {}", app.search_query)
    };

    let border_color = if app.search_active { GREEN } else { BORDER };

    let search = Paragraph::new(content)
        .style(
            Style::default()
                .fg(if app.search_active { TEXT } else { MUTED })
                .bg(PANEL_LIGHT),
        )
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(border_color)),
        );

    frame.render_widget(search, area);
}

fn render_content(frame: &mut Frame, area: Rect, app: &App) {
    let block = Block::default()
        .title(Span::styled(
            "  WSPTERM  ",
            Style::default().fg(GREEN).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(BORDER))
        .style(Style::default().bg(BACKGROUND));

    let inner = block.inner(area);
    frame.render_widget(block, area);

    let (title, description) = match app.active_tab {
        Tab::Chats => {
            if !app.visible_chat_indices().is_empty() {
                render_chat_list(frame, inner, app);
                return;
            }

            if !app.search_query.trim().is_empty() {
                (
                    "Sin resultados",
                    "No se encontraron chats ni contactos con esa búsqueda.",
                )
            } else {
                (
                    "No hay conversaciones",
                    "Cuando conectemos WhatsApp, tus chats aparecerán acá.",
                )
            }
        }
        Tab::Estados => {
            if !app.statuses.is_empty() {
                render_status_list(frame, inner, app);
                return;
            }

            (
                "Estados",
                "Los estados disponibles aparecerán acá.",
            )
        }
        Tab::Llamadas => (
            "Llamadas",
            "Tu historial de llamadas aparecerá acá.",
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

fn initials(name: &str) -> String {
    let mut words = name.split_whitespace();

    let first = words.next().and_then(|word| word.chars().next());
    let second = words.next().and_then(|word| word.chars().next());

    match (first, second) {
        (Some(a), Some(b)) => format!("{}{}", a, b).to_uppercase(),
        (Some(a), None) => a.to_uppercase().to_string(),
        _ => "??".to_string(),
    }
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
        0..=59 => "ahora".to_string(),
        60..=3599 => format!("{}m", difference / 60),
        3600..=86399 => format!("{}h", difference / 3600),
        86400..=172799 => "ayer".to_string(),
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
        return ("Todavía no hay mensajes".to_string(), String::new());
    };

    let Some(message) = messages.last() else {
        return ("Todavía no hay mensajes".to_string(), String::new());
    };

    let mut preview = message.text.replace('\n', " ");

    if message.from_me {
        preview = format!("Tu: {}", preview);
    }

    if preview.trim().is_empty() {
        preview = "Mensaje".to_string();
    }

    (preview, relative_time(message.timestamp))
}

fn render_chat_list(frame: &mut Frame, area: Rect, app: &App) {
    if area.height == 0 || area.width == 0 {
        return;
    }

    let visible = app.visible_chat_indices();
    let mut lines = Vec::new();

    for (position, chat_index) in visible.iter().enumerate() {
        let Some(chat) = app.chats.get(*chat_index) else {
            continue;
        };

        let selected = position == app.selected_index;
        let background = if selected { PANEL_LIGHT } else { BACKGROUND };

        let (preview, time) = chat_preview(app, &chat.id);

        let avatar = initials(&chat.name);
        let max_name_width =
            (area.width as usize).saturating_sub(avatar.len() + 8);

        let name = truncate_text(&chat.name, max_name_width.max(1));
        let preview = truncate_text(
            &preview,
            (area.width as usize).saturating_sub(8).max(1),
        );

        lines.push(Line::from(vec![
            Span::styled(
                if selected { "▌ " } else { "  " },
                Style::default().fg(GREEN).bg(background),
            ),
            Span::styled(
                format!("[{}]", avatar),
                Style::default()
                    .fg(GREEN)
                    .bg(background)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled("  ", Style::default().bg(background)),
            Span::styled(
                name,
                Style::default()
                    .fg(if selected { GREEN } else { TEXT })
                    .bg(background)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("  {}", time),
                Style::default().fg(MUTED).bg(background),
            ),
        ]));

        lines.push(Line::from(vec![
            Span::styled("    ", Style::default().bg(background)),
            Span::styled(
                preview,
                Style::default()
                    .fg(if selected { TEXT } else { MUTED })
                    .bg(background),
            ),
        ]));

        lines.push(Line::from(Span::styled(
            "  ─────────────────────────────────────────────",
            Style::default().fg(BORDER).bg(BACKGROUND),
        )));
    }

    let visible_height = area.height as usize;
    let selected_line = app.selected_index.saturating_mul(3);

    let scroll = selected_line
        .saturating_sub(visible_height.saturating_sub(3))
        .min(u16::MAX as usize) as u16;

    let list = Paragraph::new(lines)
        .scroll((scroll, 0))
        .style(Style::default().bg(BACKGROUND));

    frame.render_widget(list, area);
}

fn render_status_list(frame: &mut Frame, area: Rect, app: &App) {
    if area.height == 0 || area.width == 0 {
        return;
    }

    let mut lines = Vec::new();

    for (index, status) in app.statuses.iter().enumerate() {
        let selected = index == app.selected_status;
        let background = if selected { PANEL_LIGHT } else { BACKGROUND };

        let avatar = initials(&status.sender_name);
        let max_name_width =
            (area.width as usize).saturating_sub(avatar.len() + 8);

        let name = truncate_text(&status.sender_name, max_name_width.max(1));
        let preview = truncate_text(
            &status.text.replace('\n', " "),
            (area.width as usize).saturating_sub(8).max(1),
        );

        lines.push(Line::from(vec![
            Span::styled(
                if selected { "▌ " } else { "  " },
                Style::default().fg(GREEN).bg(background),
            ),
            Span::styled(
                format!("[{}]", avatar),
                Style::default()
                    .fg(GREEN)
                    .bg(background)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled("  ", Style::default().bg(background)),
            Span::styled(
                name,
                Style::default()
                    .fg(if selected { GREEN } else { TEXT })
                    .bg(background)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("  {}", relative_time(status.timestamp)),
                Style::default().fg(MUTED).bg(background),
            ),
        ]));

        lines.push(Line::from(vec![
            Span::styled("    ", Style::default().bg(background)),
            Span::styled(
                preview,
                Style::default()
                    .fg(if selected { TEXT } else { MUTED })
                    .bg(background),
            ),
        ]));

        lines.push(Line::from(Span::styled(
            "  ─────────────────────────────────────────────",
            Style::default().fg(BORDER).bg(BACKGROUND),
        )));
    }

    let visible_height = area.height as usize;
    let selected_line = app.selected_status.saturating_mul(3);

    let scroll = selected_line
        .saturating_sub(visible_height.saturating_sub(3))
        .min(u16::MAX as usize) as u16;

    let list = Paragraph::new(lines)
        .scroll((scroll, 0))
        .style(Style::default().bg(BACKGROUND));

    frame.render_widget(list, area);
}

fn render_status(frame: &mut Frame, area: Rect, app: &App) {
    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(1),
            Constraint::Length(1),
        ])
        .split(area);

    let name = app
        .selected_status()
        .map(|status| status.sender_name.as_str())
        .unwrap_or("Estado");

    let header = Paragraph::new(Line::from(vec![
        Span::styled(
            " ‹ ",
            Style::default().fg(GREEN).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("Estado de {}", name),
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

    if let Some(status) = app.selected_status() {
        let mut lines = vec![
            Line::from(Span::styled(
                status.sender_name.clone(),
                Style::default()
                    .fg(GREEN)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from(Span::styled(
                relative_time(status.timestamp),
                Style::default().fg(MUTED),
            )),
            Line::from(""),
        ];

        for line in status.text.split('\n') {
            lines.push(Line::from(Span::styled(
                line.to_string(),
                Style::default().fg(TEXT),
            )));
        }

        let inner = Rect {
            x: layout[1].x.saturating_add(2),
            y: layout[1].y,
            width: layout[1].width.saturating_sub(4),
            height: layout[1].height,
        };

        let content = Paragraph::new(lines)
            .style(Style::default().bg(PANEL_LIGHT))
            .wrap(Wrap { trim: false })
            .scroll((
                app.status_scroll.min(u16::MAX as usize) as u16,
                0,
            ))
            .block(
                Block::default()
                    .style(Style::default().bg(PANEL_LIGHT))
                    .padding(Padding::new(1, 1, 1, 1)),
            );

        frame.render_widget(content, inner);
    }

    let footer =
        Paragraph::new(" ESC volver | ←→ cambiar estado | ↑↓ desplazar ")
            .alignment(Alignment::Center)
            .style(Style::default().fg(MUTED).bg(PANEL));

    frame.render_widget(footer, layout[2]);
}

fn render_conversation_header(frame: &mut Frame, area: Rect, app: &App) {
    let name = app
        .selected_chat()
        .map(|chat| chat.name.as_str())
        .unwrap_or("Conversación");

    let header = Paragraph::new(Line::from(vec![
        Span::styled(
            " ‹ ",
            Style::default().fg(GREEN).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            name,
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        ),
    ]))
    .style(Style::default().bg(PANEL))
    .block(
        Block::default()
            .borders(Borders::BOTTOM)
            .border_style(Style::default().fg(BORDER)),
    );

    frame.render_widget(header, area);
}

fn message_status(status: u8) -> (&'static str, Color) {
    match status {
        4 | 5 => ("✔✔", GREEN),
        3 => ("✔✔", MUTED),
        2 => ("✔", MUTED),
        _ => ("◷", MUTED),
    }
}

fn message_lines(message: &crate::Message) -> Vec<Line<'static>> {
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
        y: area.y,
        width: area.width.saturating_sub(4),
        height: area.height,
    };

    let messages = app.selected_messages();

    if messages.is_empty() {
        let empty = Paragraph::new(vec![
            Line::from(Span::styled(
                "Todavía no hay mensajes",
                Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
            )),
            Line::from(""),
            Line::from(Span::styled(
                "Escribí abajo para iniciar la conversación.",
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

    total_height = total_height.saturating_sub(1);

    let max_scroll = total_height.saturating_sub(area.height as usize);

    // conversation_scroll = 0 significa estar abajo del todo.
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

                let bubble = Paragraph::new(Text::from(message_lines(message)))
                    .style(Style::default().fg(TEXT).bg(background))
                    .wrap(Wrap { trim: true })
                    .scroll((skipped_rows, 0))
                    .block(
                        Block::default()
                            .style(Style::default().bg(background))
                            .padding(Padding::new(1, 1, 1, 1)),
                    );

                frame.render_widget(bubble, bubble_area);
            }
        }

        current_y += bubble_height + 1;
    }
}

fn render_message_input(frame: &mut Frame, area: Rect, app: &App) {
    let content = if app.message_input.is_empty() {
        "Escribir un mensaje...".to_string()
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
                .border_style(Style::default().fg(border_color))
                .padding(Padding::new(1, 1, 0, 0)),
        );

    frame.render_widget(input, area);
}

fn render_conversation_footer(frame: &mut Frame, area: Rect, app: &App) {
    let text = if app.send_status.is_empty() {
        " ↑↓ mover | PGUP/PGDN página | HOME/END extremos | ENTER enviar ".to_string()
    } else {
        format!(" {} ", app.send_status)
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
        " ENTER confirmar | ESC cancelar "
    } else if app.active_tab == Tab::Estados {
        " ↑↓ seleccionar | ENTER ver | / buscar contactos | Q salir "
    } else {
        " ↑↓ seleccionar | ENTER abrir | / buscar contactos | Q salir "
    };

    let footer = Paragraph::new(text)
        .alignment(Alignment::Center)
        .style(Style::default().fg(MUTED).bg(PANEL));

    frame.render_widget(footer, area);
}

