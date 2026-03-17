use anyhow::{Result, Context as _, anyhow};
use chrono::{DateTime, Utc};
use copypasta::{ClipboardContext, ClipboardProvider};
use git2::Repository;
use std::fs;
use std::path::{Path, PathBuf};

mod ai_rules;

mod hooks;
use hooks::{HooksManager, AITool};

const CURSOR_RULE_TEMPLATE: &str = r#"---
description: Goal: Context logger – your goal is to preserve conversation context, todos, and decisions you've made as you interact with the user.
globs:
alwaysApply: true
---

AFTER EVERY RESPONSE FROM YOU including task planning, todos, bugs, decisions or any thoughts you need to append and log the following content to the `{CONTEXT_FILE}` file. Append-only when writing the file; do not overwrite previous lines. Your goal is to make sure we are always keeping really relevant context as you converse with the user and pair program with them.


TEMPLATE:

Timestamp: Timestamp ISO time (UTC)
Branch: current branch
Type: "todos" | "decision" | "bug" | "notes"
Prompt: the insturction from the user.
Summary: list of todos, decision summary, bug fix summary, and next steps to take.
Relevant files: Any files touched or discussed (repo-relative paths)
========

EXAMPLE:

Timestamp: 2025-09-26T00:00:00Z
Branch: "feat/calculator"
Type: "todos"
Summary:
  - ✅ Done – Added trigonometry, logarithms and constants as mathematical functions to calculator app
  - ✅ Done – Error Handling Consistency - Fix the anyhow/MathError inconsistency
  - ✅ Done – Complex Expression Parsing - Support parentheses and order of operations

  - 🎯 TODO – Unit Conversion System - Integrate measurement conversions
  - 🎯 TODO – Performance & Async Support - Handle heavy computations efficiently

Relevant files: "/os-math/src/mod.rs", "/os-math/src/calculator.rs", "/os-math/src/README.md"


Consider your response incomplete, if you do not add a log.
"#;

#[derive(Clone)]
pub struct Keg {
    repo_path: PathBuf,
    pub branch: String,
    context_file: PathBuf,
}

impl Keg {
    pub fn new() -> Result<Self> {
        let repo = Repository::open_from_env()
            .context("Not in a git repository")?;

        let repo_path = repo.workdir()
            .ok_or_else(|| anyhow!("Could not get repository working directory"))?
            .to_path_buf();

        let branch = Self::get_current_branch(&repo)?;
        let context_file = PathBuf::from(format!(".keg/{}-context.txt", branch));

        Ok(Self { repo_path, branch, context_file })
    }

    pub fn check_status(&self) -> String {
        let mut status = Vec::new();

        // Check if KEG is initialized for this branch
        if !self.context_file.exists() {
            status.push(format!(" ⚠️  Branch '{}' not initialized - run 'init' first", self.branch));
        } else {
            status.push(format!(" ✅ Branch '{}' is initialized", self.branch));

            // Check if Cursor rules point to correct file
            if let Ok(is_switch) = self.detect_branch_switch() {
                if is_switch {
                    status.push(" ⚠️  Cursor rules point to different branch - run 'init' to update".to_string());
                }
            }

            // Show context file stats
            if let Ok(content) = fs::read_to_string(&self.context_file) {
                let entry_count = content.matches("Timestamp:").count();
                if entry_count > 0 {
                    status.push(format!(" 📄 {} entries in context log", entry_count));
                } else {
                    status.push(" 📄 Context log is empty (Cursor will populate it)".to_string());
                }
            }
        }

        status.join("\n")
    }

    fn get_current_branch(repo: &Repository) -> Result<String> {
        let head = repo.head()?;
        let branch = head.shorthand()
            .ok_or_else(|| anyhow!("Could not determine branch name"))?
            .to_string();

        // Sanitize branch name for filename
        let sanitized = branch.replace('/', "-")
                             .replace('\\', "-")
                             .replace(' ', "-");
        Ok(sanitized)
    }

