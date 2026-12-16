use ratatui::{
    Frame,
    layout::{
        Alignment,
        Constraint,
        Direction,
        Layout,
    },
    style::{
        Color,
        Modifier,
        Style,
    },
    text::{
        Line,
        Span,
    },
    widgets::{
        Block,
        Borders,
        Paragraph,
        Wrap,
    },
};

use crate::{App, Tab};

const GREEN: Color = Color::Rgb(37, 211, 102);
const BACKGROUND: Color = Color::Rgb(13, 17, 20);
const PANEL: Color = Color::Rgb(22, 27, 31);
const BORDER: Color = Color::Rgb(43, 52, 57);
const TEXT: Color = Color::Rgb(235, 239, 241);
const MUTED: Color = Color::Rgb(130, 145, 151);

pub fn render(frame: &mut Frame, app: &App) {
    let area = frame.area();

    frame.render_widget(
        Block::default().style(Style::default().bg(BACKGROUND)),
        area,
    );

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

    render_header(frame, layout[0]);
    render_tabs(frame, layout[1], app);
    render_search(frame, layout[2], app);
    render_content(frame, layout[3], app);
    render_footer(frame, layout[4], app);
}

fn render_header(frame: &mut Frame, area: ratatui::layout::Rect) {
    let title = Line::from(vec![
        Span::styled(
            " Wsp",
            Style::default()
                .fg(GREEN)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            "Term",
            Style::default()
                .fg(TEXT)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("   "),
        Span::styled(
            "WhatsApp Terminal",
            Style::default()
                .fg(MUTED)
                .add_modifier(Modifier::BOLD),
        ),
    ]);

    let header = Paragraph::new(title)
        .style(Style::default().bg(PANEL))
        .block(
            Block::default()
                .borders(Borders::BOTTOM)
                .border_style(Style::default().fg(BORDER)),
        );

    frame.render_widget(header, area);
}

fn render_tabs(
    frame: &mut Frame,
    area: ratatui::layout::Rect,
    app: &App,
) {
    let tabs = [
        (Tab::Chats, "CHATS"),
        (Tab::Estados, "ESTADOS"),
        (Tab::Llamadas, "LLAMADAS"),
    ];

    let mut spans = Vec::new();

    for (tab, label) in tabs {
        let selected = app.active_tab == tab;

        let style = if selected {
            Style::default()
                .fg(GREEN)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(MUTED)
        };

        spans.push(Span::styled(
            format!("  {}  ", label),
            style,
        ));
    }

    let tabs = Paragraph::new(Line::from(spans))
        .style(Style::default().bg(PANEL))
        .block(
            Block::default()
                .borders(Borders::BOTTOM)
                .border_style(Style::default().fg(BORDER)),
        );

    frame.render_widget(tabs, area);
}

fn render_search(
    frame: &mut Frame,
    area: ratatui::layout::Rect,
    app: &App,
) {
    let content = if app.search_active {
        format!("{}_", app.search_query)
    } else if app.search_query.is_empty() {
        "Buscar conversaciones...".to_string()
    } else {
        app.search_query.clone()
    };

    let color = if app.search_active {
        TEXT
    } else {
        MUTED
    };

    let search = Paragraph::new(content)
        .style(
            Style::default()
                .fg(color)
                .bg(PANEL),
        )
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(
                    Style::default().fg(
                        if app.search_active {
                            GREEN
                        } else {
                            BORDER
                        },
                    ),
                ),
        );

    frame.render_widget(search, area);
}

fn render_content(
    frame: &mut Frame,
    area: ratatui::layout::Rect,
    app: &App,
) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(BORDER))
        .style(Style::default().bg(BACKGROUND));

    let inner = block.inner(area);

    frame.render_widget(block, area);

    let message = match app.active_tab {
        Tab::Chats => (
            "No hay conversaciones",
            "Los chats aparecerán aquí cuando se sincronice WhatsApp.",
        ),
        Tab::Estados => (
            "Estados",
            "Todavía no hay estados disponibles.",
        ),
        Tab::Llamadas => (
            "Llamadas",
            "El historial de llamadas aparecerá aquí.",
        ),
    };

    let centered = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(0),
            Constraint::Length(4),
            Constraint::Min(0),
        ])
        .split(inner);

    let empty_state = Paragraph::new(vec![
        Line::from(
            Span::styled(
                message.0,
                Style::default()
                    .fg(TEXT)
                    .add_modifier(Modifier::BOLD),
            ),
        ),
        Line::from(""),
        Line::from(
            Span::styled(
                message.1,
                Style::default().fg(MUTED),
            ),
        ),
    ])
    .alignment(Alignment::Center)
    .wrap(Wrap { trim: true });

    frame.render_widget(empty_state, centered[1]);
}

fn render_footer(
    frame: &mut Frame,
    area: ratatui::layout::Rect,
    app: &App,
) {
    let text = if app.search_active {
        " ENTER confirmar   ESC cancelar "
    } else {
        " TAB cambiar sección   / buscar   Q salir "
    };

    let footer = Paragraph::new(text)
        .alignment(Alignment::Center)
        .style(
            Style::default()
                .fg(MUTED)
                .bg(PANEL),
        );

    frame.render_widget(footer, area);
}
