mod processing;
mod task_processing;

use anyhow::Result;
use copypasta::{ClipboardContext, ClipboardProvider};
use crossterm::{
    event::{self, Event, KeyCode, KeyEvent, KeyModifiers},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    backend::CrosstermBackend,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap},
    Frame, Terminal,
};
use std::io;

use crate::database::Task;

pub const CYBERPUNK_LOGO: &str = r#"
╔═══════════════════════════════════════╗
║       ██╗  ██╗███████╗ ██████╗        ║
║       ██║ ██╔╝██╔════╝██╔════╝        ║
║       █████╔╝ █████╗  ██║  ███╗       ║
║       ██╔═██╗ ██╔══╝  ██║   ██║       ║
║       ██║  ██╗███████╗╚██████╔╝       ║
║       ╚═╝  ╚═╝╚══════╝ ╚═════╝        ║
║                                       ║
║     C O N T E X T   O N   T A P       ║
╚═══════════════════════════════════════╝"#;

#[derive(Debug, Clone, PartialEq)]
pub enum AppState {
    MainMenu,
    TaskInput,
    TaskInputProcessing,
    RunningCheckpoint,
    RunningRegenerate,
    PromptPreview,
    TaskList,
    Settings,
    Help,
    Exit,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MenuItem {
    NewTask,
    ListTasks,
    Checkpoint,
    Regenerate,
    Settings,
    Help,
    Exit,
}

#[derive(Clone)]
pub struct App {
    pub state: AppState,
    pub previous_state: Option<AppState>,
    pub task_input: String,
    pub current_prompt: String,
    pub tasks: Vec<Task>,
    pub list_state: ListState,
    pub menu_state: ListState,
    pub scroll_offset: u16,
    pub input_mode: InputMode,
    pub selected_menu_item: usize,
    pub repo_name: String,
    pub branch_name: String,
    pub processing_message: String,
    pub log_messages: Vec<(String, LogLevel)>,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LogLevel {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq)]
pub enum InputMode {
    Normal,
    Editing,
    Multiline,
}


impl App {
    pub fn new() -> Self {
        App {
            state: AppState::MainMenu,
            previous_state: None,
            task_input: String::new(),
            current_prompt: String::new(),
            tasks: Vec::new(),
            list_state: ListState::default(),
            menu_state: ListState::default(),
            scroll_offset: 0,
            input_mode: InputMode::Normal,
            selected_menu_item: 0,
            repo_name: get_repo_name().unwrap_or_else(|_| "Unknown Repo".to_string()),
            branch_name: get_branch_name().unwrap_or_else(|_| "main".to_string()),
            processing_message: String::new(),
            log_messages: Vec::new(),
            error_message: None,
        }
    }

    pub fn set_tasks(&mut self, tasks: Vec<Task>) {
        let is_empty = tasks.is_empty();
        self.tasks = tasks;
        if !is_empty {
            self.list_state.select(Some(0));
        }
    }

    pub fn next_list_item(&mut self) {
        if !self.tasks.is_empty() {
            let i = match self.list_state.selected() {
                Some(i) => (i + 1) % self.tasks.len(),
                None => 0,
            };
            self.list_state.select(Some(i));
        }
    }

    pub fn previous_list_item(&mut self) {
        if !self.tasks.is_empty() {
            let i = match self.list_state.selected() {
                Some(i) => {
                    if i == 0 {
                        self.tasks.len() - 1
                    } else {
                        i - 1
                    }
                }
                None => 0,
            };
            self.list_state.select(Some(i));
        }
    }

    pub fn next_menu_item(&mut self) {
        self.selected_menu_item = (self.selected_menu_item + 1) % 7;
    }

    pub fn previous_menu_item(&mut self) {
        if self.selected_menu_item == 0 {
            self.selected_menu_item = 6;
        } else {
            self.selected_menu_item -= 1;
        }
    }

    pub fn go_back(&mut self) {
        if let Some(prev) = self.previous_state.clone() {
            self.state = prev;
            self.previous_state = None;
        } else {
            self.state = AppState::MainMenu;
        }
    }

    pub fn change_state(&mut self, new_state: AppState) {
        if self.state != new_state {
            self.previous_state = Some(self.state.clone());
            self.state = new_state;
        }
    }

