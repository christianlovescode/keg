# 🍺 Keg - Context on Tap

[![Crates.io](https://img.shields.io/crates/v/keg.svg)](https://crates.io/crates/keg)
[![License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

> AI-powered codebase indexing and prompt generation for modern development workflows

Keg is a lightning-fast Rust CLI that deeply analyzes your codebase and generates comprehensive, LLM-powered prompts for AI coding assistants. It understands your code structure, git history, and project patterns to create context-rich prompts that are more detailed than human-written ones.

## ⚡ Features

- **🧠 LLM-Powered Analysis**: Uses Claude Sonnet 3.5 via OpenRouter to generate intelligent, task-specific prompts
- **🌳 Deep Code Indexing**: Tree-sitter based parsing for comprehensive code understanding across multiple languages
- **📚 Git History Intelligence**: Analyzes commits, contributors, and patterns to identify relevant context
- **🎯 Task-Focused**: Generates 1k-2k word prompts tailored specifically to your development task
- **💾 SQLite Storage**: Persistent task tracking with repository-scoped database
- **🎮 Cyberpunk TUI**: Beautiful terminal interface with ASCII art and intuitive navigation
- **🚀 Blazing Fast**: Written in Rust with parallel processing and smart caching

## 📦 Installation

### From Crates.io (Recommended)
```bash
cargo install keg
```

### From Source
```bash
git clone https://github.com/keg-sh/keg.git
cd keg
cargo install --path .
```

### Binary Releases
Download pre-built binaries from the [releases page](https://github.com/keg-sh/keg/releases).

## 🚀 Quick Start

1. **Initialize in your git repository**:
```bash
cd your-project
keg new "implement authentication system with JWT tokens"
```

2. **View your tasks**:
```bash
keg list
```

3. **Update task with recent changes**:
```bash
keg checkpoint
```

4. **Export prompt for sharing**:
```bash
keg export <task-id> > prompt.md
```

## 🎯 Commands

### `keg new <task> [--deep]`
Create a new task with AI-generated comprehensive prompt.
- `--deep`: Enable deep tree-sitter indexing for maximum detail
- Supports multiline input with `-` flag

### `keg list`
Display all tasks for the current repository in the TUI.

### `keg checkpoint`
Update the most recent task with changes since last analysis.

### `keg regenerate`
Completely regenerate the prompt with fresh analysis.

### `keg export <id>`
Export a task's prompt as JSON for use in other tools.

## 🔧 Configuration

On first run, Keg will prompt for your OpenRouter API key. Get one at [openrouter.ai](https://openrouter.ai).

Configuration is stored in `~/.config/keg/config.toml`:
```toml
openrouter_api_key = "your-api-key-here"
default_model = "anthropic/claude-3.5-sonnet"
fallback_model = "anthropic/claude-3-haiku"
```

## 🌐 Language Support

Keg supports comprehensive parsing for:
- Rust
- JavaScript/TypeScript/JSX/TSX
- Python
- Go
- Java
- C/C++
- C#

## 🏗️ Architecture

Keg uses a multi-layered approach:

1. **Code Indexing**: Tree-sitter parsers extract functions, classes, imports, and patterns
2. **Git Analysis**: Identifies contributors, commit patterns, and relevant history
3. **LLM Processing**: Claude analyzes the indexed data to generate task-specific insights
4. **Prompt Generation**: Combines all analysis into a comprehensive Markdown prompt

## 🎨 TUI Features

The cyberpunk-themed TUI provides:
- ASCII art logo with animated effects
- Task list navigation with vim-style keybindings
- Syntax-highlighted prompt preview
- Clipboard integration for easy copying
- Responsive design that adapts to terminal size

## 🤝 Contributing

We welcome contributions! Please see our [Contributing Guide](CONTRIBUTING.md) for details.

## 📄 License

MIT License - see [LICENSE](LICENSE) for details.

## 🔗 Links

- [Website](https://keg.sh)
- [Documentation](https://docs.keg.sh)
- [GitHub](https://github.com/keg-sh/keg)
- [Crates.io](https://crates.io/crates/keg)

## 🙏 Acknowledgments

Built with:
- [tree-sitter](https://tree-sitter.github.io/) for code parsing
- [ratatui](https://github.com/ratatui-org/ratatui) for the TUI
- [git2](https://github.com/rust-lang/git2-rs) for git operations
- [OpenRouter](https://openrouter.ai) for LLM access

---

<p align="center">Made with 🦀 and ❤️ by the Keg team</p>