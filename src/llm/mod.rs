use anyhow::{anyhow, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Serialize)]
pub struct OpenRouterRequest {
    pub model: String,
    pub messages: Vec<Message>,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Message {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Deserialize)]
pub struct OpenRouterResponse {
    pub choices: Vec<Choice>,
    pub usage: Option<Usage>,
}

#[derive(Debug, Deserialize)]
pub struct Choice {
    pub message: Message,
    pub finish_reason: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Usage {
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub total_tokens: u32,
}

pub struct LLMClient {
    client: Client,
    api_key: String,
    default_model: String,
    fallback_model: String,
}

impl LLMClient {
    pub fn new(api_key: String, default_model: String, fallback_model: String) -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(120))
            .build()
            .expect("Failed to build HTTP client");

        LLMClient {
            client,
            api_key,
            default_model,
            fallback_model,
        }
    }

    pub async fn generate_summary(&self, prompt: &str, context: &str) -> Result<String> {
        let system_message = "You are an expert code analyst. Analyze the provided context thoroughly and provide detailed insights.";
        let user_message = format!("{}\n\nContext:\n{}", prompt, context);

        let messages = vec![
            Message {
                role: "system".to_string(),
                content: system_message.to_string(),
            },
            Message {
                role: "user".to_string(),
                content: user_message,
            },
        ];

        self.call_api(messages, Some(2000)).await
    }

    pub async fn analyze_git_history(&self, commits_data: &str, task: &str) -> Result<String> {
        let prompt = format!(
            "Analyze the entire commit history below, including diffs, authors, and intent. \
            Highlight patterns (e.g., frequent changes to specific modules), additions/removals, \
            and potential issues (e.g., high churn areas). \
            \n\nFor the task '{}', identify good contributors (top authors by commits or task relevance) \
            to consult for help, and highlight any related commits or patterns. \
            \n\nMax 300 words.\n\nCommit History:\n{}",
            task, commits_data
        );

        let messages = vec![
            Message {
                role: "system".to_string(),
                content: "You are a git history analyst specialized in identifying patterns, contributors, and code insights.".to_string(),
            },
            Message {
                role: "user".to_string(),
                content: prompt,
            },
        ];

        self.call_api(messages, Some(800)).await
    }

    pub async fn analyze_codebase(&self, codebase_data: &str, task: &str) -> Result<String> {
        let prompt = format!(
            "Describe the codebase architecture, patterns (e.g., MVC, async), conventions, \
            gotchas, and code snippets from the parsed files. Be more detailed than a human would write. \
            \n\nFor the task '{}', identify files/commits that are most related to this task. \
            Look for relevant functions, modules, or patterns that would help with this specific task.\
            \n\nCodebase Analysis:\n{}",
            task, codebase_data
        );

        let messages = vec![
            Message {
                role: "system".to_string(),
                content: "You are an expert software architect. Analyze codebases thoroughly, focusing on architecture, patterns, and practical insights for developers.".to_string(),
            },
            Message {
                role: "user".to_string(),
                content: prompt,
            },
        ];

        self.call_api(messages, Some(2000)).await
    }

    async fn call_api(&self, messages: Vec<Message>, max_tokens: Option<u32>) -> Result<String> {
        let request = OpenRouterRequest {
            model: self.default_model.clone(),
            messages,
            max_tokens,
            temperature: Some(0.7),
        };

        match self.make_request(&request).await {
            Ok(response) => Ok(response),
            Err(e) => {
                eprintln!("Primary model failed ({}), trying fallback...", e);

                let fallback_request = OpenRouterRequest {
                    model: self.fallback_model.clone(),
                    ..request
                };

                self.make_request(&fallback_request).await
            }
        }
    }

    async fn make_request(&self, request: &OpenRouterRequest) -> Result<String> {
        let response = self
            .client
            .post("https://openrouter.ai/api/v1/chat/completions")
            .header("Authorization", format!("Bearer {}", self.api_key))
            .header("Content-Type", "application/json")
            .header("HTTP-Referer", "https://keg.sh")
            .header("X-Title", "Keg - Context on Tap")
            .json(request)
            .send()
            .await?;

        if !response.status().is_success() {
            let error_text = response.text().await.unwrap_or_default();
            return Err(anyhow!("API request failed: {}", error_text));
        }

        let api_response: OpenRouterResponse = response.json().await?;

        if let Some(choice) = api_response.choices.first() {
            // if let Some(usage) = &api_response.usage {
            //     eprintln!("🔢 Tokens used: {} total ({} prompt + {} completion)",
            //              usage.total_tokens, usage.prompt_tokens, usage.completion_tokens);
            // }
            Ok(choice.message.content.clone())
        } else {
            Err(anyhow!("No response choices received from API"))
        }
    }

  
}