    pub fn log(&mut self, message: String, level: LogLevel) {
        self.log_messages.push((message, level));
        // Keep only last 100 messages
        if self.log_messages.len() > 100 {
            self.log_messages.remove(0);
        }
    }

    pub fn set_error(&mut self, error: String) {
        self.error_message = Some(error.clone());
        self.log(error, LogLevel::Error);
    }

    pub fn clear_logs(&mut self) {
        self.log_messages.clear();
        self.error_message = None;
    }
}

fn get_repo_name() -> Result<String> {
    std::env::current_dir()
        .map(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("Unknown")
                .to_string()
        })
        .map_err(|e| anyhow::anyhow!("Failed to get current directory: {}", e))
}

fn get_branch_name() -> Result<String> {
    // Try to get current git branch
    if let Ok(repo) = git2::Repository::open(".") {
        if let Ok(head) = repo.head() {
            if let Some(branch_name) = head.shorthand() {
                return Ok(branch_name.to_string());
            }
        }
    }
    Ok("main".to_string())
}

pub fn setup_terminal() -> Result<Terminal<CrosstermBackend<io::Stdout>>> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    Terminal::new(backend).map_err(|e| anyhow::anyhow!("Failed to create terminal: {}", e))
}

pub fn restore_terminal(terminal: &mut Terminal<CrosstermBackend<io::Stdout>>) -> Result<()> {
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    Ok(())
}

pub async fn run_tui(terminal: &mut Terminal<CrosstermBackend<io::Stdout>>, mut app: App) -> Result<App> {
    loop {
        terminal.draw(|f| ui(f, &mut app))?;

        if let Event::Key(key) = event::read()? {
            match app.state {
                AppState::MainMenu => handle_main_menu_input(key, &mut app),
                AppState::TaskInput => {
                    handle_task_input(key, &mut app);
                    // If user pressed Enter and we're transitioning to processing
                    if app.state == AppState::TaskInputProcessing {
                        // Will show loading screen on next loop iteration before breaking
                    }
                }
                AppState::TaskInputProcessing => {
                    // Should not get here normally, but allow escape
                    if key.code == KeyCode::Esc || key.code == KeyCode::Char('q') {
                        app.state = AppState::MainMenu;
                    }
                }
                AppState::RunningCheckpoint | AppState::RunningRegenerate => {
                    // Allow escape to cancel
                    if key.code == KeyCode::Esc || key.code == KeyCode::Char('q') {
                        app.state = AppState::MainMenu;
                    }
                    // Don't break on other keys - just ignore them
                }
                AppState::PromptPreview => handle_prompt_preview_input(key, &mut app),
                AppState::TaskList => handle_task_list_input(key, &mut app),
                AppState::Settings => handle_settings_input(key, &mut app),
                AppState::Help => handle_help_input(key, &mut app),
                AppState::Exit => break,
            }
        }

        // Exit or return for processing states
        if app.state == AppState::Exit {
            break;
        }

        // For processing states, return to main loop
        if app.state == AppState::RunningCheckpoint
            || app.state == AppState::RunningRegenerate {
            break;
        }

        // For TaskInputProcessing, show the loading screen briefly before breaking
        if app.state == AppState::TaskInputProcessing {
            // Sleep a tiny bit to ensure the loading screen is visible
            std::thread::sleep(std::time::Duration::from_millis(500));
            break;
        }
    }

    Ok(app)
}

pub fn ui(f: &mut Frame, app: &mut App) {
    // Create main layout with logo at top
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(11), // Logo height
            Constraint::Min(0),     // Main content
            Constraint::Length(3),  // Footer
        ])
        .split(f.area());

    // Render logo with border
    render_logo(f, chunks[0]);

    // Render main content based on state
    match app.state {
        AppState::MainMenu => render_main_menu(f, chunks[1], app),
        AppState::TaskInput => render_task_input(f, chunks[1], app),
        AppState::TaskInputProcessing => task_processing::render_task_creation_progress(f, chunks[1], app),
        AppState::RunningCheckpoint | AppState::RunningRegenerate => processing::render_processing_with_logs(f, chunks[1], app),
        AppState::PromptPreview => render_prompt_preview(f, chunks[1], app),
        AppState::TaskList => render_task_list(f, chunks[1], app),
        AppState::Settings => render_settings(f, chunks[1], app),
        AppState::Help => render_help(f, chunks[1]),
        AppState::Exit => {}
    }

    // Render footer with context-sensitive instructions
    render_footer(f, chunks[2], app);
}

