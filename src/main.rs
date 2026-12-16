mod ui;

use std::{
    io,
    time::Duration,
};

use crossterm::{
    event::{
        self,
        Event,
        KeyCode,
        KeyEventKind,
        KeyModifiers,
    },
    execute,
    terminal::{
        disable_raw_mode,
        enable_raw_mode,
        EnterAlternateScreen,
        LeaveAlternateScreen,
    },
};

use ratatui::{
    backend::CrosstermBackend,
    Terminal,
};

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

pub struct App {
    pub active_tab: Tab,
    pub search_active: bool,
    pub search_query: String,
    pub running: bool,
}

impl App {
    pub fn new() -> Self {
        Self {
            active_tab: Tab::Chats,
            search_active: false,
            search_query: String::new(),
            running: true,
        }
    }
}

fn main() -> io::Result<()> {
    enable_raw_mode()?;

    let mut stdout = io::stdout();

    execute!(
        stdout,
        EnterAlternateScreen,
        crossterm::cursor::Hide
    )?;

    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut app = App::new();

    let result = run_app(&mut terminal, &mut app);

    disable_raw_mode()?;

    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        crossterm::cursor::Show
    )?;

    terminal.show_cursor()?;

    result
}

fn run_app(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
) -> io::Result<()> {
    while app.running {
        terminal.draw(|frame| {
            ui::render(frame, app);
        })?;

        if event::poll(Duration::from_millis(200))? {
            if let Event::Key(key) = event::read()? {
                if key.kind != KeyEventKind::Press {
                    continue;
                }

                handle_input(app, key.code, key.modifiers);
            }
        }
    }

    Ok(())
}

fn handle_input(
    app: &mut App,
    code: KeyCode,
    modifiers: KeyModifiers,
) {
    if app.search_active {
        match code {
            KeyCode::Esc | KeyCode::Enter => {
                app.search_active = false;
            }

            KeyCode::Backspace => {
                app.search_query.pop();
            }

            KeyCode::Char(c) => {
                if !modifiers.contains(KeyModifiers::CONTROL) {
                    app.search_query.push(c);
                }
            }

            _ => {}
        }

        return;
    }

    match code {
        KeyCode::Char('q') => {
            app.running = false;
        }

        KeyCode::Char('/') => {
            app.search_active = true;
        }

        KeyCode::Tab | KeyCode::Right => {
            app.active_tab = app.active_tab.next();
        }

        KeyCode::BackTab | KeyCode::Left => {
            app.active_tab = app.active_tab.previous();
        }

        _ => {}
    }
}
