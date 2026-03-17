use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, Paragraph, Wrap},
    Frame,
};

use crate::tui::{App, AppState, LogLevel};

pub fn render_processing_with_logs(f: &mut Frame, area: Rect, app: &App) {
    // Split area for logs and status
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(10),     // Main status area
            Constraint::Percentage(50), // Log area
        ])
        .split(area);

    // Render main status
    render_status(f, chunks[0], app);

    // Render log messages
    render_logs(f, chunks[1], app);
}

fn render_status(f: &mut Frame, area: Rect, app: &App) {
    let title = match app.state {
        AppState::RunningCheckpoint => " 🔄 Running Checkpoint ",
        AppState::RunningRegenerate => " ♻️ Regenerating Task ",
        AppState::TaskInputProcessing => " 🚀 Creating Task ",
        _ => " ⏳ Processing ",
    };

    let border_color = if app.error_message.is_some() {
        Color::Red
    } else {
        Color::Yellow
    };

    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(border_color));

    let mut lines = vec![];

    // Show error prominently if present
    if let Some(ref error) = app.error_message {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "❌ ERROR OCCURRED:",
            Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)
        )));
        lines.push(Line::from(Span::styled(
            error.clone(),
            Style::default().fg(Color::Red)
        )));
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "Press ESC to return to main menu",
            Style::default().fg(Color::Yellow)
        )));
    } else {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            app.processing_message.clone(),
            Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)
        )));
        lines.push(Line::from(""));

        // Add current operation info
        match app.state {
            AppState::RunningCheckpoint => {
                lines.push(Line::from(Span::styled(
                    "Current Step:",
                    Style::default().fg(Color::White)
                )));
                lines.push(Line::from(Span::styled(
                    "   Analyzing commits on current branch...",
                    Style::default().fg(Color::Gray)
                )));
            }
            _ => {}
        }
    }

    let status = Paragraph::new(lines)
        .alignment(Alignment::Center)
        .block(block)
        .wrap(Wrap { trim: false });

    f.render_widget(status, area);
}

fn render_logs(f: &mut Frame, area: Rect, app: &App) {
    let block = Block::default()
        .title(" 📋 Activity Log ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan));

    if app.log_messages.is_empty() {
        let empty = Paragraph::new("Waiting for activity...")
            .style(Style::default().fg(Color::DarkGray))
            .alignment(Alignment::Center)
            .block(block);
        f.render_widget(empty, area);
        return;
    }

    // Convert log messages to styled list items
    let items: Vec<ListItem> = app.log_messages
        .iter()
        .rev() // Show newest first
        .take(20) // Limit to last 20 messages
        .map(|(msg, level)| {
            let (prefix, color) = match level {
                LogLevel::Info => ("ℹ️ ", Color::White),
                LogLevel::Success => ("✅", Color::Green),
                LogLevel::Warning => ("⚠️ ", Color::Yellow),
                LogLevel::Error => ("❌", Color::Red),
            };

            ListItem::new(Line::from(vec![
                Span::styled(prefix, Style::default().fg(color)),
                Span::raw(" "),
                Span::styled(msg.clone(), Style::default().fg(color)),
            ]))
        })
        .collect();

    let log_list = List::new(items)
        .block(block)
        .style(Style::default().fg(Color::White));

    f.render_widget(log_list, area);
}