fn render_logo(f: &mut Frame, area: Rect) {
    let logo_block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan))
        .style(Style::default().bg(Color::Black));

    let logo = Paragraph::new(CYBERPUNK_LOGO)
        .style(Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD))
        .alignment(Alignment::Center)
        .block(logo_block);

    f.render_widget(logo, area);
}

fn render_main_menu(f: &mut Frame, area: Rect, app: &App) {
    let menu_block = Block::default()
        .title(format!(" 📁 Repository: {} | 🌿 Branch: {} ", app.repo_name, app.branch_name))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Magenta));

    let menu_items = vec![
        ("☐", "New Task", "Create a new AI-powered task prompt"),
        ("☐", "List Tasks", "View all tasks for this repository"),
        ("☐", "Checkpoint", "Update current task with recent changes"),
        ("☐", "Regenerate", "Regenerate the current task prompt"),
        ("☐", "Settings", "Configure API keys and preferences"),
        ("☐", "Help", "View help and documentation"),
        ("☐", "Exit", "Exit Keg"),
    ];

    let items: Vec<ListItem> = menu_items
        .iter()
        .enumerate()
        .map(|(idx, (icon, title, desc))| {
            let selected = idx == app.selected_menu_item;
            let style = if selected {
                Style::default()
                    .bg(Color::Rgb(64, 64, 128))
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::Gray)
            };

            let content = if selected {
                vec![
                    Line::from(vec![
                        Span::styled(format!(" {} ", icon), Style::default().fg(Color::Yellow)),
                        Span::styled(title.to_string(), style.add_modifier(Modifier::BOLD)),
                    ]),
                    Line::from(vec![
                        Span::raw("    "),
                        Span::styled(desc.to_string(), Style::default().fg(Color::Cyan)),
                    ]),
                ]
            } else {
                vec![Line::from(vec![
                    Span::styled(format!(" {} ", icon), Style::default().fg(Color::DarkGray)),
                    Span::styled(title.to_string(), style),
                ])]
            };

            ListItem::new(content)
        })
        .collect();

    let menu = List::new(items)
        .block(menu_block)
        .style(Style::default().fg(Color::White));

    f.render_widget(menu, area);
}