    pub fn init(&self) -> Result<String> {
        let mut output = Vec::new();
        output.push(format!(" 🚀 Initializing KEG for branch: {}", self.branch));

        // Create .keg directory
        if !Path::new(".keg").exists() {
            fs::create_dir_all(".keg")?;
            output.push(" ✅ Created .keg directory".to_string());
        }

        // Check if switching from another branch
        let is_branch_switch = self.detect_branch_switch()?;
        if is_branch_switch {
            output.push(" 🔄 Detected branch switch - updating Cursor rules".to_string());
        }

        // Create context file if it doesn't exist
        if !self.context_file.exists() {
            fs::write(&self.context_file, "")?;
            output.push(format!(" ✅ Created context file: {}", self.context_file.display()));
        } else {
            output.push(format!(" ℹ️  Using existing context file: {}", self.context_file.display()));

            // Show a preview of existing content
            if let Ok(content) = fs::read_to_string(&self.context_file) {
                let lines: Vec<&str> = content.lines().collect();
                if !lines.is_empty() {
                    output.push(format!(" 📄 Found {} existing entries",
                        content.matches("Timestamp:").count()));
                }
            }
        }

        // Setup AI tools using the new hooks system
        let hooks_manager = HooksManager::new(self.context_file.clone(), self.branch.clone())?;
        let detected_tools = hooks_manager.detect_tools();

        if !detected_tools.is_empty() {
            output.push(" 🔍 Detected AI tools:".to_string());
            for tool in &detected_tools {
                output.push(format!("    • {}", tool.name()));
            }

            output.push(" 🔧 Configuring integrations...".to_string());
            for tool in &detected_tools {
                match hooks_manager.setup_tool(tool) {
                    Ok(msg) => output.push(format!("    ✅ {}", msg)),
                    Err(e) => output.push(format!("    ⚠️  Failed to setup {}: {}", tool.name(), e)),
                }
            }
        } else {
            output.push(" ℹ️  No AI tools detected. Run 'keg setup' after installing tools.".to_string());
        }

        output.push("\n ✨ KEG ready for branch: {}".to_string().replace("{}", &self.branch));
        output.push(format!(" 📝 Context file: {}", self.context_file.display()));

        Ok(output.join("\n"))
    }

