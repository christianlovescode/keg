use anyhow::{Result, Context};
use std::path::{Path, PathBuf};
use std::fs;
use std::io::{Write, BufWriter};
use crate::llm::LLMClient;

pub const DEFAULT_CONTEXT_FILE: &str = ".keg/context.txt";

pub struct ContextLedger {
    path: PathBuf,
}

impl ContextLedger {
    pub fn new(path: Option<PathBuf>) -> Self {
        Self {
            path: path.unwrap_or_else(|| PathBuf::from(DEFAULT_CONTEXT_FILE))
        }
    }

    /// Read the raw context file
    pub fn read_raw(&self) -> Result<String> {
        if !self.path.exists() {
            return Ok(String::new());
        }

        fs::read_to_string(&self.path)
            .context("Failed to read context file")
    }

    /// Append text to the context file
    pub fn append(&self, content: &str) -> Result<()> {
        // Create parent directory if needed
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }

        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .context("Failed to open context file for appending")?;

        writeln!(file, "\n---\n{}\n---", content)?;
        file.flush()?;

        Ok(())
    }

    /// Use AI to extract structured items from the context
    pub async fn extract_items(&self, llm_client: &LLMClient, current_branch: &str, limit: usize) -> Result<ContextItems> {
        let content = self.read_raw()?;

        if content.is_empty() {
            return Ok(ContextItems::default());
        }

        // Use AI to parse the context intelligently
        let prompt = format!(
            "Analyze this context log from AI assistants and extract action items. \
            Current branch: {}\n\
            Extract up to {} items total, categorizing them as:\n\
            - TODOs: Action items that need to be done\n\
            - Decisions: Architectural or design decisions made\n\
            - Bugs: Known issues or bugs identified\n\
            - Notes: General observations or important information\n\n\
            For each item, include:\n\
            1. The text/description\n\
            2. Related files if mentioned\n\
            3. Approximate timestamp or order if available\n\n\
            Context log:\n{}\n\n\
            Return as JSON with structure: \
            {{\"todos\": [{{\"text\": \"...\", \"files\": [\"...\"]}}], \
            \"decisions\": [...], \"bugs\": [...], \"notes\": [...]}}",
            current_branch,
            limit,
            if content.len() > 10000 {
                &content[content.len() - 10000..]
            } else {
                &content
            }
        );

        let response = llm_client.analyze_codebase(&prompt, "extract context items").await?;

        // Parse the AI response
        match serde_json::from_str::<ContextItems>(&response) {
            Ok(items) => Ok(items),
            Err(_) => {
                // If JSON parsing fails, try to extract items manually
                Ok(self.fallback_extract(&content, limit))
            }
        }
    }

    /// Simple fallback extraction without AI
    fn fallback_extract(&self, content: &str, limit: usize) -> ContextItems {
        let mut items = ContextItems::default();
        let lines: Vec<&str> = content.lines().collect();

        for line in lines.iter().take(limit * 4) {
            let lower = line.to_lowercase();

            if lower.contains("todo") || lower.contains("task") || lower.contains("implement") {
                items.todos.push(ContextItem {
                    text: line.trim().to_string(),
                    files: Vec::new(),
                });
            } else if lower.contains("decision") || lower.contains("decided") || lower.contains("architecture") {
                items.decisions.push(ContextItem {
                    text: line.trim().to_string(),
                    files: Vec::new(),
                });
            } else if lower.contains("bug") || lower.contains("issue") || lower.contains("error") || lower.contains("fix") {
                items.bugs.push(ContextItem {
                    text: line.trim().to_string(),
                    files: Vec::new(),
                });
            }

            if items.total_count() >= limit {
                break;
            }
        }

        items
    }

    /// Display recent entries (for tail command)
    pub fn tail(&self, n: usize) -> Result<()> {
        let content = self.read_raw()?;

        if content.is_empty() {
            println!("No context entries found.");
            return Ok(());
        }

        let lines: Vec<&str> = content.lines().collect();
        let start = if lines.len() > n { lines.len() - n } else { 0 };

        println!("=== Recent Context Entries ===\n");
        for line in &lines[start..] {
            println!("{}", line);
        }

        Ok(())
    }

    /// Clean up the context file (remove old entries)
    pub fn vacuum(&self, keep_recent: usize) -> Result<()> {
        let content = self.read_raw()?;

        if content.is_empty() {
            println!("Context file is already empty.");
            return Ok(());
        }

        let sections: Vec<&str> = content.split("\n---\n").collect();
        let sections_count = sections.len();

        let kept = if sections_count > keep_recent {
            let start = sections_count - keep_recent;
            sections[start..].join("\n---\n")
        } else {
            content.clone()
        };

        fs::write(&self.path, kept)?;

        println!("✅ Vacuum complete. Kept {} most recent sections.",
            sections_count.min(keep_recent));

        Ok(())
    }
}

#[derive(Debug, Default, serde::Deserialize, serde::Serialize)]
pub struct ContextItems {
    #[serde(default)]
    pub todos: Vec<ContextItem>,
    #[serde(default)]
    pub decisions: Vec<ContextItem>,
    #[serde(default)]
    pub bugs: Vec<ContextItem>,
    #[serde(default)]
    pub notes: Vec<ContextItem>,
}

impl ContextItems {
    pub fn total_count(&self) -> usize {
        self.todos.len() + self.decisions.len() + self.bugs.len() + self.notes.len()
    }

    pub fn format_for_checkpoint(&self) -> String {
        let mut output = String::new();

        if !self.todos.is_empty() {
            output.push_str("### TODOs:\n");
            for item in &self.todos {
                output.push_str(&format!("- {}", item.text));
                if !item.files.is_empty() {
                    output.push_str(&format!(" [{}]", item.files.join(", ")));
                }
                output.push('\n');
            }
            output.push('\n');
        }

        if !self.decisions.is_empty() {
            output.push_str("### Decisions:\n");
            for item in &self.decisions {
                output.push_str(&format!("- {}\n", item.text));
            }
            output.push('\n');
        }

        if !self.bugs.is_empty() {
            output.push_str("### Bugs:\n");
            for item in &self.bugs {
                output.push_str(&format!("- {}\n", item.text));
            }
            output.push('\n');
        }

        if !self.notes.is_empty() {
            output.push_str("### Notes:\n");
            for item in &self.notes {
                output.push_str(&format!("- {}\n", item.text));
            }
            output.push('\n');
        }

        output
    }
}

#[derive(Debug, serde::Deserialize, serde::Serialize)]
pub struct ContextItem {
    pub text: String,
    #[serde(default)]
    pub files: Vec<String>,
}

/// Simple helper for the tail command
pub fn tail_context(path: Option<String>, n: usize) -> Result<()> {
    let ledger = ContextLedger::new(path.map(PathBuf::from));
    ledger.tail(n)
}

/// Simple helper for the vacuum command
pub fn vacuum_context(path: Option<String>, keep_recent: usize) -> Result<()> {
    let ledger = ContextLedger::new(path.map(PathBuf::from));
    ledger.vacuum(keep_recent)
}