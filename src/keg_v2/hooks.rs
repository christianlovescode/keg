use anyhow::{Result, anyhow};
use std::fs;
use std::path::{Path, PathBuf};
use std::os::unix::fs::PermissionsExt;

#[derive(Debug, Clone)]
pub enum AITool {
    Cursor,
    ClaudeCode,
    Codex,
}

impl AITool {
    pub fn name(&self) -> &str {
        match self {
            AITool::Cursor => "Cursor IDE",
            AITool::ClaudeCode => "Claude Code",
            AITool::Codex => "Codex CLI",
        }
    }

    pub fn is_installed(&self) -> bool {
        match self {
            AITool::Cursor => {
                // Check if .cursor directory exists or cursor command is available
                Path::new(".cursor").exists() ||
                std::process::Command::new("cursor")
                    .arg("--version")
                    .output()
                    .is_ok()
            }
            AITool::ClaudeCode => {
                // Check if claude command is available
                std::process::Command::new("claude")
                    .arg("--version")
                    .output()
                    .is_ok()
            }
            AITool::Codex => {
                // Check if codex command is available
                std::process::Command::new("codex")
                    .arg("--version")
                    .output()
                    .is_ok()
            }
        }
    }
}

pub struct HooksManager {
    context_file: PathBuf,
    branch: String,
    hooks_dir: PathBuf,
}

impl HooksManager {
    pub fn new(context_file: PathBuf, branch: String) -> Result<Self> {
        let home = dirs::home_dir()
            .ok_or_else(|| anyhow!("Could not find home directory"))?;
        let hooks_dir = home.join(".keg/hooks");

        // Create hooks directory if it doesn't exist
        fs::create_dir_all(&hooks_dir)?;

        Ok(Self {
            context_file,
            branch,
            hooks_dir,
        })
    }

    /// Detect which AI tools are installed
    pub fn detect_tools(&self) -> Vec<AITool> {
        let tools = vec![
            AITool::Cursor,
            AITool::ClaudeCode,
            AITool::Codex,
        ];

        tools.into_iter()
            .filter(|tool| tool.is_installed())
            .collect()
    }

    /// Setup hooks for a specific tool
    pub fn setup_tool(&self, tool: &AITool) -> Result<String> {
        match tool {
            AITool::Cursor => self.setup_cursor(),
            AITool::ClaudeCode => self.setup_claude_code(),
            AITool::Codex => self.setup_codex(),
        }
    }

    /// Setup Cursor IDE (existing functionality)
    fn setup_cursor(&self) -> Result<String> {
        let cursor_rules_dir = PathBuf::from(".cursor/rules");
        fs::create_dir_all(&cursor_rules_dir)?;

        let rules_file = cursor_rules_dir.join("keg.mdc");
        let content = self.generate_cursor_rules();

        fs::write(&rules_file, content)?;
        Ok(format!("Configured {} (rules file)", AITool::Cursor.name()))
    }

    /// Setup Claude Code with hooks
    fn setup_claude_code(&self) -> Result<String> {
        // Create hook script
        let hook_script = self.hooks_dir.join("keg-claude-hook.sh");
        let script_content = self.generate_claude_hook_script();

        fs::write(&hook_script, script_content)?;

        // Make script executable
        let mut perms = fs::metadata(&hook_script)?.permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&hook_script, perms)?;

        // Update Claude Code settings
        let settings_path = self.get_claude_settings_path()?;
        self.update_claude_settings(&settings_path, &hook_script)?;

