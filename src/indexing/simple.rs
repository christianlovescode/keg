use anyhow::Result;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use walkdir::WalkDir;
use rayon::prelude::*;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimpleCodebaseIndex {
    pub files: Vec<SimpleFileInfo>,
    pub languages: HashMap<String, usize>,
    pub total_lines: usize,
    pub config_files: Vec<ConfigFile>,
    pub docs: Vec<DocFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimpleFileInfo {
    pub path: PathBuf,
    pub language: String,
    pub lines: usize,
    pub functions: Vec<String>,
    pub classes: Vec<String>,
    pub imports: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigFile {
    pub path: PathBuf,
    pub file_type: String,
    pub dependencies: Vec<String>,
    pub ecosystem: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocFile {
    pub path: PathBuf,
    pub content: String,
    pub file_type: String,
}

pub struct SimpleIndexer {
    pub deep_mode: bool,
}

// Compile regexes once and reuse them - HUGE performance gain
static RUST_FN_REGEX: OnceLock<Regex> = OnceLock::new();
static JS_FUNCTION_REGEX: OnceLock<Regex> = OnceLock::new();
static JS_ARROW_REGEX: OnceLock<Regex> = OnceLock::new();
static PYTHON_DEF_REGEX: OnceLock<Regex> = OnceLock::new();
static RUST_STRUCT_REGEX: OnceLock<Regex> = OnceLock::new();
static RUST_ENUM_REGEX: OnceLock<Regex> = OnceLock::new();
static JS_CLASS_REGEX: OnceLock<Regex> = OnceLock::new();
static PYTHON_CLASS_REGEX: OnceLock<Regex> = OnceLock::new();

impl SimpleIndexer {
    pub fn new(deep_mode: bool) -> Self {
        SimpleIndexer { deep_mode }
    }

    pub fn index_codebase<P: AsRef<Path>>(&self, repo_path: P) -> Result<SimpleCodebaseIndex> {
        let repo_path = repo_path.as_ref();
        println!("🔍 Simple indexing codebase at {}...", repo_path.display());

        let files = self.discover_files(repo_path)?;
        let total_files = files.len();
        println!("📁 Found {} files to analyze", total_files);

        if total_files > 1000 {
            println!("⚡ Processing large codebase, this may take a moment...");
        }

        // Use parallel processing with rayon for huge speedup
        let indexed_files: Vec<SimpleFileInfo> = if total_files > 50 {
            println!("  ⚡ Using parallel processing ({} CPU cores)...", rayon::current_num_threads());
            files.par_iter()
                .filter_map(|path| self.index_file(path).ok())
                .collect()
        } else {
            files.iter()
                .filter_map(|path| self.index_file(path).ok())
                .collect()
        };

        println!("  ✅ Indexed {} files successfully", indexed_files.len());

        let languages = self.calculate_language_stats(&indexed_files);
        let total_lines = indexed_files.iter().map(|f| f.lines).sum();

        let config_files = self.find_config_files(repo_path)?;
        let docs = self.find_documentation(repo_path)?;

        println!("✅ Indexed {} files ({} LOC) across {} languages",
                 indexed_files.len(), total_lines, languages.len());

        Ok(SimpleCodebaseIndex {
            files: indexed_files,
            languages,
            total_lines,
            config_files,
            docs,
        })
    }

    fn discover_files<P: AsRef<Path>>(&self, repo_path: P) -> Result<Vec<PathBuf>> {
        let mut files = Vec::new();
        let supported_extensions = self.get_supported_extensions();
        let mut scanned = 0;

        print!("  Scanning directory structure...");
        use std::io::{self, Write};
        io::stdout().flush().ok();

        let walker = WalkDir::new(repo_path)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                // Skip hidden directories and common build/dependency folders
                let name = e.file_name().to_string_lossy();
                !name.starts_with('.') &&
                name != "target" &&
                name != "node_modules" &&
                name != "venv" &&
                name != "__pycache__" &&
                name != "dist" &&
                name != "build" &&
                name != "vendor"
            });

        for entry in walker.filter_map(|e| e.ok()) {
            if entry.file_type().is_file() {
                if let Some(ext) = entry.path().extension().and_then(|s| s.to_str()) {
                    if supported_extensions.contains(ext) {
                        // Skip very large files (> 1MB)
                        if let Ok(metadata) = entry.metadata() {
                            if metadata.len() < 1_000_000 {
                                files.push(entry.into_path());
                            }
                        }
                    }
                }
            }
            scanned += 1;
            if scanned % 1000 == 0 {
                print!("\r  Scanning directory structure... {} items scanned", scanned);
                io::stdout().flush().ok();
            }
        }

        println!("\r  ✅ Directory scan complete                          ");
        Ok(files)
    }

    fn get_supported_extensions(&self) -> HashSet<&'static str> {
        [
            "rs", "js", "ts", "tsx", "py", "go", "java", "c", "cpp", "cs",
            "rb", "php", "swift", "kt", "scala", "sh", "bash", "zsh",
            "html", "css", "scss", "sass", "vue", "svelte",
            "yml", "yaml", "toml", "json", "xml"
        ].into_iter().collect()
    }

    fn index_file(&self, file_path: &Path) -> Result<SimpleFileInfo> {
        // Skip binary files and very large files for performance
        let metadata = std::fs::metadata(file_path)?;
        if metadata.len() > 500_000 {  // Skip files larger than 500KB
            return Err(anyhow::anyhow!("File too large"));
        }

        let content = std::fs::read_to_string(file_path)?;
        let language = self.detect_language(file_path);
        let lines = content.lines().count();

        // Simple pattern matching for functions and classes
        let functions = self.extract_functions(&content, &language);
        let classes = self.extract_classes(&content, &language);
        let imports = self.extract_imports(&content, &language);

        Ok(SimpleFileInfo {
            path: file_path.to_path_buf(),
            language,
            lines,
            functions,
            classes,
            imports,
        })
    }

    fn detect_language(&self, file_path: &Path) -> String {
        if let Some(ext) = file_path.extension().and_then(|s| s.to_str()) {
            match ext {
                "rs" => "Rust".to_string(),
                "js" | "mjs" => "JavaScript".to_string(),
                "ts" => "TypeScript".to_string(),
                "tsx" => "TypeScript JSX".to_string(),
                "py" => "Python".to_string(),
                "go" => "Go".to_string(),
                "java" => "Java".to_string(),
                "c" | "h" => "C".to_string(),
                "cpp" | "cc" | "cxx" | "hpp" => "C++".to_string(),
                "cs" => "C#".to_string(),
                "rb" => "Ruby".to_string(),
                "php" => "PHP".to_string(),
                "swift" => "Swift".to_string(),
                "kt" => "Kotlin".to_string(),
                "scala" => "Scala".to_string(),
                "sh" | "bash" | "zsh" => "Shell".to_string(),
                _ => "Unknown".to_string(),
            }
        } else {
            "Unknown".to_string()
        }
    }

    fn extract_functions(&self, content: &str, language: &str) -> Vec<String> {
        let mut functions = Vec::new();

        match language {
            "Rust" => {
                let re = RUST_FN_REGEX.get_or_init(|| Regex::new(r"fn\s+(\w+)").unwrap());
                for captures in re.captures_iter(content) {
                    if let Some(name) = captures.get(1) {
                        functions.push(name.as_str().to_string());
                        if functions.len() >= 10 { break; }  // Limit for performance
                    }
                }
            }
            "JavaScript" | "TypeScript" | "TypeScript JSX" => {
                let func_re = JS_FUNCTION_REGEX.get_or_init(|| Regex::new(r"function\s+(\w+)").unwrap());
                let arrow_re = JS_ARROW_REGEX.get_or_init(|| Regex::new(r"const\s+(\w+)\s*=.*=>").unwrap());

                for captures in func_re.captures_iter(content) {
                    if let Some(name) = captures.get(1) {
                        functions.push(name.as_str().to_string());
                        if functions.len() >= 10 { break; }
                    }
                }
                if functions.len() < 10 {
                    for captures in arrow_re.captures_iter(content) {
                        if let Some(name) = captures.get(1) {
                            functions.push(name.as_str().to_string());
                            if functions.len() >= 10 { break; }
                        }
                    }
                }
            }
            "Python" => {
                let re = PYTHON_DEF_REGEX.get_or_init(|| Regex::new(r"def\s+(\w+)").unwrap());
                for captures in re.captures_iter(content) {
                    if let Some(name) = captures.get(1) {
                        functions.push(name.as_str().to_string());
                        if functions.len() >= 10 { break; }
                    }
                }
            }
            _ => {
                // Generic function detection for other languages
                for line in content.lines() {
                    if line.trim().starts_with("function ") ||
                       line.contains("def ") ||
                       line.contains("fn ") {
                        if let Some(word) = line.split_whitespace().nth(1) {
                            if let Some(name) = word.split('(').next() {
                                functions.push(name.to_string());
                            }
                        }
                    }
                }
            }
        }

        functions
    }

    fn extract_classes(&self, content: &str, language: &str) -> Vec<String> {
        let mut classes = Vec::new();

        match language {
            "Rust" => {
                let struct_re = RUST_STRUCT_REGEX.get_or_init(|| Regex::new(r"struct\s+(\w+)").unwrap());
                let enum_re = RUST_ENUM_REGEX.get_or_init(|| Regex::new(r"enum\s+(\w+)").unwrap());

                for captures in struct_re.captures_iter(content) {
                    if let Some(name) = captures.get(1) {
                        classes.push(name.as_str().to_string());
                        if classes.len() >= 10 { break; }
                    }
                }
                if classes.len() < 10 {
                    for captures in enum_re.captures_iter(content) {
                        if let Some(name) = captures.get(1) {
                            classes.push(name.as_str().to_string());
                            if classes.len() >= 10 { break; }
                        }
                    }
                }
            }
            "JavaScript" | "TypeScript" | "TypeScript JSX" => {
                let re = JS_CLASS_REGEX.get_or_init(|| Regex::new(r"class\s+(\w+)").unwrap());
                for captures in re.captures_iter(content) {
                    if let Some(name) = captures.get(1) {
                        classes.push(name.as_str().to_string());
                        if classes.len() >= 10 { break; }
                    }
                }
            }
            "Python" => {
                let re = PYTHON_CLASS_REGEX.get_or_init(|| Regex::new(r"class\s+(\w+)").unwrap());
                for captures in re.captures_iter(content) {
                    if let Some(name) = captures.get(1) {
                        classes.push(name.as_str().to_string());
                        if classes.len() >= 10 { break; }
                    }
                }
            }
            _ => {}
        }

        classes
    }

    fn extract_imports(&self, content: &str, language: &str) -> Vec<String> {
        let mut imports = Vec::new();

        match language {
            "Rust" => {
                for line in content.lines() {
                    if line.trim().starts_with("use ") {
                        imports.push(line.trim().to_string());
                    }
                }
            }
            "JavaScript" | "TypeScript" | "TypeScript JSX" => {
                for line in content.lines() {
                    if line.trim().starts_with("import ") || line.trim().starts_with("from ") {
                        imports.push(line.trim().to_string());
                    }
                }
            }
            "Python" => {
                for line in content.lines() {
                    if line.trim().starts_with("import ") || line.trim().starts_with("from ") {
                        imports.push(line.trim().to_string());
                    }
                }
            }
            _ => {}
        }

        imports
    }

    fn calculate_language_stats(&self, files: &[SimpleFileInfo]) -> HashMap<String, usize> {
        let mut stats = HashMap::new();

        for file in files {
            *stats.entry(file.language.clone()).or_insert(0) += file.lines;
        }

        stats
    }

    fn find_config_files<P: AsRef<Path>>(&self, repo_path: P) -> Result<Vec<ConfigFile>> {
        let mut config_files = Vec::new();
        let config_names = vec![
            "package.json", "Cargo.toml", "pom.xml", "requirements.txt",
            "go.mod", "composer.json", "Gemfile", "setup.py"
        ];

        for entry in WalkDir::new(repo_path).max_depth(3) {
            let entry = entry?;
            if let Some(file_name) = entry.file_name().to_str() {
                if config_names.contains(&file_name) {
                    if let Ok(content) = std::fs::read_to_string(entry.path()) {
                        config_files.push(self.parse_config_file(entry.path(), &content)?);
                    }
                }
            }
        }

        Ok(config_files)
    }

    fn parse_config_file(&self, path: &Path, content: &str) -> Result<ConfigFile> {
        let file_name = path.file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown");

        let (file_type, ecosystem) = match file_name {
            "package.json" => ("package.json", "Node.js"),
            "Cargo.toml" => ("Cargo.toml", "Rust"),
            "pom.xml" => ("pom.xml", "Java"),
            "requirements.txt" => ("requirements.txt", "Python"),
            "go.mod" => ("go.mod", "Go"),
            _ => ("unknown", "unknown"),
        };

        // Simple dependency extraction - would be more sophisticated for real parsing
        let dependencies = content.lines()
            .filter(|line| line.contains("\"") && line.contains(":"))
            .take(20) // Limit to avoid too much noise
            .map(|line| {
                line.split('"')
                    .nth(1)
                    .unwrap_or("unknown")
                    .to_string()
            })
            .collect();

        Ok(ConfigFile {
            path: path.to_path_buf(),
            file_type: file_type.to_string(),
            dependencies,
            ecosystem: ecosystem.to_string(),
        })
    }

    fn find_documentation<P: AsRef<Path>>(&self, repo_path: P) -> Result<Vec<DocFile>> {
        let mut docs = Vec::new();
        let doc_patterns = vec!["README", "CONTRIBUTING", "LICENSE", "CHANGELOG"];

        for entry in WalkDir::new(repo_path).max_depth(2) {
            let entry = entry?;
            if entry.file_type().is_file() {
                if let Some(file_name) = entry.file_name().to_str() {
                    let is_doc = doc_patterns.iter().any(|pattern| {
                        file_name.to_uppercase().starts_with(pattern)
                    }) || file_name.ends_with(".md");

                    if is_doc {
                        if let Ok(content) = std::fs::read_to_string(entry.path()) {
                            docs.push(DocFile {
                                path: entry.path().to_path_buf(),
                                content: content.chars().take(1000).collect(), // Limit content
                                file_type: file_name.split('.').last().unwrap_or("txt").to_string(),
                            });
                        }
                    }
                }
            }
        }

        Ok(docs)
    }
}