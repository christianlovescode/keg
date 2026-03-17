mod cli;
mod commands;
mod config;
mod database;
mod git;
mod indexing;
mod ledger;
mod context_ledger;
mod llm;
mod mcp;
mod cursor_reader;
mod prompt;
mod tui;
mod utils;

use anyhow::{anyhow, Result};
use cli::{build_cli, parse_command, KegCommand};
use clap::ArgMatches;
use config::Config;
use database::{Database, Task};
use git::{history::GitHistoryAnalyzer, validate_git_repo};
use indexing::{CodebaseIndexer, simple::SimpleIndexer};
use llm::LLMClient;
use prompt::PromptGenerator;
use std::collections::HashSet;
use std::io::{self, Read};
use std::sync::Arc;
use tui::{App, AppState};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use futures::FutureExt;
use tokio::sync::mpsc;

#[tokio::main]
async fn main() -> Result<()> {
    // IMMEDIATE LOG
    std::fs::write("/tmp/keg_main_started.log", format!("Main started at {}\n", chrono::Utc::now())).ok();

    let matches = build_cli().get_matches();

    // If no subcommand provided, run interactive TUI
    if matches.subcommand().is_none() {
        return run_interactive_tui().await;
    }

    let command = parse_command(matches);

    // Validate git repository for all commands
    let git_repo = validate_git_repo()?;

    // Initialize database
    let database = Database::new()?;

    // Parse command and execute
    match command {
        KegCommand::New { task, deep } => {
            handle_new_command(task, deep, &git_repo, &database).await?;
        }
        KegCommand::Checkpoint { project, limit, full, full_all, project_all, strict_branch, trunk, cursor_db, require_file_overlap, branch_window, since, to, out, json, context_file } => {
            handle_checkpoint_command(
                &git_repo,
                &database,
                None,
                project,
                limit,
                full,
                full_all,
                project_all,
                strict_branch,
                trunk,
                cursor_db,
                require_file_overlap,
                branch_window,
                since,
                to,
                out,
                json,
                context_file,
            ).await?;
        }
        KegCommand::List => {
            handle_list_command(&git_repo, &database).await?;
        }
        KegCommand::Regenerate => {
            handle_regenerate_command(&git_repo, &database).await?;
        }
        KegCommand::Export { id } => {
            handle_export_command(&id, &database)?;
        }
        KegCommand::LedgerTail { context_file, n, pretty } => {
            commands::ledger_tail::execute(context_file, n, pretty)?;
        }
        KegCommand::LedgerVacuum { context_file, drop_invalid } => {
            commands::ledger_vacuum::execute(context_file, drop_invalid)?;
        }
        KegCommand::HookInstall => {
            commands::hook::install()?;
        }
        KegCommand::HookRemove => {
            commands::hook::remove()?;
        }
    }

    Ok(())
}

