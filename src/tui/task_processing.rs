use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Gauge, Paragraph, Wrap},
    Frame,
};

use crate::tui::{App, AppState};

pub fn render_task_creation_progress(f: &mut Frame, area: Rect, app: &App) {
    // Clean, centered loading state - no text box, no clutter
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(2)
        .constraints([
            Constraint::Percentage(25),  // Top padding
            Constraint::Length(12),      // Main content
            Constraint::Percentage(25),  // Bottom padding
        ])
        .split(area);

    // Main processing block in the center
    let center_chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(20),  // Left padding
            Constraint::Percentage(60),  // Center content
            Constraint::Percentage(20),  // Right padding
        ])
        .split(chunks[1]);

    render_clean_processing(f, center_chunks[1], app);
}

fn render_task_header(f: &mut Frame, area: Rect, app: &App) {
    let block = Block::default()
        .title(" 🚀 Creating New Task ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan));

    let task_desc = if app.task_input.len() > 100 {
        format!("{}...", &app.task_input[..100])
    } else {
        app.task_input.clone()
    };

    let lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            "Task Description:",
            Style::default().fg(Color::Gray)
        )),
        Line::from(Span::styled(
            task_desc,
            Style::default().fg(Color::White).add_modifier(Modifier::BOLD)
        )),
        Line::from(""),
    ];

    let header = Paragraph::new(lines)
        .alignment(Alignment::Left)
        .block(block)
        .wrap(Wrap { trim: false });

    f.render_widget(header, area);
}

fn render_progress_section(f: &mut Frame, area: Rect, app: &App) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan));

    // Estimate progress based on processing message
    let (progress, label) = get_progress_info(&app.processing_message);

    let gauge = Gauge::default()
        .block(block)
        .gauge_style(Style::default()
            .fg(Color::Cyan)
            .bg(Color::Black)
            .add_modifier(Modifier::ITALIC))
        .label(label)
        .percent(progress);

    f.render_widget(gauge, area);
}

fn get_progress_info(message: &str) -> (u16, String) {
    let message_lower = message.to_lowercase();

    if message_lower.contains("indexing") {
        (25, "Phase 1/4: Indexing codebase...".to_string())
    } else if message_lower.contains("git history") || message_lower.contains("analyzing git") {
        (50, "Phase 2/4: Analyzing git history...".to_string())
    } else if message_lower.contains("ai analysis") || message_lower.contains("generating") {
        (75, "Phase 3/4: Generating AI analysis...".to_string())
    } else if message_lower.contains("finalizing") || message_lower.contains("saving") {
        (90, "Phase 4/4: Finalizing...".to_string())
    } else if message_lower.contains("complete") || message_lower.contains("success") {
        (100, "Task created successfully!".to_string())
    } else {
        (10, "Initializing...".to_string())
    }
}

fn render_current_status(f: &mut Frame, area: Rect, app: &App) {
    let block = Block::default()
        .title(" 📊 Current Status ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan));

    // Build clean status messages from log messages
    let mut status_lines = vec![Line::from("")];

    // Extract key metrics from logs
    let mut files_indexed = None;
    let mut commits_analyzed = None;
    let mut languages_found = None;

    for (msg, _) in app.log_messages.iter().rev().take(20) {
        if msg.contains("files successfully") {
            if let Some(num) = extract_number(msg) {
                files_indexed = Some(num);
            }
        }
        if msg.contains("commits") && msg.contains("analyzed") {
            if let Some(num) = extract_number(msg) {
                commits_analyzed = Some(num);
            }
        }
        if msg.contains("languages") {
            if let Some(num) = extract_number(msg) {
                languages_found = Some(num);
            }
        }
    }

    // Display clean summary
    if let Some(files) = files_indexed {
        status_lines.push(Line::from(vec![
            Span::styled("Files indexed: ", Style::default().fg(Color::Gray)),
            Span::styled(files, Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)),
        ]));
    }

    if let Some(langs) = languages_found {
        status_lines.push(Line::from(vec![
            Span::styled("Languages detected: ", Style::default().fg(Color::Gray)),
            Span::styled(langs, Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)),
        ]));
    }

    if let Some(commits) = commits_analyzed {
        status_lines.push(Line::from(vec![
            Span::styled("Commits analyzed: ", Style::default().fg(Color::Gray)),
            Span::styled(commits, Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)),
        ]));
    }

    // Add current action
    status_lines.push(Line::from(""));
    status_lines.push(Line::from(Span::styled(
        "Current Action:",
        Style::default().fg(Color::Yellow)
    )));

    // Clean up the processing message
    let clean_message = clean_processing_message(&app.processing_message);
    status_lines.push(Line::from(Span::styled(
        format!("  {}", clean_message),
        Style::default().fg(Color::White)
    )));

    // Add helpful note
    status_lines.push(Line::from(""));
    status_lines.push(Line::from(""));
    status_lines.push(Line::from(Span::styled(
        "⏳ This process typically takes 30-60 seconds",
        Style::default().fg(Color::DarkGray)
    )));
    status_lines.push(Line::from(Span::styled(
        "Press ESC to cancel",
        Style::default().fg(Color::DarkGray)
    )));

    let status = Paragraph::new(status_lines)
        .block(block)
        .alignment(Alignment::Left)
        .wrap(Wrap { trim: false });

    f.render_widget(status, area);
}