fn render_task_input(f: &mut Frame, area: Rect, app: &App) {
    let input_block = Block::default()
        .title(" 🚀 New Task Description ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Green));

    let input_area = input_block.inner(area);
    f.render_widget(input_block, area);

    let input_text = if app.task_input.is_empty() {
        match app.input_mode {
            InputMode::Normal | InputMode::Editing => {
                Paragraph::new("Type your task description and press Enter...")
                    .style(Style::default().fg(Color::DarkGray))
            }
            InputMode::Multiline => {
                Paragraph::new(app.task_input.as_str())
                    .style(Style::default().fg(Color::White))
            }
        }
    } else {
        Paragraph::new(app.task_input.as_str())
            .style(Style::default().fg(Color::White))
    };

    f.render_widget(input_text.wrap(Wrap { trim: false }), input_area);

    // Show cursor
    if app.input_mode == InputMode::Editing {
        let cursor_x = input_area.x + app.task_input.len() as u16 % input_area.width;
        let cursor_y = input_area.y + app.task_input.len() as u16 / input_area.width;
        f.set_cursor(cursor_x, cursor_y);
    }
}

fn render_processing(f: &mut Frame, area: Rect, app: &App) {
    let title = match app.state {
        AppState::RunningCheckpoint => " 🔄 Running Checkpoint ",
        AppState::RunningRegenerate => " ♻️ Regenerating Task ",
        AppState::TaskInputProcessing => " 🚀 Creating Task ",
        _ => " ⏳ Processing ",
    };

    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Yellow));

    // Create a more informative message
    let mut lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            app.processing_message.clone(),
            Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)
        )),
        Line::from(""),
    ];

    // Add state-specific information
    match app.state {
        AppState::RunningCheckpoint => {
            lines.push(Line::from(Span::styled(
                "📊 Analyzing commit history...",
                Style::default().fg(Color::White)
            )));
            lines.push(Line::from(Span::styled(
                "📝 Gathering changed files...",
                Style::default().fg(Color::White)
            )));
            lines.push(Line::from(Span::styled(
                "🤖 Generating AI analysis...",
                Style::default().fg(Color::White)
            )));
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                "This may take 30-60 seconds",
                Style::default().fg(Color::DarkGray)
            )));
        }
        AppState::RunningRegenerate => {
            lines.push(Line::from(Span::styled(
                "🔍 Re-indexing codebase...",
                Style::default().fg(Color::White)
            )));
            lines.push(Line::from(Span::styled(
                "📚 Analyzing git history...",
                Style::default().fg(Color::White)
            )));
            lines.push(Line::from(Span::styled(
                "🤖 Generating fresh prompt...",
                Style::default().fg(Color::White)
            )));
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                "This may take 1-2 minutes",
                Style::default().fg(Color::DarkGray)
            )));
        }
        AppState::TaskInputProcessing => {
            lines.push(Line::from(Span::styled(
                "🔍 Indexing your codebase...",
                Style::default().fg(Color::White)
            )));
            lines.push(Line::from(Span::styled(
                "📊 Analyzing project structure...",
                Style::default().fg(Color::White)
            )));
            lines.push(Line::from(Span::styled(
                "🤖 Generating AI-powered prompt...",
                Style::default().fg(Color::White)
            )));
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                "This typically takes 1-2 minutes",
                Style::default().fg(Color::DarkGray)
            )));
        }
        _ => {}
    }

    // Add a spinner or progress indicator
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Processing...",
        Style::default().fg(Color::Yellow).add_modifier(Modifier::SLOW_BLINK)
    )));

    let message = Paragraph::new(lines)
        .alignment(Alignment::Center)
        .block(block)
        .wrap(Wrap { trim: false });

    f.render_widget(message, area);
}

fn render_task_list(f: &mut Frame, area: Rect, app: &mut App) {
    let list_block = Block::default()
        .title(format!(" 📋 Tasks for {} ", app.repo_name))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Blue));

    if app.tasks.is_empty() {
        let empty_msg = Paragraph::new("No tasks found. Press 'n' to create a new task.")
            .style(Style::default().fg(Color::DarkGray))
            .alignment(Alignment::Center)
            .block(list_block);
        f.render_widget(empty_msg, area);
        return;
    }

    let items: Vec<ListItem> = app
        .tasks
        .iter()
        .map(|task| {
            let lines = vec![
                Line::from(vec![
                    Span::styled("ID: ", Style::default().fg(Color::Cyan)),
                    Span::raw(&task.id[..8]),
                    Span::raw(" | "),
                    Span::styled("Branch: ", Style::default().fg(Color::Green)),
                    Span::raw(&task.branch),
                ]),
                Line::from(vec![
                    Span::styled("Task: ", Style::default().fg(Color::Magenta)),
                    Span::raw(&task.summary),
                ]),
            ];
            ListItem::new(lines)
        })
        .collect();

    let list = List::new(items)
        .block(list_block)
        .style(Style::default().fg(Color::Gray))  // Default style for non-selected
        .highlight_style(
            Style::default()
                .fg(Color::White)  // Make selected item white text
                .bg(Color::Rgb(40, 40, 80))  // Darker blue background
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");

    f.render_stateful_widget(list, area, &mut app.list_state);
}

