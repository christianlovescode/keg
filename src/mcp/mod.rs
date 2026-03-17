use anyhow::{Result, Context};
use serde::{Deserialize, Serialize};
use std::process::{Command, Stdio};
use std::io::{Write, BufRead, BufReader};
use chrono::{DateTime, Utc};

#[derive(Debug, Serialize, Deserialize)]
pub struct Conversation {
    pub id: String,
    pub title: Option<String>,
    pub summary: Option<String>,
    pub file_refs: Vec<String>,
    pub timestamp: Option<DateTime<Utc>>,
    pub relevance_score: Option<f32>,
    pub ai_summaries: Option<Vec<String>>,
}

#[derive(Debug, Serialize)]
struct McpRequest {
    jsonrpc: String,
    method: String,
    params: serde_json::Value,
    id: u32,
}

#[derive(Debug, Deserialize)]
struct McpResponse {
    jsonrpc: String,
    result: Option<serde_json::Value>,
    error: Option<McpError>,
    id: u32,
}

#[derive(Debug, Deserialize)]
struct McpError {
    code: i32,
    message: String,
}

pub struct McpClient {
    repo_root: String,
}

impl McpClient {
    pub fn new(repo_root: String) -> Self {
        Self { repo_root }
    }

    pub async fn fetch_conversations(&self, limit: usize) -> Result<Vec<Conversation>> {
        println!("🔍 Testing MCP connection to cursor-chat-history...");

        // Try to spawn the MCP server
        // The MCP server might need specific environment variables or arguments
        let mut child = Command::new("npx")
            .args(&["-y", "cursor-chat-history-mcp"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .current_dir(&self.repo_root)
            .spawn()
            .context("Failed to spawn cursor-chat-history-mcp. Is it installed?")?;

        let stdin = child.stdin.take().context("Failed to get stdin")?;
        let stdout = child.stdout.take().context("Failed to get stdout")?;
        let stderr = child.stderr.take().context("Failed to get stderr")?;

        // Collect stderr in a separate thread
        let stderr_handle = std::thread::spawn(move || {
            let reader = BufReader::new(stderr);
            let mut stderr_output = Vec::new();
            for line in reader.lines() {
                if let Ok(line) = line {
                    eprintln!("MCP stderr: {}", line);
                    stderr_output.push(line);
                }
            }
            stderr_output
        });

        // Create a reader for stdout
        let mut reader = BufReader::new(stdout);
        let mut stdin = stdin;

        // First, send an initialization request (MCP protocol)
        let init_request = McpRequest {
            jsonrpc: "2.0".to_string(),
            method: "initialize".to_string(),
            params: serde_json::json!({
                "protocolVersion": "0.1.0",
                "capabilities": {}
            }),
            id: 1,
        };

        println!("📤 Sending initialization...");
        let init_str = serde_json::to_string(&init_request)? + "\n";
        stdin.write_all(init_str.as_bytes())?;
        stdin.flush()?;

        // Wait for initialization response
        std::thread::sleep(std::time::Duration::from_millis(500));

        // Now send the actual list_conversations request
        let request = McpRequest {
            jsonrpc: "2.0".to_string(),
            method: "tools/list".to_string(),  // MCP uses tools/list to discover available tools
            params: serde_json::json!({}),
            id: 2,
        };

        println!("📤 Sending request: {}", serde_json::to_string_pretty(&request)?);

        let request_str = serde_json::to_string(&request)? + "\n";
        stdin.write_all(request_str.as_bytes())?;
        stdin.flush()?;

        // Wait a bit for the server to start and read any initial output
        std::thread::sleep(std::time::Duration::from_millis(1000));

        // Try to read any initial output from the server first
        println!("📖 Reading any initial server output...");
        let mut initial_output = String::new();
        let _ = reader.read_line(&mut initial_output);
        if !initial_output.trim().is_empty() {
            println!("Server initial output: {}", initial_output);
        }

        // Read response with timeout
        let mut response_line = String::new();

        // Use a timeout for reading
        let timeout = std::time::Duration::from_secs(5);
        let start = std::time::Instant::now();

        loop {
            if start.elapsed() > timeout {
                return Err(anyhow::anyhow!("Timeout waiting for MCP response"));
            }

            // Try to read a line
            match reader.read_line(&mut response_line) {
                Ok(0) => {
                    // EOF, wait a bit and retry
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    continue;
                }
                Ok(_) => {
                    if !response_line.trim().is_empty() {
                        break;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    // Not ready yet, wait and retry
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    continue;
                }
                Err(e) => return Err(anyhow::anyhow!("Error reading response: {}", e)),
            }
        }

        println!("📥 Raw response: {}", response_line);

        // If response is empty, try reading stdout directly
        if response_line.trim().is_empty() {
            println!("⚠️ Empty response from MCP server");
            return Ok(vec![]);
        }

        // Parse response
        let response: McpResponse = serde_json::from_str(&response_line)
            .context("Failed to parse MCP response")?;

        if let Some(error) = response.error {
            return Err(anyhow::anyhow!("MCP error: {} (code: {})", error.message, error.code));
        }

        if let Some(result) = response.result {
            println!("✅ Got result: {}", serde_json::to_string_pretty(&result)?);

            // Try to parse as conversations array
            if let Ok(conversations) = serde_json::from_value::<Vec<Conversation>>(result.clone()) {
                return Ok(conversations);
            }

            // Try to parse as object with conversations field
            if let Some(obj) = result.as_object() {
                if let Some(convos) = obj.get("conversations") {
                    if let Ok(conversations) = serde_json::from_value::<Vec<Conversation>>(convos.clone()) {
                        return Ok(conversations);
                    }
                }
            }

            println!("⚠️ Could not parse conversations from result");
        }

        // Kill the child process
        child.kill()?;

        Ok(vec![])
    }

    pub fn filter_by_branch_files(&self, conversations: Vec<Conversation>, branch_files: &[String]) -> Vec<Conversation> {
        println!("\n🎯 Filtering conversations for branch files: {:?}", branch_files.len());

        conversations.into_iter()
            .filter(|conv| {
                // Check if any file_refs match branch files
                let has_file_match = conv.file_refs.iter().any(|file_ref| {
                    branch_files.iter().any(|branch_file| {
                        file_ref.contains(branch_file) || branch_file.contains(file_ref)
                    })
                });

                if has_file_match {
                    println!("  ✓ Conversation '{}' matches branch files",
                             conv.title.as_ref().unwrap_or(&conv.id));
                }

                has_file_match
            })
            .collect()
    }
}

// Quick test function to call from checkpoint
pub async fn test_mcp_integration(repo_root: &str, branch_name: &str) -> Result<()> {
    println!("\n🧪 Testing MCP Integration for branch: {}", branch_name);
    println!("{}", "=".repeat(60));

    let client = McpClient::new(repo_root.to_string());

    // Fetch conversations
    let conversations = client.fetch_conversations(10).await?;

    println!("\n📊 Found {} total conversations", conversations.len());

    for (i, conv) in conversations.iter().enumerate() {
        println!("\n{}. Conversation: {}", i + 1, conv.title.as_ref().unwrap_or(&conv.id));
        println!("   Files: {:?}", conv.file_refs);
        if let Some(summary) = &conv.summary {
            println!("   Summary: {}", summary);
        }
        if let Some(score) = conv.relevance_score {
            println!("   Relevance: {:.2}", score);
        }
    }

    // TODO: Get branch files and filter
    // For now, just show what we got

    Ok(())
}