fn render_clean_processing(f: &mut Frame, area: Rect, app: &App) {
    let block = Block::default()
        .title(" 🚀 Creating New Task ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan));

    // Get current phase and progress
    let (progress, phase_text) = get_phase_info(&app.processing_message, &app.log_messages);

    // Build clean status display
    let mut lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            "Processing your task...",
            Style::default().fg(Color::White).add_modifier(Modifier::BOLD)
        )),
        Line::from(""),
        Line::from(""),
    ];

    // Show progress bar
    let progress_bar = create_progress_bar(progress);
    lines.push(Line::from(progress_bar));
    lines.push(Line::from(""));

    // Show current phase
    lines.push(Line::from(Span::styled(
        phase_text,
        Style::default().fg(Color::Cyan)
    )));

    lines.push(Line::from(""));
    lines.push(Line::from(""));

    // Show elapsed time or estimate
    let elapsed = get_elapsed_time_display();
    lines.push(Line::from(Span::styled(
        elapsed,
        Style::default().fg(Color::DarkGray)
    )));

    let paragraph = Paragraph::new(lines)
        .block(block)
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: false });

    f.render_widget(paragraph, area);
}

fn get_phase_info(message: &str, log_messages: &[(String, crate::tui::LogLevel)]) -> (u16, String) {
    // Check log messages for more accurate phase detection
    let recent_logs: String = log_messages.iter()
        .rev()
        .take(5)
        .map(|(msg, _)| msg.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ");

    if recent_logs.contains("success") || recent_logs.contains("complete") {
        (100, "✅ Task created successfully!".to_string())
    } else if recent_logs.contains("finaliz") || message.to_lowercase().contains("finaliz") {
        (90, "Phase 4/4: Finalizing...".to_string())
    } else if recent_logs.contains("ai") || recent_logs.contains("analyz") || message.to_lowercase().contains("generat") {
        (65, "Phase 3/4: AI Analysis (30-60 seconds)...".to_string())
    } else if recent_logs.contains("git") || recent_logs.contains("commit") {
        (40, "Phase 2/4: Analyzing git history...".to_string())
    } else if recent_logs.contains("index") || recent_logs.contains("files") {
        (20, "Phase 1/4: Indexing codebase...".to_string())
    } else {
        (5, "Initializing...".to_string())
    }
}

fn create_progress_bar(percentage: u16) -> String {
    let width = 40usize;
    let filled = (width * percentage as usize / 100);
    let empty = width.saturating_sub(filled);

    format!("[{}{}] {}%",
        "█".repeat(filled),
        "░".repeat(empty),
        percentage
    )
}

fn get_elapsed_time_display() -> String {
    // In a real implementation, you'd track actual start time
    // For now, just show a helpful message
    "⏳ This typically takes 30-60 seconds".to_string()
}

fn extract_number(msg: &str) -> Option<String> {
    // Extract first number found in the message
    msg.split_whitespace()
        .find(|word| word.chars().all(|c| c.is_numeric()))
        .map(|s| s.to_string())
}

fn clean_processing_message(msg: &str) -> String {
    // Remove debug prefixes and clean up the message
    msg.replace("DEBUG:", "")
        .replace("INFO:", "")
        .replace("⏳", "")
        .replace("🔍", "")
        .replace("📚", "")
        .replace("🤖", "")
        .replace("✅", "")
        .trim()
        .to_string()
}