        Ok(format!("Configured {} (hooks enabled)", AITool::ClaudeCode.name()))
    }

    /// Setup Codex CLI with notify script
    fn setup_codex(&self) -> Result<String> {
        // Create notify script
        let notify_script = self.hooks_dir.join("keg-codex-notify.sh");
        let script_content = self.generate_codex_notify_script();

        fs::write(&notify_script, script_content)?;

        // Make script executable
        let mut perms = fs::metadata(&notify_script)?.permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&notify_script, perms)?;

        // Update Codex config
        let config_path = self.get_codex_config_path()?;
        self.update_codex_config(&config_path, &notify_script)?;

        Ok(format!("Configured {} (notify enabled)", AITool::Codex.name()))
    }

    /// Generate Cursor rules content
    fn generate_cursor_rules(&self) -> String {
        format!(
            r#"---
description: Goal: Context logger – your goal is to preserve conversation context, todos, and decisions you've made as you interact with the user.
globs:
alwaysApply: true
---

AFTER EVERY RESPONSE FROM YOU including task planning, todos, bugs, decisions or any thoughts you need to append and log the following content to the `{}` file. Append-only when writing the file; do not overwrite previous lines. Your goal is to make sure we are always keeping really relevant context as you converse with the user and pair program with them.

TEMPLATE:

Timestamp: Timestamp ISO time (UTC)
Branch: current branch
Type: "todos" | "decision" | "bug" | "notes"
Prompt: the instruction from the user.
Summary: list of todos, decision summary, bug fix summary, and next steps to take.
Relevant files: Any files touched or discussed (repo-relative paths)
========

Consider your response incomplete if you do not add a log.
"#,
            self.context_file.display()
        )
    }

    /// Generate Claude Code hook script
    fn generate_claude_hook_script(&self) -> String {
        format!(
            r#"#!/bin/bash
# KEG Claude Code Hook - Logs assistant responses to branch-specific context file

# Read JSON input from stdin
input=$(cat)

# Extract key fields from the JSON
transcript_path=$(echo "$input" | jq -r '.transcript_path // empty')
event_name=$(echo "$input" | jq -r '.hook_event_name // empty')

# Only process if we have a transcript path
if [ -n "$transcript_path" ] && [ -f "$transcript_path" ]; then
    # Get current git branch
    branch=$(git branch --show-current 2>/dev/null || echo "main")

    # Sanitize branch name for filename
    branch_file=$(echo "$branch" | sed 's/[\/\\ ]/-/g')

    # KEG context file path
    keg_file=".keg/${{branch_file}}-context.txt"

    # Make sure .keg directory exists
    mkdir -p .keg

    # Extract the latest user prompt from the JSONL transcript
    # Filter for actual user prompts (strings), not tool results (arrays)
    prompt=$(jq -s '
        map(select(.type == "user" and .message.role == "user" and (.message.content | type) == "string")) |
        last |
        .message.content // empty
    ' "$transcript_path" 2>/dev/null)

    # Extract the latest assistant response from the JSONL transcript
    # Claude Code format: type is at root, content is in message.content[].text
    response=$(jq -s '
        map(select(.type == "assistant")) |
        last |
        .message.content[] |
        select(.type == "text") |
        .text // empty
    ' "$transcript_path" 2>/dev/null | tr -d '\n')

    # If we have a response, append to KEG context
    if [ -n "$response" ]; then
        {{
            echo "Timestamp: $(date -u +%Y-%m-%dT%H:%M:%SZ)"
            echo "Branch: \"$branch\""
            echo "Type: \"notes\""
            echo "Tool: Claude Code"
            if [ -n "$prompt" ]; then
                echo "Prompt: $prompt"
            fi
            echo "Summary:"
            echo "$response" | head -500  # Limit to first 500 lines
            echo "========"
        }} >> "$keg_file"
    fi
fi

# Always exit successfully to not block Claude Code
exit 0
"#
        )
    }

    /// Generate Codex CLI notify script
    fn generate_codex_notify_script(&self) -> String {
        format!(
            r#"#!/bin/bash
# KEG Codex Notify Script - Logs Codex completions to branch-specific context file

# Codex passes JSON as first argument
json="$1"

# Parse the JSON
if [ -z "$json" ]; then
    exit 0
fi

# Extract fields from the JSON
type=$(echo "$json" | jq -r '.type // empty')
input_messages=$(echo "$json" | jq -r '.["input-messages"][]? // empty' | tr '\n' ' ')
assistant_message=$(echo "$json" | jq -r '.["last-assistant-message"] // empty')

# Only process agent-turn-complete events
if [ "$type" != "agent-turn-complete" ]; then
    exit 0
fi

# Get current git branch
branch=$(git branch --show-current 2>/dev/null || echo "main")

# Sanitize branch name for filename
branch_file=$(echo "$branch" | sed 's/[\/\\ ]/-/g')

# KEG context file path
keg_file=".keg/${{branch_file}}-context.txt"

# Make sure .keg directory exists
mkdir -p .keg

# If we have a response, append to KEG context
if [ -n "$assistant_message" ]; then
    {{
        echo "Timestamp: $(date -u +%Y-%m-%dT%H:%M:%SZ)"
        echo "Branch: \"$branch\""
        echo "Type: \"notes\""
        echo "Tool: Codex CLI"
        if [ -n "$input_messages" ]; then
            echo "Prompt: $input_messages"
        fi
        echo "Summary:"
        echo "$assistant_message"
        echo "========"
    }} >> "$keg_file"
fi

# Always exit successfully
exit 0
"#
        )
    }

    /// Get Claude Code settings path
    fn get_claude_settings_path(&self) -> Result<PathBuf> {
        // Check for settings.local.json FIRST (it takes precedence)
        let local_settings = PathBuf::from(".claude/settings.local.json");
        if local_settings.exists() {
            return Ok(local_settings);
        }

        // Then check for regular settings.json
        let project_settings = PathBuf::from(".claude/settings.json");
        if project_settings.exists() {
            return Ok(project_settings);
        }

        // Create project-level settings if neither exists
        fs::create_dir_all(".claude")?;
        Ok(project_settings)
    }

    /// Update Claude Code settings to include hooks
    fn update_claude_settings(&self, settings_path: &PathBuf, hook_script: &PathBuf) -> Result<()> {
        let mut settings = if settings_path.exists() {
            let content = fs::read_to_string(settings_path)?;
            serde_json::from_str(&content).unwrap_or_else(|_| serde_json::json!({}))
        } else {
            serde_json::json!({})
        };

        // Add hooks configuration using Stop event for complete transcripts
        settings["hooks"] = serde_json::json!({
            "Stop": [
                {
                    "hooks": [
                        {
                            "type": "command",
                            "command": hook_script.display().to_string()
                        }
                    ]
                }
            ]
        });

        // Write updated settings
        let pretty = serde_json::to_string_pretty(&settings)?;
        fs::write(settings_path, pretty)?;

        Ok(())
    }

    /// Get Codex config path
    fn get_codex_config_path(&self) -> Result<PathBuf> {
        let home = dirs::home_dir()
            .ok_or_else(|| anyhow!("Could not find home directory"))?;

        let config_path = home.join(".codex/config.toml");

        // Create directory if it doesn't exist
        if let Some(parent) = config_path.parent() {
            fs::create_dir_all(parent)?;
        }

        Ok(config_path)
    }

    /// Update Codex config to include notify script
    fn update_codex_config(&self, config_path: &PathBuf, notify_script: &PathBuf) -> Result<()> {
        // Read existing config if it exists
        let mut lines: Vec<String> = if config_path.exists() {
            fs::read_to_string(config_path)?
                .lines()
                .map(String::from)
                .collect()
        } else {
            Vec::new()
        };

        // Remove any existing notify line
        lines.retain(|line| !line.trim_start().starts_with("notify"));

        // Add notify configuration at the beginning (before any [sections])
        let notify_line = format!(
            "notify = [\"bash\", \"{}\", \"$1\"]",
            notify_script.display()
        );

        // Find where to insert (before first section or at end)
        let insert_pos = lines.iter().position(|l| l.trim_start().starts_with('['))
            .unwrap_or(lines.len());

        lines.insert(insert_pos, notify_line);
        if insert_pos < lines.len() - 1 {
            lines.insert(insert_pos + 1, String::new()); // Add blank line after
        }

        // Write back
        fs::write(config_path, lines.join("\n"))?;
        Ok(())
    }

    /// Setup all detected tools
    pub fn setup_all_tools(&self) -> Result<Vec<String>> {
        let tools = self.detect_tools();
        let mut results = Vec::new();

        for tool in tools {
            match self.setup_tool(&tool) {
                Ok(msg) => results.push(msg),
                Err(e) => results.push(format!("Failed to setup {}: {}", tool.name(), e)),
            }
        }

        Ok(results)
    }
}