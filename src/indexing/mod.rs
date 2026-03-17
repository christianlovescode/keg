use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use tree_sitter::{Node, Parser};
use walkdir::WalkDir;

pub mod parsers;
pub mod simple;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodebaseIndex {
    pub files: Vec<FileInfo>,
    pub dependency_graph: Vec<FileDependency>,
    pub languages: HashMap<String, usize>,
    pub total_lines: usize,
    pub config_files: Vec<ConfigFile>,
    pub docs: Vec<DocFile>,
    pub architecture_summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileInfo {
    pub path: PathBuf,
    pub language: String,
    pub lines: usize,
    pub functions: Vec<FunctionInfo>,
    pub classes: Vec<ClassInfo>,
    pub imports: Vec<String>,
    pub exports: Vec<String>,
    pub comments: Vec<String>,
    pub anti_patterns: Vec<AntiPattern>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionInfo {
    pub name: String,
    pub signature: String,
    pub doc_string: Option<String>,
    pub line_start: usize,
    pub line_end: usize,
    pub is_async: bool,
    pub parameters: Vec<String>,
    pub return_type: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClassInfo {
    pub name: String,
    pub methods: Vec<FunctionInfo>,
    pub fields: Vec<String>,
    pub line_start: usize,
    pub line_end: usize,
    pub parent_class: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AntiPattern {
    pub pattern_type: String,
    pub description: String,
    pub line: usize,
    pub severity: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileDependency {
    pub from: PathBuf,
    pub to: PathBuf,
    pub dependency_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigFile {
    pub path: PathBuf,
    pub file_type: String,
    pub dependencies: Vec<String>,
    pub scripts: Vec<String>,
    pub ecosystem: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocFile {
    pub path: PathBuf,
    pub content: String,
    pub file_type: String,
}

pub struct CodebaseIndexer {
    pub deep_mode: bool,
    parsers: HashMap<String, Parser>,
    supported_extensions: HashSet<String>,
}

impl CodebaseIndexer {
    pub fn new(deep_mode: bool) -> Result<Self> {
        let mut indexer = CodebaseIndexer {
            deep_mode,
            parsers: HashMap::new(),
            supported_extensions: HashSet::new(),
        };

        indexer.init_parsers()?;
        Ok(indexer)
    }

    fn init_parsers(&mut self) -> Result<()> {
        let languages = vec![
            ("rust", tree_sitter_rust::LANGUAGE, vec!["rs"]),
            ("javascript", tree_sitter_javascript::LANGUAGE, vec!["js", "mjs"]),
            ("typescript", tree_sitter_typescript::LANGUAGE_TYPESCRIPT, vec!["ts"]),
            ("tsx", tree_sitter_typescript::LANGUAGE_TSX, vec!["tsx"]),
            ("python", tree_sitter_python::LANGUAGE, vec!["py", "pyx"]),
            ("go", tree_sitter_go::LANGUAGE, vec!["go"]),
            ("java", tree_sitter_java::LANGUAGE, vec!["java"]),
            ("c", tree_sitter_c::LANGUAGE, vec!["c", "h"]),
            ("cpp", tree_sitter_cpp::LANGUAGE, vec!["cpp", "cc", "cxx", "hpp", "hxx"]),
            ("csharp", tree_sitter_c_sharp::LANGUAGE, vec!["cs"]),
        ];

        for (lang_name, language_fn, extensions) in languages {
            let mut parser = Parser::new();
            parser.set_language(&language_fn.into())
                .map_err(|e| anyhow!("Failed to set language for {}: {}", lang_name, e))?;

            self.parsers.insert(lang_name.to_string(), parser);

            for ext in extensions {
                self.supported_extensions.insert(ext.to_string());
            }
        }

        Ok(())
    }

    pub fn index_codebase<P: AsRef<Path>>(&mut self, repo_path: P) -> Result<CodebaseIndex> {
        let repo_path = repo_path.as_ref();
        println!("🔍 Indexing codebase at {}...", repo_path.display());

        let files = self.discover_files(repo_path)?;
        println!("📁 Found {} files to analyze", files.len());

        let mut indexed_files = Vec::new();

        if self.deep_mode {
            for path in &files {
                if let Ok(file_info) = self.index_file(path) {
                    indexed_files.push(file_info);
                }
            }
        } else {
            for path in &files {
                if let Ok(file_info) = self.index_file(path) {
                    indexed_files.push(file_info);
                }
            }
        }

        let dependency_graph = self.build_dependency_graph(&indexed_files);
        let languages = self.calculate_language_stats(&indexed_files);
        let total_lines = indexed_files.iter().map(|f| f.lines).sum();

        let config_files = self.find_config_files(repo_path)?;
        let docs = self.find_documentation(repo_path)?;

        println!("✅ Indexed {} files ({} LOC) across {} languages",
                 indexed_files.len(), total_lines, languages.len());

        Ok(CodebaseIndex {
            files: indexed_files,
            dependency_graph,
            languages,
            total_lines,
            config_files,
            docs,
            architecture_summary: String::new(),
        })
    }

    fn discover_files<P: AsRef<Path>>(&self, repo_path: P) -> Result<Vec<PathBuf>> {
        let mut files = Vec::new();

        for entry in WalkDir::new(repo_path)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if entry.file_type().is_file() {
                if let Some(ext) = entry.path().extension().and_then(|s| s.to_str()) {
                    if self.supported_extensions.contains(ext) {
                        files.push(entry.into_path());
                    }
                }
            }
        }

        Ok(files)
    }

    fn index_file(&mut self, file_path: &Path) -> Result<FileInfo> {
        let content = std::fs::read_to_string(file_path)?;
        let language = self.detect_language(file_path)?;
        let lines = content.lines().count();

        let parser = self.parsers.get_mut(&language)
            .ok_or_else(|| anyhow!("No parser available for language: {}", language))?;

        let tree = parser.parse(&content, None)
            .ok_or_else(|| anyhow!("Failed to parse file: {}", file_path.display()))?;

        let root_node = tree.root_node();
        let mut file_info = FileInfo {
            path: file_path.to_path_buf(),
            language: language.clone(),
            lines,
            functions: Vec::new(),
            classes: Vec::new(),
            imports: Vec::new(),
            exports: Vec::new(),
            comments: Vec::new(),
            anti_patterns: Vec::new(),
        };

        self.extract_file_info(&mut file_info, root_node, &content, &language)?;
        self.detect_anti_patterns(&mut file_info, &content)?;

        Ok(file_info)
    }

    fn detect_language(&self, file_path: &Path) -> Result<String> {
        if let Some(ext) = file_path.extension().and_then(|s| s.to_str()) {
            match ext {
                "rs" => Ok("rust".to_string()),
                "js" | "mjs" => Ok("javascript".to_string()),
                "ts" => Ok("typescript".to_string()),
                "tsx" => Ok("tsx".to_string()),
                "py" | "pyx" => Ok("python".to_string()),
                "go" => Ok("go".to_string()),
                "java" => Ok("java".to_string()),
                "c" | "h" => Ok("c".to_string()),
                "cpp" | "cc" | "cxx" | "hpp" | "hxx" => Ok("cpp".to_string()),
                "cs" => Ok("csharp".to_string()),
                _ => Err(anyhow!("Unsupported file extension: {}", ext)),
            }
        } else {
            Err(anyhow!("No file extension found"))
        }
    }

    fn extract_file_info(&self, file_info: &mut FileInfo, node: Node, content: &str, language: &str) -> Result<()> {
        match language {
            "rust" => self.extract_rust_info(file_info, node, content),
            "javascript" | "typescript" | "tsx" => self.extract_js_ts_info(file_info, node, content),
            "python" => self.extract_python_info(file_info, node, content),
            "go" => self.extract_go_info(file_info, node, content),
            "java" => self.extract_java_info(file_info, node, content),
            "c" | "cpp" => self.extract_c_cpp_info(file_info, node, content),
            "csharp" => self.extract_csharp_info(file_info, node, content),
            _ => Ok(()),
        }
    }

    fn extract_rust_info(&self, file_info: &mut FileInfo, node: Node, content: &str) -> Result<()> {
        let mut cursor = node.walk();

        for child in node.children(&mut cursor) {
            match child.kind() {
                "function_item" => {
                    if let Some(func) = self.parse_rust_function(child, content) {
                        file_info.functions.push(func);
                    }
                }
                "impl_item" => {
                    if let Some(class) = self.parse_rust_impl(child, content) {
                        file_info.classes.push(class);
                    }
                }
                "use_declaration" => {
                    if let Some(import) = self.extract_text(child, content) {
                        file_info.imports.push(import);
                    }
                }
                "line_comment" | "block_comment" => {
                    if let Some(comment) = self.extract_text(child, content) {
                        file_info.comments.push(comment);
                    }
                }
                _ => {
                    self.extract_rust_info(file_info, child, content)?;
                }
            }
        }

        Ok(())
    }

    fn parse_rust_function(&self, node: Node, content: &str) -> Option<FunctionInfo> {
        let name = node.child_by_field_name("name")
            .and_then(|n| self.extract_text(n, content))?;

        let signature = self.extract_text(node, content)?;
        let line_start = node.start_position().row + 1;
        let line_end = node.end_position().row + 1;

        let parameters = node.child_by_field_name("parameters")
            .map(|params| self.extract_rust_parameters(params, content))
            .unwrap_or_default();

        let return_type = node.child_by_field_name("return_type")
            .and_then(|rt| self.extract_text(rt, content));

        let is_async = signature.contains("async");

        Some(FunctionInfo {
            name,
            signature,
            doc_string: None,
            line_start,
            line_end,
            is_async,
            parameters,
            return_type,
        })
    }

    fn extract_rust_parameters(&self, params_node: Node, content: &str) -> Vec<String> {
        let mut parameters = Vec::new();
        let mut cursor = params_node.walk();

        for child in params_node.children(&mut cursor) {
            if child.kind() == "parameter" {
                if let Some(param_text) = self.extract_text(child, content) {
                    parameters.push(param_text);
                }
            }
        }

        parameters
    }

    fn parse_rust_impl(&self, node: Node, content: &str) -> Option<ClassInfo> {
        let type_node = node.child_by_field_name("type")?;
        let name = self.extract_text(type_node, content)?;

        let mut methods = Vec::new();
        let mut cursor = node.walk();

        for child in node.children(&mut cursor) {
            if child.kind() == "function_item" {
                if let Some(method) = self.parse_rust_function(child, content) {
                    methods.push(method);
                }
            }
        }

        Some(ClassInfo {
            name,
            methods,
            fields: Vec::new(), // Rust structs are separate from impls
            line_start: node.start_position().row + 1,
            line_end: node.end_position().row + 1,
            parent_class: None,
        })
    }

    // Similar extraction methods for other languages would go here...
    // For brevity, I'll implement basic versions

    fn extract_js_ts_info(&self, file_info: &mut FileInfo, node: Node, content: &str) -> Result<()> {
        let mut cursor = node.walk();

        for child in node.children(&mut cursor) {
            match child.kind() {
                "function_declaration" | "arrow_function" | "function_expression" => {
                    if let Some(func) = self.parse_js_function(child, content) {
                        file_info.functions.push(func);
                    }
                }
                "class_declaration" => {
                    if let Some(class) = self.parse_js_class(child, content) {
                        file_info.classes.push(class);
                    }
                }
                "import_statement" => {
                    if let Some(import) = self.extract_text(child, content) {
                        file_info.imports.push(import);
                    }
                }
                "comment" => {
                    if let Some(comment) = self.extract_text(child, content) {
                        file_info.comments.push(comment);
                    }
                }
                _ => {
                    self.extract_js_ts_info(file_info, child, content)?;
                }
            }
        }

        Ok(())
    }

    fn parse_js_function(&self, node: Node, content: &str) -> Option<FunctionInfo> {
        let name = node.child_by_field_name("name")
            .and_then(|n| self.extract_text(n, content))
            .unwrap_or_else(|| "anonymous".to_string());

        let signature = self.extract_text(node, content)?;
        let is_async = signature.contains("async");

        Some(FunctionInfo {
            name,
            signature,
            doc_string: None,
            line_start: node.start_position().row + 1,
            line_end: node.end_position().row + 1,
            is_async,
            parameters: Vec::new(),
            return_type: None,
        })
    }

    fn parse_js_class(&self, node: Node, content: &str) -> Option<ClassInfo> {
        let name = node.child_by_field_name("name")
            .and_then(|n| self.extract_text(n, content))?;

        Some(ClassInfo {
            name,
            methods: Vec::new(),
            fields: Vec::new(),
            line_start: node.start_position().row + 1,
            line_end: node.end_position().row + 1,
            parent_class: None,
        })
    }

    // Placeholder implementations for other languages
    fn extract_python_info(&self, _file_info: &mut FileInfo, _node: Node, _content: &str) -> Result<()> { Ok(()) }
    fn extract_go_info(&self, _file_info: &mut FileInfo, _node: Node, _content: &str) -> Result<()> { Ok(()) }
    fn extract_java_info(&self, _file_info: &mut FileInfo, _node: Node, _content: &str) -> Result<()> { Ok(()) }
    fn extract_c_cpp_info(&self, _file_info: &mut FileInfo, _node: Node, _content: &str) -> Result<()> { Ok(()) }
    fn extract_csharp_info(&self, _file_info: &mut FileInfo, _node: Node, _content: &str) -> Result<()> { Ok(()) }

    fn extract_text(&self, node: Node, content: &str) -> Option<String> {
        let start = node.start_byte();
        let end = node.end_byte();
        content.get(start..end).map(|s| s.to_string())
    }

    fn detect_anti_patterns(&self, file_info: &mut FileInfo, content: &str) -> Result<()> {
        // Simple anti-pattern detection
        for (line_num, line) in content.lines().enumerate() {
            let line_num = line_num + 1;

            // Global state warning
            if line.contains("global ") || line.contains("window.") {
                file_info.anti_patterns.push(AntiPattern {
                    pattern_type: "Global State".to_string(),
                    description: "Global state usage may cause concurrency issues".to_string(),
                    line: line_num,
                    severity: "warning".to_string(),
                });
            }

            // TODO/FIXME/HACK comments
            if line.to_lowercase().contains("todo") || line.to_lowercase().contains("fixme") || line.to_lowercase().contains("hack") {
                file_info.anti_patterns.push(AntiPattern {
                    pattern_type: "Technical Debt".to_string(),
                    description: "Unresolved technical debt marker".to_string(),
                    line: line_num,
                    severity: "info".to_string(),
                });
            }
        }

        Ok(())
    }

    fn build_dependency_graph(&self, files: &[FileInfo]) -> Vec<FileDependency> {
        let mut dependencies = Vec::new();

        for file in files {
            for import in &file.imports {
                // Simple dependency resolution - would be more sophisticated in real implementation
                if let Some(target_file) = self.resolve_import(import, &file.path, files) {
                    dependencies.push(FileDependency {
                        from: file.path.clone(),
                        to: target_file,
                        dependency_type: "import".to_string(),
                    });
                }
            }
        }

        dependencies
    }

    fn resolve_import(&self, import: &str, _from_path: &Path, files: &[FileInfo]) -> Option<PathBuf> {
        // Simplified import resolution
        for file in files {
            if file.path.file_stem()
                .and_then(|s| s.to_str())
                .map(|name| import.contains(name))
                .unwrap_or(false)
            {
                return Some(file.path.clone());
            }
        }
        None
    }

    fn calculate_language_stats(&self, files: &[FileInfo]) -> HashMap<String, usize> {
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
        let dependencies = if file_name == "package.json" {
            self.extract_npm_dependencies(content)
        } else if file_name == "Cargo.toml" {
            self.extract_cargo_dependencies(content)
        } else {
            Vec::new()
        };

        Ok(ConfigFile {
            path: path.to_path_buf(),
            file_type: file_type.to_string(),
            dependencies,
            scripts: Vec::new(),
            ecosystem: ecosystem.to_string(),
        })
    }

    fn extract_npm_dependencies(&self, content: &str) -> Vec<String> {
        // Very simplified JSON parsing for dependencies
        content.lines()
            .filter(|line| line.contains("\"") && line.contains(":"))
            .filter_map(|line| {
                line.split('"').nth(1).map(|s| s.to_string())
            })
            .collect()
    }

    fn extract_cargo_dependencies(&self, content: &str) -> Vec<String> {
        // Very simplified TOML parsing for dependencies
        content.lines()
            .filter(|line| line.starts_with('[') || (!line.starts_with('#') && line.contains('=')))
            .filter_map(|line| {
                if line.contains('=') && !line.starts_with('[') {
                    line.split('=').next().map(|s| s.trim().to_string())
                } else {
                    None
                }
            })
            .collect()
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
                                content: content.chars().take(2000).collect(), // Limit content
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