async fn handle_new_command(
    mut task_description: String,
    deep_mode: bool,
    git_repo: &git::GitRepo,
    database: &Database,
) -> Result<()> {
    // Only show logo in CLI mode, not TUI
    if std::env::var("KEG_TUI_MODE").is_err() {
        utils::print_logo();
        println!("🚀 Creating new task: {}", task_description);
        println!();
    }

    // Handle multiline input if task is from stdin or needs expansion
    if task_description == "-" {
        println!("📝 Enter your task description (Ctrl+D when done):");
        let mut buffer = String::new();
        io::stdin().read_to_string(&mut buffer)?;
        task_description = buffer.trim().to_string();
    }

    // Check if task description is empty after trimming
    if task_description.trim().is_empty() {
        return Err(anyhow!("Task description cannot be empty"));
    }

    // Load configuration and ensure API key
    let mut config = Config::load()?;
    let api_key = config.ensure_api_key()?;

    // Initialize LLM client
    let llm_client = LLMClient::new(
        api_key,
        config.default_model.clone(),
        config.fallback_model.clone(),
    );

    // Helper for conditional printing
    let tui_mode = std::env::var("KEG_TUI_MODE").is_ok();
    macro_rules! progress_print {
        ($($arg:tt)*) => {
            if !tui_mode {
                println!($($arg)*);
            }
        }
    }

    // Index codebase
    progress_print!("🔍 Phase 1/4: Indexing codebase...");
    let repo_path = git_repo.get_repo_root()?;

    // Use tree-sitter CodebaseIndexer for deep indexing, SimpleIndexer for quick mode
    let codebase_index = if deep_mode {
        progress_print!("  Using deep tree-sitter indexing for comprehensive analysis...");
        let mut indexer = CodebaseIndexer::new(deep_mode)?;
        indexer.index_codebase(&repo_path)?
    } else {
        progress_print!("  Using quick regex-based indexing...");
        let indexer = SimpleIndexer::new(deep_mode);
        let simple_index = indexer.index_codebase(&repo_path)?;

        // Convert SimpleCodebaseIndex to CodebaseIndex for compatibility
        indexing::CodebaseIndex {
            files: simple_index.files.iter().map(|f| indexing::FileInfo {
                path: f.path.clone(),
                language: f.language.clone(),
                lines: f.lines,
                functions: f.functions.iter().map(|func| indexing::FunctionInfo {
                    name: func.clone(),
                    signature: func.clone(),
                    doc_string: None,
                    line_start: 0,
                    line_end: 0,
                    is_async: false,
                    parameters: Vec::new(),
                    return_type: None,
                }).collect(),
                classes: f.classes.iter().map(|class| indexing::ClassInfo {
                    name: class.clone(),
                    methods: Vec::new(),
                    fields: Vec::new(),
                    line_start: 0,
                    line_end: 0,
                    parent_class: None,
                }).collect(),
                imports: f.imports.clone(),
                exports: Vec::new(),
                comments: Vec::new(),
                anti_patterns: Vec::new(),
            }).collect(),
            dependency_graph: Vec::new(),
            languages: simple_index.languages,
            total_lines: simple_index.total_lines,
            config_files: simple_index.config_files.iter().map(|c| indexing::ConfigFile {
                path: c.path.clone(),
                file_type: c.file_type.clone(),
                dependencies: c.dependencies.clone(),
                scripts: Vec::new(),
                ecosystem: c.ecosystem.clone(),
            }).collect(),
            docs: simple_index.docs.iter().map(|d| indexing::DocFile {
                path: d.path.clone(),
                content: d.content.clone(),
                file_type: d.file_type.clone(),
            }).collect(),
            architecture_summary: String::new(),
        }
    };

    // Analyze git history
    progress_print!("\n📚 Phase 2/4: Analyzing git history...");
    let git_analyzer = GitHistoryAnalyzer::new(&git_repo.repo);
    let git_analysis = git_analyzer.analyze_history(&task_description)?;

    // Get comprehensive LLM analysis - this is the core feature!
    let _snippet_count = codebase_index.files.len();
    progress_print!("\n🤖 Phase 3/4: Generating comprehensive AI analysis...");
    progress_print!("  This may take 30-60 seconds for the AI to analyze your codebase...");

    // Create rich context for LLM analysis
    let codebase_summary = format!(
        "CODEBASE OVERVIEW:\n\
        - Languages: {}\n\
        - Total files: {}\n\
        - Lines of code: {}\n\
        - Configuration files: {}\n\
        - Documentation files: {}\n\n\
        KEY FILES AND STRUCTURE:\n{}\n\n\
        SAMPLE IMPORTS/DEPENDENCIES:\n{}",
        codebase_index.languages.keys().cloned().collect::<Vec<_>>().join(", "),
        codebase_index.files.len(),
        codebase_index.total_lines,
        codebase_index.config_files.len(),
        codebase_index.docs.len(),
        codebase_index.files.iter()
            .take(15)
            .map(|f| format!("  - {} ({} LOC, {} functions, {} classes)",
                           f.path.display(),
                           f.lines,
                           f.functions.len(),
                           f.classes.len()))
            .collect::<Vec<_>>()
            .join("\n"),
        codebase_index.files.iter()
            .filter(|f| !f.imports.is_empty())
            .take(5)
            .map(|f| format!("  {} imports: {}",
                           f.path.display(),
                           f.imports.iter().take(3).cloned().collect::<Vec<_>>().join(", ")))
            .collect::<Vec<_>>()
            .join("\n")
    );

    let git_summary = format!(
        "GIT HISTORY ANALYSIS:\n\
        - Total commits analyzed: {}\n\
        - Active contributors: {}\n\
        - Repository patterns: {}\n\n\
        TOP CONTRIBUTORS:\n{}\n\n\
        RECENT COMMITS:\n{}",
        git_analysis.commits.len(),
        git_analysis.contributors.len(),
        git_analysis.patterns.len(),
        git_analysis.contributors.iter()
            .take(5)
            .map(|c| format!("  - {} ({} commits, expertise: {})",
                           c.name,
                           c.commit_count,
                           c.expertise_areas.join(", ")))
            .collect::<Vec<_>>()
            .join("\n"),
        git_analysis.commits.iter()
            .take(10)
            .map(|c| format!("  - {}: {} ({})",
                           &c.sha[..8],
                           c.message.lines().next().unwrap_or(""),
                           c.author))
            .collect::<Vec<_>>()
            .join("\n")
    );

    // Use LLM to generate comprehensive analysis
    let comprehensive_analysis = llm_client.analyze_codebase(&codebase_summary, &task_description).await
        .unwrap_or_else(|e| {
            eprintln!("⚠️  LLM codebase analysis failed: {}", e);
            "Unable to generate LLM analysis - proceeding with template-based approach.".to_string()
        });

    let git_insights = llm_client.analyze_git_history(&git_summary, &task_description).await
        .unwrap_or_else(|e| {
            eprintln!("⚠️  LLM git analysis failed: {}", e);
            "Unable to generate LLM git insights.".to_string()
        });

    // Generate comprehensive prompt
    progress_print!("\n📄 Phase 4/4: Finalizing prompt generation...");
    let repo_path = git_repo.get_repo_root()?;
    let current_branch = git_repo.get_current_branch()?;
    let prompt_generator = PromptGenerator::new(
        task_description.clone(),
        repo_path,
        current_branch.clone(),
    );

    // Generate LLM-powered comprehensive prompt
    let comprehensive_prompt = prompt_generator
        .generate_llm_powered_prompt(&codebase_index, &git_analysis, &comprehensive_analysis, &git_insights)
        .await?;

    // Create task summary
    let task_summary = prompt_generator.create_task_summary(&codebase_index);

    // Create and save task
    let task = Task::new(
        git_repo.repo_id.clone(),
        current_branch,
        comprehensive_prompt.clone(),
        task_summary,
    );

    database.save_task(&task)?;

    // Only show TUI prompt viewer in CLI mode
    if std::env::var("KEG_TUI_MODE").is_err() {
        println!("✅ Task created successfully!");
        println!("📋 Task ID: {}", task.id);
        println!("\n💡 Tip: Press Enter to view the full prompt in the TUI viewer");
        println!("Press any key to continue...");

        // Wait for user input
        let _ = std::io::stdin().read_line(&mut String::new());

        // Show prompt in TUI
        let mut app = App::new();
        app.current_prompt = comprehensive_prompt;
        app.state = AppState::PromptPreview;

        let mut terminal = tui::setup_terminal()?;
        let _result_app = tui::run_tui(&mut terminal, app).await?;
        tui::restore_terminal(&mut terminal)?;
    }

    Ok(())
}

