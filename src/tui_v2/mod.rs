use crate::keg_v2::Keg;
use anyhow::Result;
use crossterm::{
    event::{self, Event, KeyCode},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    backend::CrosstermBackend,
    layout::{Alignment, Constraint, Direction, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, Paragraph, Wrap},
    Frame, Terminal,
};
use std::io;
use std::time::Duration;

pub async fn run_menu() -> Result<()> {
    // Setup terminal
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    // Create app state
    let mut app = MenuApp::new()?;
    let result = run_app(&mut terminal, &mut app).await;

    // Restore terminal
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    result
}

struct MenuApp {
    keg: Keg,
    branch: String,
    menu_items: Vec<(&'static str, &'static str)>,
    selected: usize,
    message: Option<String>,
    context_preview: Option<String>,
    status_message: String,
    is_generating: bool,
    viewing_mode: ViewingMode,
    scroll_offset: u16,
    generation_status: String,
}

#[derive(Clone, PartialEq)]
enum ViewingMode {
    None,
    ViewingContext,
    ViewingPrompt,
}

impl MenuApp {
    fn new() -> Result<Self> {
        let keg = Keg::new()?;
        let branch = keg.branch.clone();
        let status_message = keg.check_status();

        let menu_items = vec![
            ("Init", "Initialize KEG for current branch"),
            ("View", "View context logs"),
            ("Tap", "Generate context prompt"),
            ("Exit", "Exit KEG"),
        ];

        Ok(Self {
            keg,
            branch,
            menu_items,
            selected: 0,
            message: None,
            context_preview: None,
            status_message,
            is_generating: false,
            viewing_mode: ViewingMode::None,
            scroll_offset: 0,
            generation_status: String::new(),
        })
    }

    fn select_next(&mut self) {
        self.selected = (self.selected + 1) % self.menu_items.len();
    }

    fn select_prev(&mut self) {
        if self.selected == 0 {
            self.selected = self.menu_items.len() - 1;
        } else {
            self.selected -= 1;
        }
    }

    async fn execute_selected(&mut self) -> Result<bool> {
        self.message = None;
        self.context_preview = None;

        match self.selected {
            0 => {
                // Init
                match self.keg.init() {
                    Ok(output) => {
                        self.context_preview = Some(output);
                        self.message = Some("✅ KEG initialized successfully!".to_string());
                        // Update status after init
                        self.status_message = self.keg.check_status();
                    }
                    Err(e) => self.message = Some(format!("❌ Error: {}", e)),
                }
            }
            1 => {
                // View
                match self.keg.view_context() {
                    Ok(context) => {
                        self.context_preview = Some(context);
                        self.viewing_mode = ViewingMode::ViewingContext;
                        self.message =
                            Some("Press 'c' to copy to clipboard • Use ↑↓ to scroll".to_string());
                        self.scroll_offset = 0;
                    }
                    Err(e) => self.message = Some(format!("❌ Error: {}", e)),
                }
            }
            2 => {
                // Tap - Generate AI prompt
                self.is_generating = true;
                self.generation_status = "Starting AI analysis...".to_string();
                self.scroll_offset = 0;
                // Note: Actual generation will be handled in the event loop
                return Ok(false);
            }
            3 => {
                // Exit
                return Ok(true);
            }
            _ => {}
        }

        Ok(false)
    }
}