fn render_prompt_preview(f: &mut Frame, area: Rect, app: &App) {
    let preview_block = Block::default()
        .title(" 📄 Prompt Preview (Press 'c' to copy) ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Green));

    let prompt = Paragraph::new(app.current_prompt.as_str())
        .style(Style::default().fg(Color::White))
        .block(preview_block)
        .wrap(Wrap { trim: false })
        .scroll((app.scroll_offset, 0));

    f.render_widget(prompt, area);
}

fn render_settings(f: &mut Frame, area: Rect, _app: &App) {
    let settings_block = Block::default()
        .title(" ⚙️ Settings ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Yellow));

    let settings_text = r#"
    API Configuration:
    • OpenRouter API Key: Configured ✓
    • Default Model: Claude 3.5 Sonnet
    • Fallback Model: Claude 3 Haiku

    Preferences:
    • Database Location: ~/.keg/tasks.db
    • Config Location: ~/.config/keg/config.toml

    Press ESC to go back"#;

    let settings = Paragraph::new(settings_text)
        .style(Style::default().fg(Color::White))
        .block(settings_block);

    f.render_widget(settings, area);
}

fn render_help(f: &mut Frame, area: Rect) {
    let help_block = Block::default()
        .title(" ❓ Help ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan));

    let help_text = r#"
    Keg - Context on Tap
    ═══════════════════════════════════════

    Navigation:
    • ↑/k     - Move up
    • ↓/j     - Move down
    • Enter   - Select/Confirm
    • ESC     - Go back
    • q       - Quit to main menu

    Commands:
    • n       - New task
    • l       - List tasks
    • c       - Copy (in prompt view)
    • r       - Regenerate task
    • ?       - This help screen

    Tips:
    • Use --deep flag for thorough indexing
    • Tasks are saved per repository
    • Prompts are cached in SQLite

    Press ESC to go back"#;

    let help = Paragraph::new(help_text)
        .style(Style::default().fg(Color::White))
        .block(help_block);

    f.render_widget(help, area);
}

fn render_footer(f: &mut Frame, area: Rect, app: &App) {
    let instructions = match app.state {
        AppState::TaskInputProcessing | AppState::RunningCheckpoint | AppState::RunningRegenerate => vec![
            Span::styled("ESC", Style::default().fg(Color::Red)),
            Span::raw(": Cancel | "),
            Span::styled("Please wait", Style::default().fg(Color::Yellow)),
            Span::raw(" while processing..."),
        ],
        AppState::MainMenu => vec![
            Span::raw("↑↓/jk: Navigate | "),
            Span::styled("Enter", Style::default().fg(Color::Green)),
            Span::raw(": Select | "),
            Span::styled("q", Style::default().fg(Color::Red)),
            Span::raw(": Quit | "),
            Span::styled("?", Style::default().fg(Color::Cyan)),
            Span::raw(": Help"),
        ],
        AppState::TaskInput => vec![
            Span::styled("Type", Style::default().fg(Color::Green)),
            Span::raw(": Enter description | "),
            Span::styled("Enter", Style::default().fg(Color::Green)),
            Span::raw(": Submit | "),
            Span::styled("ESC", Style::default().fg(Color::Yellow)),
            Span::raw(": Cancel"),
        ],
        AppState::PromptPreview => vec![
            Span::raw("↑↓: Scroll | "),
            Span::styled("c", Style::default().fg(Color::Green)),
            Span::raw(": Copy | "),
            Span::styled("ESC", Style::default().fg(Color::Yellow)),
            Span::raw(": Back"),
        ],
        AppState::TaskList => vec![
            Span::raw("↑↓/jk: Navigate | "),
            Span::styled("Enter", Style::default().fg(Color::Green)),
            Span::raw(": View | "),
            Span::styled("n", Style::default().fg(Color::Cyan)),
            Span::raw(": New Task | "),
            Span::styled("ESC", Style::default().fg(Color::Yellow)),
            Span::raw(": Back"),
        ],
        _ => vec![
            Span::styled("ESC", Style::default().fg(Color::Yellow)),
            Span::raw(": Back | "),
            Span::styled("q", Style::default().fg(Color::Red)),
            Span::raw(": Main Menu"),
        ],
    };

    let footer = Paragraph::new(Line::from(instructions))
        .style(Style::default().fg(Color::White))
        .alignment(Alignment::Center)
        .block(
            Block::default()
                .borders(Borders::TOP)
                .border_style(Style::default().fg(Color::Cyan))
        );

    f.render_widget(footer, area);
}

// Input handlers
fn handle_main_menu_input(key: KeyEvent, app: &mut App) {
    // Log key press
    std::fs::write("/tmp/keg_menu_key.log",
        format!("Menu key: {:?}, selected: {}\n", key.code, app.selected_menu_item)).ok();

    match key.code {
        KeyCode::Up | KeyCode::Char('k') => app.previous_menu_item(),
        KeyCode::Down | KeyCode::Char('j') => app.next_menu_item(),
        KeyCode::Enter => {
            match app.selected_menu_item {
                0 => {
                    app.change_state(AppState::TaskInput);
                    app.input_mode = InputMode::Editing;
                }
                1 => app.change_state(AppState::TaskList),
                2 => {
                    std::fs::write("/tmp/keg_checkpoint_selected.log", "Checkpoint selected from menu\n").ok();
                    app.change_state(AppState::RunningCheckpoint);
                    std::fs::write("/tmp/keg_state_changed.log",
                        format!("State changed to: {:?}\n", app.state)).ok();
                }
                3 => {
                    app.change_state(AppState::RunningRegenerate);
                }
                4 => app.change_state(AppState::Settings),
                5 => app.change_state(AppState::Help),
                6 => app.state = AppState::Exit,
                _ => {}
            }
        }
        KeyCode::Char('n') => {
            app.change_state(AppState::TaskInput);
            app.input_mode = InputMode::Editing;
        }
        KeyCode::Char('l') => app.change_state(AppState::TaskList),
        KeyCode::Char('?') => app.change_state(AppState::Help),
        KeyCode::Char('q') | KeyCode::Esc => app.state = AppState::Exit,
        _ => {}
    }
}

fn handle_task_input(key: KeyEvent, app: &mut App) {
    match app.input_mode {
        InputMode::Editing => match key.code {
            KeyCode::Enter => {
                if !app.task_input.is_empty() {
                    app.change_state(AppState::TaskInputProcessing);
                    app.input_mode = InputMode::Normal;
                    // Task will be processed by main.rs
                }
            }
            KeyCode::Char(c) => {
                app.task_input.push(c);
            }
            KeyCode::Backspace => {
                app.task_input.pop();
            }
            KeyCode::Esc => {
                app.task_input.clear();
                app.input_mode = InputMode::Normal;
                app.go_back();
            }
            _ => {}
        },
        _ => {
            if key.code == KeyCode::Esc {
                app.go_back();
            }
        }
    }
}

fn handle_prompt_preview_input(key: KeyEvent, app: &mut App) {
    match key.code {
        KeyCode::Up | KeyCode::Char('k') => {
            if app.scroll_offset > 0 {
                app.scroll_offset = app.scroll_offset.saturating_sub(1);
            }
        }
        KeyCode::Down | KeyCode::Char('j') => {
            app.scroll_offset = app.scroll_offset.saturating_add(1);
        }
        KeyCode::PageUp => {
            app.scroll_offset = app.scroll_offset.saturating_sub(10);
        }
        KeyCode::PageDown => {
            app.scroll_offset = app.scroll_offset.saturating_add(10);
        }
        KeyCode::Char('c') => {
            if let Ok(mut ctx) = ClipboardContext::new() {
                let _ = ctx.set_contents(app.current_prompt.clone());
            }
        }
        KeyCode::Esc | KeyCode::Char('q') => app.go_back(),
        _ => {}
    }
}

fn handle_task_list_input(key: KeyEvent, app: &mut App) {
    match key.code {
        KeyCode::Up | KeyCode::Char('k') => app.previous_list_item(),
        KeyCode::Down | KeyCode::Char('j') => app.next_list_item(),
        KeyCode::Enter => {
            if let Some(selected) = app.list_state.selected() {
                if selected < app.tasks.len() {
                    app.current_prompt = app.tasks[selected].prompt.clone();
                    app.change_state(AppState::PromptPreview);
                }
            }
        }
        KeyCode::Char('n') => {
            app.change_state(AppState::TaskInput);
            app.input_mode = InputMode::Editing;
        }
        KeyCode::Esc | KeyCode::Char('q') => app.go_back(),
        _ => {}
    }
}

fn handle_settings_input(key: KeyEvent, app: &mut App) {
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => app.go_back(),
        _ => {}
    }
}

fn handle_help_input(key: KeyEvent, app: &mut App) {
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => app.go_back(),
        _ => {}
    }
}