async fn handle_checkpoint_command(
    git_repo: &git::GitRepo,
    database: &Database,
    log_sender: Option<mpsc::UnboundedSender<(String, tui::LogLevel)>>,
    project: Option<String>,
    limit: Option<usize>,
    full: bool,
    full_all: bool,
    project_all: bool,
    strict_branch: bool,
    trunk: Option<String>,
    cursor_db: Option<String>,
    require_file_overlap: bool,
    branch_window: bool,
    since: Option<String>,
    to: Option<String>,
    out: Option<String>,
    json: bool,
    context_file: Option<String>,
) -> Result<()> {
    // Prepare project + branch context early
    let repo_root = if let Some(p) = project { p } else { git_repo.get_repo_root().unwrap_or_else(|_| ".".to_string()) };
    let current_branch = git_repo.get_current_branch().unwrap_or_else(|_| "unknown".to_string());

    // IMMEDIATE - Send a log message right away to confirm we're running
    if let Some(ref sender) = log_sender {
        let _ = sender.send(("🎯 Checkpoint function called".to_string(), tui::LogLevel::Success));
    }

    // Build Cursor chat synthesizer input (native reader) — summary-first
    let mut cursor_opts = cursor_reader::Options::default();
    cursor_opts.limit = limit.unwrap_or(10);
    cursor_opts.full = full;
    cursor_opts.strict_branch = strict_branch;
    cursor_opts.trunk = trunk.clone();
    cursor_opts.cursor_db = cursor_db;
    cursor_opts.require_file_overlap = require_file_overlap;
    cursor_opts.branch_window = branch_window;
    cursor_opts.since = since;
    cursor_opts.to = to;
    cursor_opts.full_all = full_all;
    cursor_opts.project_all = project_all;

    let synth_input = match cursor_reader::build_synth_input(
        std::path::Path::new(&repo_root),
        &git_repo.repo,
        &current_branch,
        &cursor_opts,
    ) {
        Ok(v) => Some(v),
        Err(e) => {
            eprintln!("⚠️ Proceeding without Cursor conversations: {}", e);
            None
        }
    };

    // Read context data for JSON output
    let context_json_data = if json || out.is_some() {
        let context_path = context_file
            .as_ref()
            .map(|p| std::path::PathBuf::from(p))
            .unwrap_or_else(|| std::path::PathBuf::from(context_ledger::DEFAULT_CONTEXT_FILE));

        if context_path.exists() {
            // For JSON output, just include the raw context
            let context_ledger = context_ledger::ContextLedger::new(Some(context_path));
            if let Ok(content) = context_ledger.read_raw() {
                Some(serde_json::json!({
                    "context": content,
                    "file": context_ledger::DEFAULT_CONTEXT_FILE
                }))
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };

    // If requested, emit the synthesizer JSON now
    if let Some(ref si) = synth_input {
        if json || out.is_some() {
            let mut output = serde_json::to_value(si)?;
            if let Some(context) = context_json_data {
                output["context"] = context;
            }

            if json {
                println!("{}", serde_json::to_string_pretty(&output)?);
            }
            if let Some(out_file) = out.as_ref() {
                std::fs::write(out_file, serde_json::to_vec_pretty(&output)?)
                    .map_err(|e| anyhow!("Failed to write --out file: {}", e))?;
            }
        }
    }

    // Write debug log to file for troubleshooting
    let debug_log = |msg: &str| {
        use std::io::Write;
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("/tmp/keg_checkpoint_debug.log")
        {
            let _ = writeln!(file, "[{}] {}", chrono::Utc::now().format("%H:%M:%S"), msg);
        }
    };

    debug_log(&format!("checkpoint started, log_sender: {}", log_sender.is_some()));

    // Helper macro for logging
    macro_rules! log_info {
        ($msg:expr) => {
            if let Some(ref sender) = log_sender {
                let _ = sender.send(($msg.to_string(), tui::LogLevel::Info));
            } else {
                println!("{}", $msg);
            }
        };
    }

    macro_rules! log_success {
        ($msg:expr) => {
            if let Some(ref sender) = log_sender {
                let _ = sender.send(($msg.to_string(), tui::LogLevel::Success));
            } else {
                println!("{}", $msg);
            }
        };
    }

    macro_rules! log_warning {
        ($msg:expr) => {
            if let Some(ref sender) = log_sender {
                let _ = sender.send(($msg.to_string(), tui::LogLevel::Warning));
            } else {
                println!("{}", $msg);
            }
        };
    }

    macro_rules! log_error {
        ($msg:expr) => {
            if let Some(ref sender) = log_sender {
                let _ = sender.send(($msg.to_string(), tui::LogLevel::Error));
            } else {
                eprintln!("{}", $msg);
            }
        };
    }

    log_info!("🔄 Starting checkpoint analysis...");
    debug_log("Starting checkpoint task");

    // Small yield to allow logs to flow
    tokio::task::yield_now().await;

    // Find the most recent task for this repository
    log_info!("📋 Finding current task...");
    debug_log(&format!("Finding task for repo: {}", git_repo.repo_id));
    let tasks = database.get_tasks_for_repo(&git_repo.repo_id)?;
    let current_task = tasks.first()
        .ok_or_else(|| {
            log_error!("❌ No tasks found for current repository. Create one with `keg new`");
            anyhow!("No tasks found for current repository. Create one with `keg new`")
        })?;
    log_success!(format!("✅ Found task: {}", current_task.summary));

    // Load configuration
    log_info!("🔧 Loading configuration...");
    debug_log("Loading config");
    let config = Config::load()?;
    let api_key = config.openrouter_api_key
        .ok_or_else(|| {
            log_error!("❌ OpenRouter API key not configured!");
            anyhow!("OpenRouter API key not configured. Run `keg new` first.")
        })?;

    if api_key.is_empty() || api_key == "your_openrouter_api_key_here" {
        log_error!("❌ Invalid OpenRouter API key!");
        return Err(anyhow!("OpenRouter API key not properly configured"));
    }

    log_success!("✅ Configuration loaded");

    let llm_client = LLMClient::new(
        api_key.clone(),
        config.default_model,
        config.fallback_model,
    );

    // Get the current branch
    let current_branch = git_repo.get_current_branch()?;
    log_info!(format!("📚 Analyzing commit history on branch: {}", current_branch));

    let repo = &git_repo.repo;

    // Find the merge base with trunk to only get branch-specific commits
    let trunk_name = trunk.as_deref().unwrap_or_else(|| {
        if repo.find_reference("refs/remotes/origin/main").is_ok() {
            "origin/main"
        } else if repo.find_reference("refs/remotes/origin/master").is_ok() {
            "origin/master"
        } else if repo.find_reference("refs/heads/main").is_ok() {
            "main"
        } else {
            "master"
        }
    });

    // Get commits only on this branch
    let head = repo.head()?.target().ok_or_else(|| anyhow!("HEAD has no target"))?;
    let trunk_ref = repo.revparse_single(trunk_name).ok();
    let merge_base = if let Some(trunk_ref) = trunk_ref {
        repo.merge_base(head, trunk_ref.id()).ok()
    } else {
        None
    };

    let mut revwalk = repo.revwalk()?;
    revwalk.push_head()?;
    if let Some(merge_base) = merge_base {
        // Exclude commits before merge base
        revwalk.hide(merge_base)?;
    }
    revwalk.set_sorting(git2::Sort::TIME)?;

    // Collect branch-specific commits
    let commit_limit = 50; // Still have a reasonable limit
    log_info!(format!("📅 Collecting branch-specific commits (since {})",
                     trunk_name));

    let mut commit_summaries = Vec::new();
    let mut files_changed = HashSet::<String>::new();
    let mut total_additions = 0;
    let mut total_deletions = 0;

    // Store commit diffs for AI analysis
    struct CommitWithDiff {
        sha: String,
        time: String,
        author: String,
        message: String,
        diff_text: String,
        files: Vec<String>,
        additions: usize,
        deletions: usize,
    }
    let mut commits_with_diffs = Vec::new();

    log_info!("🔍 Scanning commit history and collecting diffs...");
    for (idx, oid) in revwalk.enumerate() {
        if idx >= commit_limit {
            log_info!(format!("📊 Reached commit limit of {}", commit_limit));
            break;
        }

        let oid = oid?;
        let commit = repo.find_commit(oid)?;
        let commit_time = chrono::DateTime::<chrono::Utc>::from_timestamp(commit.time().seconds(), 0)
            .unwrap_or_else(chrono::Utc::now);

        let summary = commit.summary().unwrap_or("No message").to_string();
        let author = commit.author().name().unwrap_or("Unknown").to_string();
        let mut commit_diff_text = String::new();
        let mut commit_files = Vec::new();
        let mut commit_additions = 0;
        let mut commit_deletions = 0;

        // Get diff stats and actual diff for this commit
        if let Ok(parent) = commit.parent(0) {
            if let Ok(mut diff) = repo.diff_tree_to_tree(
                Some(&parent.tree()?),
                Some(&commit.tree()?),
                None
            ) {
                // Configure diff options to get text content
                let mut diff_opts = git2::DiffOptions::new();
                diff_opts.context_lines(3);

                if let Ok(stats) = diff.stats() {
                    commit_additions = stats.insertions();
                    commit_deletions = stats.deletions();
                    total_additions += commit_additions;
                    total_deletions += commit_deletions;
                }

                // First pass: collect file changes
                diff.foreach(
                    &mut |delta, _| {
                        if let Some(path) = delta.new_file().path() {
                            let path_str = path.to_string_lossy().to_string();
                            files_changed.insert(path_str.clone());
                            commit_files.push(path_str);
                        }
                        true
                    },
                    None,
                    None,
                    None,
                )?;

                // Second pass: collect diff text using print method
                let mut diff_text_buf = Vec::new();
                diff.print(git2::DiffFormat::Patch, |_delta, _hunk, line| {
                    if diff_text_buf.len() < 5000 {
                        let prefix = match line.origin() {
                            '+' => "+",
                            '-' => "-",
                            ' ' => " ",
                            _ => "",
                        };
                        if let Ok(content) = std::str::from_utf8(line.content()) {
                            diff_text_buf.push(format!("{}{}", prefix, content));
                        }
                    }
                    true
                })?;
                commit_diff_text = diff_text_buf.join("");
            }
        }

        // Store commit with diff for AI analysis
        commits_with_diffs.push(CommitWithDiff {
            sha: oid.to_string()[..8].to_string(),
            time: commit_time.format("%Y-%m-%d %H:%M").to_string(),
            author: author.clone(),
            message: summary.clone(),
            diff_text: commit_diff_text,
            files: commit_files,
            additions: commit_additions,
            deletions: commit_deletions,
        });

        commit_summaries.push(format!(
            "  - {} by {} - {}",
            commit_time.format("%Y-%m-%d %H:%M"),
            author,
            summary
        ));
    }

    log_success!(format!("📊 Found {} commits with {} files changed",
                         commits_with_diffs.len(), files_changed.len()));

    // If no commits at all (unlikely but possible in new repo)
    if commits_with_diffs.is_empty() {
        log_warning!("ℹ️  No commits found in repository history.");
        log_info!("💡 Make some commits first, then run checkpoint again.");
        return Ok(());
    }

    // Build the structured checkpoint context
    let mut checkpoint_context = String::new();

    // Header
    checkpoint_context.push_str("# Keg Checkpoint Update\n\n");
    checkpoint_context.push_str(&format!(
        "**Repository**: {}\n\
        **Branch**: {}\n\
        **Checkpoint Time**: {}\n\n",
        git_repo.repo_id,
        current_branch,
        chrono::Utc::now().format("%Y-%m-%d %H:%M:%S UTC")
    ));

    // Section 1: Task (from current task)
    checkpoint_context.push_str("## Task\n\n");
    let task_desc = current_task.summary.split(" - ").next()
        .unwrap_or(&current_task.summary);
    checkpoint_context.push_str(&format!("{}\n\n", task_desc));

    // Section 2: Branch History (commits on this branch only)
    checkpoint_context.push_str("## Branch History\n\n");
    checkpoint_context.push_str(&format!(
        "**Branch**: {} (vs {})\n\
        **Commits on branch**: {}\n\
        **Files modified**: {}\n\
        **Lines added**: {} | **Lines removed**: {}\n\n",
        current_branch,
        trunk_name,
        commits_with_diffs.len(),
        files_changed.len(),
        total_additions,
        total_deletions
    ));

    if !commits_with_diffs.is_empty() {
        checkpoint_context.push_str("### Recent Commits:\n\n");

        // Only analyze recent commits with AI (to save tokens/time)
        let commits_to_analyze = 5.min(commits_with_diffs.len());
        if commits_to_analyze > 0 {
            log_info!(format!("🤖 Analyzing {} most recent commit diffs...", commits_to_analyze));
        }

        for (idx, commit_info) in commits_with_diffs.iter().enumerate() {
            checkpoint_context.push_str(&format!(
                "#### Commit {} - {}\n",
                commit_info.sha,
                commit_info.time
            ));
            checkpoint_context.push_str(&format!("**Author**: {}\n", commit_info.author));
            checkpoint_context.push_str(&format!("**Message**: {}\n", commit_info.message));
            checkpoint_context.push_str(&format!("**Changes**: {} files, +{} -{}\n\n",
                                                commit_info.files.len(),
                                                commit_info.additions,
                                                commit_info.deletions));

            // Generate AI summary only for recent commits
            if idx < commits_to_analyze && !commit_info.diff_text.is_empty() && commit_info.diff_text.len() > 50 {
                log_info!(format!("  Analyzing diff for commit {}...", &commit_info.sha));

                let diff_analysis_prompt = format!(
                    "Analyze this git diff and provide a brief 2-3 sentence summary of what actually changed. \
                    Focus on the functional changes, not just file names. Be specific about what was added, \
                    modified, or removed:\n\nFiles changed: {}\n\nDiff:\n{}\n\nProvide a concise summary:",
                    commit_info.files.join(", "),
                    if commit_info.diff_text.len() > 3000 {
                        &commit_info.diff_text[..3000]
                    } else {
                        &commit_info.diff_text
                    }
                );

                // Try to get AI analysis with timeout
                match tokio::time::timeout(
                    std::time::Duration::from_secs(10),
                    llm_client.analyze_codebase(&diff_analysis_prompt, "summarize changes")
                ).await {
                    Ok(Ok(analysis)) => {
                        checkpoint_context.push_str("**AI Summary of Changes**:\n");
                        checkpoint_context.push_str(&format!("{}\n\n", analysis));
                    },
                    _ => {
                        // Fallback to listing files if AI fails
                        checkpoint_context.push_str("**Files Modified**:\n");
                        for file in &commit_info.files {
                            checkpoint_context.push_str(&format!("- {}\n", file));
                        }
                        checkpoint_context.push_str("\n");
                    }
                }
            } else {
                // Just list files if no diff or very small diff
                if !commit_info.files.is_empty() {
                    checkpoint_context.push_str("**Files Modified**:\n");
                    for file in &commit_info.files {
                        checkpoint_context.push_str(&format!("- {}\n", file));
                    }
                    checkpoint_context.push_str("\n");
                }
            }
        }
    }

    // Section 3: Relevant Files (files changed in these commits)
    checkpoint_context.push_str("## Relevant Files\n\n");
    if files_changed.is_empty() {
        checkpoint_context.push_str("No files modified in recent commits.\n\n");
    } else {
        checkpoint_context.push_str(&format!("Files modified in the {} recent commits:\n\n", commit_summaries.len()));
        for file in files_changed.iter().take(20) {
            checkpoint_context.push_str(&format!("- `{}`\n", file));
        }
        if files_changed.len() > 20 {
            checkpoint_context.push_str(&format!("... and {} more files\n", files_changed.len() - 20));
        }
        checkpoint_context.push_str("\n");
    }

    // Section 4: Relevant Repository Commits (placeholder - already covered above)
    checkpoint_context.push_str("## Relevant Repository Commits\n\n");
    checkpoint_context.push_str("See Task History section above for recent commit details.\n\n");

    // Section 4.5: Relevant Conversations from Cursor (summary-first)
    if let Some(ref si) = synth_input {
        if !si.conversations.is_empty() {
            checkpoint_context.push_str("## Relevant Conversations (Cursor)\n\n");
            let limit = si.conversations.len().min(10);
            for conv in si.conversations.iter().take(limit) {
                checkpoint_context.push_str(&format!(
                    "- {} (relevance {:.2}, {})\n  Summary: {}\n",
                    conv.title,
                    conv.relevance,
                    conv.when,
                    conv.ai_summary
                ));
                if !conv.file_refs.is_empty() {
                    let files_list = conv.file_refs.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
                    checkpoint_context.push_str(&format!("  Files: {}\n", files_list));
                }
                checkpoint_context.push_str("\n");
            }
            checkpoint_context.push_str("\n");
        }
    }

    // Section 4.6: Agent Context from .keg/context.txt
    let context_path = context_file
        .map(|p| std::path::PathBuf::from(p))
        .unwrap_or_else(|| std::path::PathBuf::from(context_ledger::DEFAULT_CONTEXT_FILE));

    let _ledger_data = if context_path.exists() {
        log_info!("📖 Reading context file...");

        // Load configuration to get API key for AI parsing
        let config = Config::load().ok();
        let api_key = config.and_then(|c| c.openrouter_api_key);

        if let Some(api_key) = api_key {
            let llm_client = LLMClient::new(
                api_key,
                "x-ai/grok-code-fast-1".to_string(),
                "anthropic/claude-sonnet-4".to_string(),
            );

            let context_ledger = context_ledger::ContextLedger::new(Some(context_path.clone()));
            let limit = if full { 20 } else { 10 };

            match context_ledger.extract_items(&llm_client, &current_branch, limit).await {
                Ok(items) => {
                    if items.total_count() > 0 {
                        checkpoint_context.push_str("## Agent Context (from .keg/context.txt)\n\n");
                        checkpoint_context.push_str(&items.format_for_checkpoint());
                    }
                    log_success!(format!("✅ Extracted {} items from context", items.total_count()));
                    Some(items)
                }
                Err(e) => {
                    log_warning!(format!("⚠️  Failed to parse context with AI: {}", e));
                    // Try fallback extraction
                    let context_ledger = context_ledger::ContextLedger::new(Some(context_path.clone()));
                    if let Ok(content) = context_ledger.read_raw() {
                        if !content.is_empty() {
                            checkpoint_context.push_str("## Agent Context (raw from .keg/context.txt)\n\n");
                            checkpoint_context.push_str("```\n");
                            let preview = if content.len() > 2000 {
                                &content[content.len() - 2000..]
                            } else {
                                &content
                            };
                            checkpoint_context.push_str(preview);
                            checkpoint_context.push_str("\n```\n\n");
                        }
                    }
                    None
                }
            }
        } else {
            log_warning!("⚠️  No API key configured, showing raw context");
            let context_ledger = context_ledger::ContextLedger::new(Some(context_path.clone()));
            if let Ok(content) = context_ledger.read_raw() {
                if !content.is_empty() {
                    checkpoint_context.push_str("## Agent Context (raw from .keg/context.txt)\n\n");
                    checkpoint_context.push_str("```\n");
                    let preview = if content.len() > 2000 {
                        &content[content.len() - 2000..]
                    } else {
                        &content
                    };
                    checkpoint_context.push_str(preview);
                    checkpoint_context.push_str("\n```\n\n");
                }
            }
            None
        }
    } else {
        log_info!("ℹ️  No .keg/context.txt found → continuing without agent context.");
        None
    };

    // Section 5: Relevant Contributors (would need to extract from commits)
    checkpoint_context.push_str("## Relevant Contributors\n\n");
    checkpoint_context.push_str("Contributors to recent commits are listed in Task History above.\n\n");

    // Section 6: Codebase Meta
    checkpoint_context.push_str("## Codebase Meta\n\n");
    checkpoint_context.push_str(&format!(
        "This checkpoint captures the full development history for the '{}' task.\n\
        The commit history above shows all {} commits in the repository.\n",
        task_desc,
        commits_with_diffs.len()
    ));

    // Use LLM to generate an intelligent checkpoint summary
    log_info!("🤖 Generating AI-powered checkpoint analysis...");
    log_info!("⏳ Contacting OpenRouter API (timeout: 30s)...");
    debug_log("About to call OpenRouter API");

    // Try to call the API with timeout
    let checkpoint_analysis = match tokio::time::timeout(
        std::time::Duration::from_secs(30),
        llm_client.analyze_codebase(
            &checkpoint_context,
            &format!("Based on these recent commits, provide a brief analysis of: \
                     1) What has been accomplished, \
                     2) The current state of the task '{}', \
                     3) What likely remains to be done", current_task.summary)
        )
    ).await {
        Ok(Ok(analysis)) => {
            log_success!("✅ AI analysis completed");
            analysis
        },
        Ok(Err(e)) => {
            log_error!(format!("❌ API Error: {}", e));
            log_warning!("⚠️ Creating checkpoint without AI analysis");
            format!("[AI analysis failed: {}]\nCheckpoint saved with commit history only.", e)
        },
        Err(_) => {
            log_error!("❌ API call timed out after 30 seconds");
            log_warning!("⚠️ Creating checkpoint without AI analysis");
            "[AI analysis timed out]\nCheckpoint saved with commit history only.".to_string()
        }
    };

    // Update the task prompt with checkpoint information
    let mut updated_task = current_task.clone();

    // Append the new checkpoint in a clean format
    updated_task.prompt = format!(
        "{}\n\n---\n\n{}\n\n### AI Analysis:\n\n{}",
        current_task.prompt,
        checkpoint_context,
        checkpoint_analysis
    );
    updated_task.updated_at = chrono::Utc::now();

    log_info!("💾 Saving checkpoint to database...");
    database.update_task(&updated_task)?;

    log_success!("✅ Task checkpoint updated successfully!");
    log_success!(format!("📊 Summary: {} commits, {} files changed, +{} -{} lines",
                         commit_summaries.len(), files_changed.len(), total_additions, total_deletions));

    Ok(())
}

async fn handle_list_command(
    git_repo: &git::GitRepo,
    database: &Database,
) -> Result<()> {
    std::fs::write("/tmp/keg_handle_list.log", "handle_list_command called, starting interactive TUI\n").ok();

    // Just run the full interactive TUI
    run_interactive_tui().await
}

async fn handle_regenerate_command(
    git_repo: &git::GitRepo,
    database: &Database,
) -> Result<()> {
    println!("🔄 Regenerating prompt with fresh analysis...");

    // Find the most recent task for this repository
    let tasks = database.get_tasks_for_repo(&git_repo.repo_id)?;
    let current_task = tasks.first()
        .ok_or_else(|| anyhow!("No tasks found for current repository. Create one with `keg new`"))?;

    // Extract original task description from the prompt (simplified)
    let task_description = current_task.summary.split(" - ").next()
        .unwrap_or(&current_task.summary)
        .to_string();

    // Reindex and regenerate completely
    handle_new_command(task_description, true, git_repo, database).await?;

    println!("✅ Task regenerated successfully!");

    Ok(())
}

fn handle_export_command(task_id: &str, database: &Database) -> Result<()> {
    let task = database.get_task_by_id(task_id)?
        .ok_or_else(|| anyhow!("Task with ID '{}' not found", task_id))?;

    let json_output = serde_json::to_string_pretty(&task)?;
    println!("{}", json_output);

    Ok(())
}

// Handle multiline input for the TUI
async fn run_interactive_tui() -> Result<()> {
    // Debug log
    std::fs::write("/tmp/keg_start.log", "TUI started\n").ok();

    // Validate git repository
    let git_repo = match validate_git_repo() {
        Ok(repo) => repo,
        Err(_) => {
            eprintln!("❌ Not a git repository. Keg requires a git repository to run.");
            return Ok(());
        }
    };

    // Initialize database
    let database = Database::new()?;

    // Load existing tasks
    let tasks = database.get_tasks_for_repo(&git_repo.repo_id)?;

    // Create app and set initial state
    let mut app = App::new();
    app.set_tasks(tasks);
    app.state = AppState::MainMenu;

    // Setup terminal and run TUI
    let mut terminal = tui::setup_terminal()?;

    let mut loop_count = 0;
    loop {
        loop_count += 1;

        // Write to file instead of eprintln
        let debug_msg = format!("Loop {}: app state = {:?}\n", loop_count, app.state);
        std::fs::write("/tmp/keg_loop.log", &debug_msg).ok();
        eprintln!("DEBUG: Main loop iteration {}, app state: {:?}", loop_count, app.state);

        let result_app = tui::run_tui(&mut terminal, app).await?;

        let debug_msg2 = format!("Loop {}: run_tui returned state = {:?}\n", loop_count, result_app.state);
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("/tmp/keg_loop.log")
            .unwrap();
        use std::io::Write;
        writeln!(file, "{}", debug_msg2).ok();
        eprintln!("DEBUG: run_tui returned with state: {:?}", result_app.state);

        // ALWAYS assign app for next iteration
        app = result_app;

        // Check if user wants to exit
        if app.state == AppState::Exit {
            break;
        }

        // Handle different processing states
        if app.state == AppState::RunningCheckpoint {
            // Remove all the test code and run the real checkpoint
            eprintln!("DEBUG: Starting real checkpoint processing");

            // IMMEDIATE DEBUG - Write file to confirm we're here
            std::fs::write("/tmp/keg_checkpoint_entered.txt",
                format!("Entered checkpoint state at {}", chrono::Utc::now())).ok();

            // Now continue with actual checkpoint
            app.log("🔄 Starting real checkpoint process...".to_string(), tui::LogLevel::Info);
            app.log(format!("📋 Repository: {}", git_repo.repo_id), tui::LogLevel::Info);
            terminal.draw(|f| tui::ui(f, &mut app))?;

            // Write debug info
            std::fs::write("/tmp/keg_checkpoint_repo.txt",
                format!("Repo ID: {}\nPath: {:?}\nTime: {}",
                    git_repo.repo_id,
                    git_repo.get_repo_root(),
                    chrono::Utc::now())).ok();

            // Find the most recent task
            app.log("🔎 Looking for tasks in database...".to_string(), tui::LogLevel::Info);
            terminal.draw(|f| tui::ui(f, &mut app))?;

            let tasks = match database.get_tasks_for_repo(&git_repo.repo_id) {
                Ok(t) => {
                    eprintln!("DEBUG: Found {} tasks for repo {}", t.len(), git_repo.repo_id);
                    t
                },
                Err(e) => {
                    app.set_error(format!("❌ Database error: {}", e));
                    app.log(format!("❌ Failed to query database: {}", e), tui::LogLevel::Error);
                    terminal.draw(|f| tui::ui(f, &mut app))?;
                    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                    app.state = AppState::MainMenu;
                    continue;
                }
            };

            app.log(format!("📦 Found {} tasks", tasks.len()), tui::LogLevel::Info);
            terminal.draw(|f| tui::ui(f, &mut app))?;

            if let Some(current_task) = tasks.first() {
                eprintln!("DEBUG: Processing task: {}", current_task.summary);
                app.log(format!("✅ Found task: {}", current_task.summary), tui::LogLevel::Success);
                app.log(format!("🕰️ Created: {}", current_task.created_at.format("%Y-%m-%d %H:%M")), tui::LogLevel::Info);
                app.processing_message = "Running checkpoint analysis...".to_string();
                terminal.draw(|f| tui::ui(f, &mut app))?;

                // Create log channel
                let (log_tx, mut log_rx) = mpsc::unbounded_channel::<(String, tui::LogLevel)>();

                // Write comprehensive debug file
                std::fs::write("/tmp/keg_checkpoint_task.txt",
                    format!("Task: {}\nCreated: {}\nRepo: {}\nStarting checkpoint at: {}",
                        current_task.summary,
                        current_task.created_at,
                        git_repo.repo_id,
                        chrono::Utc::now())).ok();

                // Log that we're about to call the checkpoint
                app.log("⏳ Calling checkpoint command (timeout: 40s)...".to_string(), tui::LogLevel::Warning);
                terminal.draw(|f| tui::ui(f, &mut app))?;

                // Run checkpoint with timeout and logging
                let checkpoint_future = tokio::time::timeout(
                    std::time::Duration::from_secs(40),
                    handle_checkpoint_command(
                        &git_repo,
                        &database,
                        Some(log_tx.clone()),
                        None,
                        None,
                        false,
                        false,
                        false,
                        false,
                        None, // trunk
                        None, // cursor_db
                        false, // require_file_overlap
                        false, // branch_window
                        None, // since
                        None, // to
                        None, // out
                        false, // json
                        None, // context_file
                    )
                );

                // Pin the future so we can poll it
                tokio::pin!(checkpoint_future);

                let mut tick = 0;
                loop {
                    tick += 1;

                    // Drain all log messages
                    while let Ok((msg, level)) = log_rx.try_recv() {
                        app.log(msg, level);
                    }

                    // Update UI every few ticks
                    if tick % 5 == 0 {
                        app.processing_message = format!("Processing... ({} seconds)", tick / 10);
                        terminal.draw(|f| tui::ui(f, &mut app))?;
                    }

                    // Check if future is ready
                    use std::task::Poll;
                    use futures::FutureExt;
                    let waker = futures::task::noop_waker();
                    let mut context = std::task::Context::from_waker(&waker);

                    match checkpoint_future.poll_unpin(&mut context) {
                        Poll::Ready(result) => {
                            match result {
                                Ok(Ok(_)) => {
                                    app.log("✅ Checkpoint saved!".to_string(), tui::LogLevel::Success);
                                    terminal.draw(|f| tui::ui(f, &mut app))?;
                                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;

                                    // Reload tasks
                                    let tasks = database.get_tasks_for_repo(&git_repo.repo_id)?;
                                    app.set_tasks(tasks);
                                    app.state = AppState::TaskList;
                                }
                                Ok(Err(e)) => {
                                    app.set_error(format!("❌ Checkpoint failed: {}", e));
                                    terminal.draw(|f| tui::ui(f, &mut app))?;
                                    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                                    app.state = AppState::MainMenu;
                                }
                                Err(_) => {
                                    app.set_error("❌ Checkpoint timed out after 40 seconds. Check API key.".to_string());
                                    terminal.draw(|f| tui::ui(f, &mut app))?;
                                    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                                    app.state = AppState::MainMenu;
                                }
                            }
                            break;
                        }
                        Poll::Pending => {
                            // Continue polling
                        }
                    }

                    // Handle escape
                    if crossterm::event::poll(std::time::Duration::from_millis(50))? {
                        if let crossterm::event::Event::Key(key) = crossterm::event::read()? {
                            if key.code == KeyCode::Esc {
                                app.set_error("⚠️ Checkpoint cancelled by user".to_string());
                                app.state = AppState::MainMenu;
                                break;
                            }
                        }
                    }

                    // Small delay
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
            } else {
                eprintln!("DEBUG: No tasks found for repository {}", git_repo.repo_id);
                app.set_error("❌ No tasks found for this repository".to_string());
                app.log("Run 'keg new <description>' to create a task first".to_string(), tui::LogLevel::Warning);
                app.log(format!("Repository ID: {}", git_repo.repo_id), tui::LogLevel::Info);
                terminal.draw(|f| tui::ui(f, &mut app))?;
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                app.state = AppState::MainMenu;
            }
            eprintln!("DEBUG: Checkpoint processing complete, continuing main loop");
        } else if app.state == AppState::RunningRegenerate {
            // Run regenerate command (app already assigned above)
            app.processing_message = "Regenerating task with fresh analysis...".to_string();

            let regenerate_result = handle_regenerate_command(&git_repo, &database).await;

            match regenerate_result {
                Ok(_) => {
                    // Reload tasks and show list
                    let tasks = database.get_tasks_for_repo(&git_repo.repo_id)?;
                    app.set_tasks(tasks);
                    app.state = AppState::TaskList;
                }
                Err(e) => {
                    app.processing_message = format!("Regenerate error: {}", e);
                    app.state = AppState::MainMenu;
                }
            }
        } else if app.state == AppState::TaskInputProcessing && !app.task_input.is_empty() {
            // Show processing in TUI (app already assigned above)
            app.processing_message = "Creating task...".to_string();

            // Set environment variable to indicate TUI mode
            std::env::set_var("KEG_TUI_MODE", "1");

            // Process the task
            let task_result = handle_new_command(
                app.task_input.clone(),
                false,  // Default to quick mode in TUI
                &git_repo,
                &database,
            ).await;

            match task_result {
                Ok(_) => {
                    // Reload tasks and show list
                    let tasks = database.get_tasks_for_repo(&git_repo.repo_id)?;
                    app.set_tasks(tasks);
                    app.state = AppState::TaskList;
                    app.task_input.clear();
                }
                Err(e) => {
                    app.processing_message = format!("Error: {}", e);
                    app.state = AppState::MainMenu;
                }
            }
        }
        // app is already assigned at the top, so no else block needed
    }

    tui::restore_terminal(&mut terminal)?;
    Ok(())
}

fn read_multiline_input() -> Result<String> {
    println!("📝 Enter your task description (empty line to finish):");
    let mut lines = Vec::new();
    let stdin = io::stdin();

    loop {
        let mut line = String::new();
        stdin.read_line(&mut line)?;

        if line.trim().is_empty() {
            break;
        }

        lines.push(line.trim_end().to_string());
    }

    if lines.is_empty() {
        Err(anyhow!("Task description cannot be empty"))
    } else {
        Ok(lines.join("\n"))
    }
}
