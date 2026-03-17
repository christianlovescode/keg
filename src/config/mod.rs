use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub openrouter_api_key: Option<String>,
    pub default_model: String,
    pub fallback_model: String,
    #[serde(default)]
    pub trunk: Option<String>,
    #[serde(default = "default_ledger_max_scan_bytes")]
    pub ledger_max_scan_bytes: usize,
    #[serde(default)]
    pub ledger_path: Option<String>,
    #[serde(default = "default_true")]
    pub ledger_wildcard_empty_branch: bool,
}

fn default_ledger_max_scan_bytes() -> usize {
    2_097_152 // 2MB
}

fn default_true() -> bool {
    true
}

impl Default for Config {
    fn default() -> Self {
        Config {
            openrouter_api_key: None,
            default_model: "x-ai/grok-code-fast-1".to_string(),
            fallback_model: "anthropic/claude-sonnet-4".to_string(),
            trunk: None,
            ledger_max_scan_bytes: default_ledger_max_scan_bytes(),
            ledger_path: None,
            ledger_wildcard_empty_branch: true,
        }
    }
}

impl Config {
    pub fn load() -> Result<Self> {
        // Load global config
        let config_path = Self::get_config_path()?;
        let mut config = if config_path.exists() {
            let config_str = std::fs::read_to_string(&config_path)?;
            toml::from_str(&config_str)?
        } else {
            Config::default()
        };

        // Override with repo-local config if it exists
        let repo_config_path = PathBuf::from(".keg/config.toml");
        if repo_config_path.exists() {
            let repo_config_str = std::fs::read_to_string(&repo_config_path)?;
            let repo_config: toml::Value = toml::from_str(&repo_config_str)?;

            // Merge repo config into global config (repo takes precedence)
            if let toml::Value::Table(table) = repo_config {
                for (key, value) in table {
                    match key.as_str() {
                        "trunk" => {
                            if let toml::Value::String(s) = value {
                                config.trunk = Some(s);
                            }
                        }
                        "ledger_max_scan_bytes" => {
                            if let toml::Value::Integer(i) = value {
                                config.ledger_max_scan_bytes = i as usize;
                            }
                        }
                        "ledger_path" => {
                            if let toml::Value::String(s) = value {
                                config.ledger_path = Some(s);
                            }
                        }
                        "ledger_wildcard_empty_branch" => {
                            if let toml::Value::Boolean(b) = value {
                                config.ledger_wildcard_empty_branch = b;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }

        Ok(config)
    }

    pub fn save(&self) -> Result<()> {
        let config_path = Self::get_config_path()?;
        if let Some(parent) = config_path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let config_str = toml::to_string_pretty(self)?;
        std::fs::write(config_path, config_str)?;
        Ok(())
    }

    fn get_config_path() -> Result<PathBuf> {
        let home_dir = dirs::home_dir()
            .ok_or_else(|| anyhow::anyhow!("Could not determine home directory"))?;
        Ok(home_dir.join(".keg").join("config.toml"))
    }

    pub fn ensure_api_key(&mut self) -> Result<String> {
        if let Some(ref key) = self.openrouter_api_key {
            Ok(key.clone())
        } else {
            println!("🔐 Keg needs your OpenRouter API key to generate prompts.");
            println!("📝 Get one at: https://openrouter.ai/keys");
            print!("🔑 Enter your API key: ");

            use std::io::{self, Write};
            io::stdout().flush()?;

            let mut input = String::new();
            io::stdin().read_line(&mut input)?;
            let api_key = input.trim().to_string();

            if api_key.is_empty() {
                anyhow::bail!("API key is required to continue");
            }

            self.openrouter_api_key = Some(api_key.clone());
            self.save()?;

            println!("✅ API key saved to ~/.keg/config.toml");
            Ok(api_key)
        }
    }
}