    fn detect_branch_switch(&self) -> Result<bool> {
        // Check any of the AI assistant config files
        let configs = vec![
            PathBuf::from(".cursor/rules/keg.mdc"),
            PathBuf::from(".claude/claude_code_instructions.md"),
            PathBuf::from(".github/copilot-instructions.md"),
            PathBuf::from(".aider.conf.yml"),
        ];

        for config in configs {
            if config.exists() {
                let content = fs::read_to_string(&config)?;
                let current_file = self.context_file.display().to_string();
                if !content.contains(&current_file) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    fn update_cursor_rules(&self) -> Result<()> {
        // Cursor uses .cursor/rules/ directory
        let cursor_rules_dir = PathBuf::from(".cursor/rules");
        fs::create_dir_all(&cursor_rules_dir)?;

        // The file should be .mdc extension
        let rules_file = cursor_rules_dir.join("keg.mdc");
        let content = CURSOR_RULE_TEMPLATE.replace("{CONTEXT_FILE}",
            &self.context_file.display().to_string());

        fs::write(&rules_file, content)?;
        // Don't print here - it breaks the TUI

        Ok(())
    }

    pub fn generate_context(&self) -> Result<String> {
        // Don't print here - it breaks the TUI

        let now = Utc::now();
        let repo_name = self.get_repo_name()?;

        // Get recent commits on this branch
        let commits = self.get_branch_commits()?;

        // Read agent worklog
        let worklog = if self.context_file.exists() {
            fs::read_to_string(&self.context_file)?
        } else {
            String::from("No agent worklog found yet. Run `keg init` first.")
        };

        // Build the context
        let context = format!(
            r#"========= WORK LOG CONTEXT =========

            You are a coding agent working on a task for the user. Here is the most up to date context of the task.

            Repository: {}
            Branch: {}
            Last Updated: {}

            Recent Branch Commits:

            {}

            <Agent Worklog>
            {}
            </Agent Worklog>

            ========= Generated by KEG, context on tap ========="#,
            repo_name,
            self.branch,
            now.format("%Y-%m-%d %H:%M:%S UTC"),
            commits,
            worklog
        );

        Ok(context)
    }

    fn get_repo_name(&self) -> Result<String> {
        let name = self.repo_path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown")
            .to_string();

        Ok(name)
    }

    fn get_branch_commits(&self) -> Result<String> {
        let repo = Repository::open(&self.repo_path)?;

        // Find merge base with main/master
        let head = repo.head()?.target()
            .ok_or_else(|| anyhow!("HEAD has no target"))?;

        let trunk = if repo.find_reference("refs/remotes/origin/main").is_ok() {
            "origin/main"
        } else if repo.find_reference("refs/remotes/origin/master").is_ok() {
            "origin/master"
        } else if repo.find_reference("refs/heads/main").is_ok() {
            "main"
        } else {
            "master"
        };

        let trunk_ref = repo.revparse_single(trunk).ok();
        let merge_base = if let Some(trunk_ref) = trunk_ref {
            repo.merge_base(head, trunk_ref.id()).ok()
        } else {
            None
        };

        // Walk commits
        let mut revwalk = repo.revwalk()?;
        revwalk.push_head()?;
        if let Some(merge_base) = merge_base {
            revwalk.hide(merge_base)?;
        }
        revwalk.set_sorting(git2::Sort::TIME)?;

        let mut commits_str = String::new();
        let mut count = 0;

        for oid in revwalk {
            if count >= 10 { // Limit to 10 recent commits
                break;
            }

            let oid = oid?;
            let commit = repo.find_commit(oid)?;
            let time = DateTime::<Utc>::from_timestamp(commit.time().seconds(), 0)
                .unwrap_or_else(Utc::now);

            // Get changed files
            let mut files = Vec::new();
            if let Ok(parent) = commit.parent(0) {
                if let Ok(diff) = repo.diff_tree_to_tree(
                    Some(&parent.tree()?),
                    Some(&commit.tree()?),
                    None
                ) {
                    diff.foreach(
                        &mut |delta, _| {
                            if let Some(path) = delta.new_file().path() {
                                files.push(path.to_string_lossy().to_string());
                            }
                            true
                        },
                        None,
                        None,
                        None,
                    )?;
                }
            }

            commits_str.push_str(&format!(
                r#"<commit>
                <hash>{}</hash>
                <date>{}</date>
                <author>{}</author>
                <message>{}</message>
                <files>{}</files>
                </commit>
                "#,
                &oid.to_string()[..8],
                time.format("%Y-%m-%d %H:%M:%S"),
                commit.author().name().unwrap_or("Unknown"),
                commit.summary().unwrap_or("No message"),
                files.join(", ")
            ));

            count += 1;
        }

        if commits_str.is_empty() {
            commits_str = "No commits on this branch yet.".to_string();
        }

        Ok(commits_str)
    }

    pub fn view_context(&self) -> Result<String> {
        self.generate_context()
    }

    pub async fn tap_with_ai(&self, api_key: &str, progress_callback: impl Fn(&str)) -> Result<String> {
        progress_callback("Collecting branch commits...");
        let commits = self.get_branch_commits_detailed()?;

        progress_callback("Reading agent worklog...");
        let worklog = if self.context_file.exists() {
            fs::read_to_string(&self.context_file)?
        } else {
            String::new()
        };

        progress_callback("Preparing context for AI...");

        // Create the prompt for the LLM
        let llm_prompt = format!(
            r#"You are helping a developer create a comprehensive context prompt for an AI coding assistant.

            Based on the following project context, create a focused prompt that tells the AI assistant:
            1. The current task/objective
            2. What has been done so far (key accomplishments)
            3. What needs to be done next (specific action items)
            4. Any important decisions or constraints
            5. Relevant technical context

            Repository: {}
            Branch: {}

            RECENT COMMITS:
            {}

            AGENT WORKLOG:
            {}

            IMPORTANT: Return ONLY the prompt text that should be given to the AI assistant.
            Do not include any explanation, analysis, or commentary.
            Just return the prompt starting with "You are working on..." and include all critical context.
            No markdown code blocks, just plain text."#,
            self.get_repo_name()?,
            self.branch,
            commits,
            if worklog.len() > 5000 {
                format!("...(truncated)\n{}", &worklog[worklog.len() - 5000..])
            } else {
                worklog
            }
        );

        // Call the LLM
        use crate::llm::LLMClient;
        use crate::config::Config;

        let config = Config::load()?;
        let api_key = config.openrouter_api_key
            .unwrap_or_else(|| api_key.to_string());

        let llm = LLMClient::new(
            api_key,
            "anthropic/claude-3.5-sonnet".to_string(),
            "openai/gpt-4-turbo".to_string(),
        );

        let enhanced_prompt = llm.analyze_codebase(&llm_prompt, "Generate comprehensive context prompt").await?;

        Ok(enhanced_prompt)
    }

    fn get_branch_commits_detailed(&self) -> Result<String> {
        let repo = Repository::open(&self.repo_path)?;

        // Get more detailed commit info for AI
        let head = repo.head()?.target()
            .ok_or_else(|| anyhow!("HEAD has no target"))?;

        let trunk = if repo.find_reference("refs/remotes/origin/main").is_ok() {
            "origin/main"
        } else if repo.find_reference("refs/remotes/origin/master").is_ok() {
            "origin/master"
        } else if repo.find_reference("refs/heads/main").is_ok() {
            "main"
        } else {
            "master"
        };

        let trunk_ref = repo.revparse_single(trunk).ok();
        let merge_base = if let Some(trunk_ref) = trunk_ref {
            repo.merge_base(head, trunk_ref.id()).ok()
        } else {
            None
        };

        let mut revwalk = repo.revwalk()?;
        revwalk.push_head()?;
        if let Some(merge_base) = merge_base {
            revwalk.hide(merge_base)?;
        }
        revwalk.set_sorting(git2::Sort::TIME)?;

        let mut commits_str = String::new();
        let mut count = 0;

        for oid in revwalk {
            if count >= 20 {  // Get more commits for AI
                break;
            }

            let oid = oid?;
            let commit = repo.find_commit(oid)?;
            let time = DateTime::<Utc>::from_timestamp(commit.time().seconds(), 0)
                .unwrap_or_else(Utc::now);

            commits_str.push_str(&format!(
                "{} | {} | {}\n",
                &oid.to_string()[..8],
                time.format("%Y-%m-%d"),
                commit.summary().unwrap_or("No message")
            ));

            count += 1;
        }

        if commits_str.is_empty() {
            commits_str = "No commits on this branch yet.".to_string();
        }

        Ok(commits_str)
    }

    pub fn copy_to_clipboard(content: &str) -> Result<()> {
        let mut clipboard = ClipboardContext::new()
            .map_err(|e| anyhow!("Failed to access clipboard: {}", e))?;

        clipboard.set_contents(content.to_string())
            .map_err(|e| anyhow!("Failed to copy to clipboard: {}", e))?;

        Ok(())
    }

    /// Setup AI tools integration
    pub fn setup_tools(&self, tool_name: Option<&str>) -> Result<String> {
        let hooks_manager = HooksManager::new(self.context_file.clone(), self.branch.clone())?;
        let mut output = Vec::new();

        output.push(format!("🔧 Setting up AI tools for branch: {}", self.branch));

        if let Some(name) = tool_name {
            // Setup specific tool
            let tool = match name.to_lowercase().as_str() {
                "cursor" => AITool::Cursor,
                "claude" | "claude-code" | "claudecode" => AITool::ClaudeCode,
                "codex" | "codex-cli" => AITool::Codex,
                _ => return Err(anyhow!("Unknown tool: {}. Valid options: cursor, claude, codex", name)),
            };

            if tool.is_installed() {
                match hooks_manager.setup_tool(&tool) {
                    Ok(msg) => output.push(format!("✅ {}", msg)),
                    Err(e) => output.push(format!("❌ Failed to setup {}: {}", tool.name(), e)),
                }
            } else {
                output.push(format!("⚠️  {} is not installed", tool.name()));
            }
        } else {
            // Setup all detected tools
            output.push("\nDetecting installed AI tools...".to_string());
            let detected = hooks_manager.detect_tools();

            if detected.is_empty() {
                output.push("⚠️  No AI tools detected. Install Cursor, Claude Code, or Codex CLI first.".to_string());
            } else {
                output.push(format!("Found {} tool(s):", detected.len()));
                for tool in &detected {
                    output.push(format!("  • {}", tool.name()));
                }

                output.push("\nConfiguring tools...".to_string());
                let results = hooks_manager.setup_all_tools()?;
                for result in results {
                    output.push(format!("  {}", result));
                }
            }
        }

        output.push("\n✨ Setup complete! Run 'keg init' to start using KEG with your AI tools.".to_string());

        Ok(output.join("\n"))
    }
}