async fn run_app(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut MenuApp,
) -> Result<()> {
    use std::sync::{Arc, Mutex};
    use tokio::task;

    loop {
        terminal.draw(|f| ui(f, app))?;

        // Handle AI generation
        if app.is_generating {
            // Update status and redraw
            let keg = app.keg.clone();
            let status_arc = Arc::new(Mutex::new(String::new()));
            let status_clone = status_arc.clone();

            // Spawn task for generation
            let generation_handle = task::spawn(async move {
                keg.tap_with_ai("", move |status| {
                    if let Ok(mut s) = status_clone.lock() {
                        *s = status.to_string();
                    }
                })
                .await
            });

            // Poll for updates
            while !generation_handle.is_finished() {
                // Update status from shared state
                if let Ok(status) = status_arc.lock() {
                    if !status.is_empty() {
                        app.generation_status = status.clone();
                    }
                }
                terminal.draw(|f| ui(f, app))?;

                // Small delay
                tokio::time::sleep(Duration::from_millis(100)).await;
            }

            // Get result
            match generation_handle.await? {
                Ok(prompt) => {
                    app.context_preview = Some(prompt);
                    app.viewing_mode = ViewingMode::ViewingPrompt;
                    app.message = Some(
                        "✅ AI prompt generated! Press 'c' to copy • Use ↑↓ to scroll".to_string(),
                    );
                    app.is_generating = false;
                    app.generation_status.clear();
                    app.scroll_offset = 0;
                }
                Err(e) => {
                    app.message = Some(format!("❌ Error generating prompt: {}", e));
                    app.is_generating = false;
                    app.generation_status.clear();
                }
            }
            continue;
        }

        // Handle keyboard input
        if event::poll(Duration::from_millis(100))? {
            if let Event::Key(key) = event::read()? {
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => {
                        // Clear viewing mode on escape
                        if app.viewing_mode != ViewingMode::None {
                            app.viewing_mode = ViewingMode::None;
                            app.message = None;
                            app.scroll_offset = 0;
                        } else {
                            return Ok(());
                        }
                    }
                    KeyCode::Char('c') if app.viewing_mode != ViewingMode::None => {
                        // Copy current preview to clipboard
                        if let Some(ref content) = app.context_preview {
                            match Keg::copy_to_clipboard(content) {
                                Ok(_) => {
                                    app.message = Some(format!(
                                        "📋 Copied {} characters to clipboard!",
                                        content.len()
                                    ));
                                }
                                Err(e) => {
                                    app.message = Some(format!("❌ Copy failed: {}", e));
                                }
                            }
                        }
                    }
                    KeyCode::Char('j') | KeyCode::Down => {
                        if app.viewing_mode != ViewingMode::None && app.context_preview.is_some() {
                            // Scroll content down
                            app.scroll_offset = app.scroll_offset.saturating_add(1);
                        } else {
                            app.select_next();
                        }
                    }
                    KeyCode::Char('k') | KeyCode::Up => {
                        if app.viewing_mode != ViewingMode::None && app.context_preview.is_some() {
                            // Scroll content up
                            app.scroll_offset = app.scroll_offset.saturating_sub(1);
                        } else {
                            app.select_prev();
                        }
                    }
                    KeyCode::PageDown if app.viewing_mode != ViewingMode::None => {
                        app.scroll_offset = app.scroll_offset.saturating_add(10);
                    }
                    KeyCode::PageUp if app.viewing_mode != ViewingMode::None => {
                        app.scroll_offset = app.scroll_offset.saturating_sub(10);
                    }
                    KeyCode::Char('i') => {
                        app.selected = 0; // Init
                        if app.execute_selected().await? {
                            return Ok(());
                        }
                    }
                    KeyCode::Char('v') => {
                        app.selected = 1; // View
                        if app.execute_selected().await? {
                            return Ok(());
                        }
                    }
                    KeyCode::Char('t') => {
                        app.selected = 2; // Tap
                        if app.execute_selected().await? {
                            return Ok(());
                        }
                    }
                    KeyCode::Enter => {
                        if app.execute_selected().await? {
                            return Ok(());
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

fn ui(f: &mut Frame, app: &MenuApp) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(2)
        .constraints([
            Constraint::Length(10), // Header (bigger for KEG logo)
            Constraint::Length(7),  // Menu
            Constraint::Min(5),     // Content/Preview
            Constraint::Length(3),  // Footer
        ])
        .split(f.area());

    // Header with KEG logo in burnt orange
    let header_text = vec![
        Line::from(vec![Span::styled(
            "  ██╗  ██╗███████╗ ██████╗ ",
            Style::default().fg(Color::Red),
        )]),
        Line::from(vec![Span::styled(
            "  ██║ ██╔╝██╔════╝██╔════╝ ",
            Style::default().fg(Color::Red),
        )]),
        Line::from(vec![Span::styled(
            "  █████╔╝ █████╗  ██║  ███╗",
            Style::default().fg(Color::Red),
        )]),
        Line::from(vec![Span::styled(
            "  ██╔═██╗ ██╔══╝  ██║   ██║",
            Style::default().fg(Color::Red),
        )]),
        Line::from(vec![Span::styled(
            "  ██║  ██╗███████╗╚██████╔╝",
            Style::default().fg(Color::Red),
        )]),
        Line::from(vec![Span::styled(
            "  ╚═╝  ╚═╝╚══════╝ ╚═════╝ ",
            Style::default().fg(Color::Red),
        )]),
        Line::from(""),
        Line::from(vec![
            Span::raw(" C O N T E X T   O N   T A P "),
            // Span::styled(
            //     &app.branch,
            //     Style::default()
            //         .fg(Color::Cyan)
            //         .add_modifier(Modifier::BOLD),
            // ),
        ]),
    ];

    let header = Paragraph::new(header_text)
        .block(Block::default().borders(Borders::NONE))
        .alignment(Alignment::Center);
    f.render_widget(header, chunks[0]);

    // Menu
    let menu_items: Vec<ListItem> = app
        .menu_items
        .iter()
        .enumerate()
        .map(|(i, (name, desc))| {
            let content = if i == app.selected {
                vec![
                    Span::styled(
                        format!("► {} ", name),
                        Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(format!("- {}", desc), Style::default().fg(Color::Gray)),
                ]
            } else {
                vec![
                    Span::raw(format!("  {} ", name)),
                    Span::styled(format!("- {}", desc), Style::default().fg(Color::DarkGray)),
                ]
            };
            ListItem::new(Line::from(content))
        })
        .collect();

    let menu = List::new(menu_items)
        .block(Block::default().borders(Borders::ALL).title(" Commands "))
        .style(Style::default().fg(Color::LightRed));

    f.render_widget(menu, chunks[1]);

    // Content/Preview area
    if app.is_generating {
        let mut lines = vec![
            Line::from(""),
            Line::from("Generating context for prompt..."),
            Line::from(""),
        ];

        // Add current status
        if !app.generation_status.is_empty() {
            lines.push(Line::from(vec![
                Span::raw("Status: "),
                Span::styled(&app.generation_status, Style::default().fg(Color::Cyan)),
            ]));
            lines.push(Line::from(""));
        }

        // Add progress indicators
        let steps = vec![
            (
                "Collecting branch commits",
                app.generation_status.contains("commits"),
            ),
            (
                "Reading agent worklog",
                app.generation_status.contains("worklog"),
            ),
            (
                "Preparing context for AI",
                app.generation_status.contains("Preparing"),
            ),
            (
                "Analyzing with AI",
                app.generation_status.contains("AI") || app.generation_status.is_empty(),
            ),
        ];

        for (step, active) in steps {
            let icon = if active { "⚡" } else { "  " };
            let style = if active {
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::DarkGray)
            };
            lines.push(Line::from(vec![
                Span::raw(format!("{} ", icon)),
                Span::styled(step, style),
            ]));
        }

        let loading = Paragraph::new(lines)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Generating AI Context "),
            )
            .alignment(Alignment::Center);
        f.render_widget(loading, chunks[2]);
    } else if let Some(ref preview) = app.context_preview {
        let title = match app.viewing_mode {
            ViewingMode::ViewingContext => " Context (Press 'c' to copy • ↑↓ to scroll) ",
            ViewingMode::ViewingPrompt => " AI Prompt (Press 'c' to copy • ↑↓ to scroll) ",
            _ => " Preview ",
        };

        // Calculate scroll boundaries
        let content_height = preview.lines().count() as u16;
        let viewport_height = chunks[2].height.saturating_sub(2); // Account for borders
        let max_scroll = content_height.saturating_sub(viewport_height);

        // Clamp scroll offset
        let scroll = app.scroll_offset.min(max_scroll);

        let preview_widget = Paragraph::new(preview.as_str())
            .block(Block::default().borders(Borders::ALL).title(title))
            .wrap(Wrap { trim: false })
            .scroll((scroll, 0));
        f.render_widget(preview_widget, chunks[2]);
    } else if let Some(ref msg) = app.message {
        let message = Paragraph::new(msg.as_str())
            .block(Block::default().borders(Borders::ALL))
            .alignment(Alignment::Center);
        f.render_widget(message, chunks[2]);
    } else {
        // Show status and help
        let status_lines: Vec<Line> = app
            .status_message
            .lines()
            .map(|line| Line::from(line.to_string()))
            .collect();

        let mut content = vec![Line::from("")];
        content.extend(status_lines);
        content.push(Line::from(""));

        let help = Paragraph::new(content)
            .block(Block::default().borders(Borders::ALL).title(" Status "))
            .alignment(Alignment::Left);
        f.render_widget(help, chunks[2]);
    }

    // Footer
    let footer = Paragraph::new(vec![Line::from(vec![
        Span::raw("Use "),
        Span::styled("↑↓/jk", Style::default().fg(Color::Cyan)),
        Span::raw(" to navigate • "),
        Span::styled("Enter", Style::default().fg(Color::Cyan)),
        Span::raw(" to select • "),
        Span::styled("q/Esc", Style::default().fg(Color::Cyan)),
        Span::raw(" to exit"),
        // Span::styled(
        //     &app.branch,
        //     Style::default()
        //         .fg(Color::Cyan)
        //         .add_modifier(Modifier::BOLD),
        // ),
    ])])
    .alignment(Alignment::Center)
    .block(Block::default().borders(Borders::TOP));
    f.render_widget(footer, chunks[3]);
}
