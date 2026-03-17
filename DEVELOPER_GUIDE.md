# KEG Developer Guide

## Table of Contents
1. [Installation](#installation)
2. [Core Commands](#core-commands)
3. [Cursor Integration](#cursor-integration)
4. [Workflow Examples](#workflow-examples)
5. [Advanced Usage](#advanced-usage)
6. [Troubleshooting](#troubleshooting)

---

## Installation

### Building from Source

```bash
# Clone the repository
git clone https://github.com/yourusername/keg
cd keg

# Build the project
cargo build --release

# Install to your system
cargo install --path .

# Or use the keg2 binary directly
./target/release/keg2
```

### Requirements

- Rust 1.70+
- Git
- Cursor IDE (optional, for automatic logging)
- OpenRouter API key (optional, for AI features)

---

## Core Commands

KEG has three main commands that you'll use regularly:

### `keg init`

Initializes KEG for your current git branch.

```bash
keg init
```

What it does:
- Creates `.keg/` directory in your project
- Creates branch-specific context file: `.keg/<branch-name>-context.txt`
- Updates `.cursor/rules/keg.mdc` to point to your branch's context
- Detects branch switches and updates accordingly

**Always run this when:**
- Starting work on a new branch
- Switching between branches
- Setting up KEG in a new project

### `keg view`

Shows the current context including commits and worklog.

```bash
keg view
```

Output includes:
- Repository name and branch
- Recent commits on the branch (not on main/master)
- Agent worklog entries
- Formatted timestamp

**Use this to:**
- Review what's been logged
- Check context before generating prompts
- Verify KEG is tracking correctly

### `keg tap`

Generates an AI-enhanced context prompt.

```bash
keg tap
```

This command:
- Analyzes branch commits
- Processes agent worklog
- Uses AI to create a comprehensive prompt
- Optimizes for AI assistant consumption

**Perfect for:**
- Starting new Cursor sessions
- Sharing context with team members
- Creating PR descriptions
- Documenting feature progress

---

## Cursor Integration

### Automatic Setup

When you run `keg init`, it automatically creates/updates `.cursor/rules/keg.mdc`:

```markdown
---
description: Goal: Context logger – your goal is to preserve conversation context
globs:
alwaysApply: true
---

AFTER EVERY RESPONSE FROM YOU... [template continues]
```

### How It Works

1. **Cursor reads** `.cursor/rules/keg.mdc` on startup
2. **AI follows** the logging template after each response
3. **Context accumulates** in `.keg/<branch>-context.txt`
4. **You benefit** from persistent context

### Log Format

The Cursor rule instructs the AI to log in this format:

```
Timestamp: 2025-09-26T14:30:00Z
Branch: "feature/awesome"
Type: "todos"
Summary:
  - ✅ Done – Implemented user authentication
  - 🎯 TODO – Add password reset flow
Relevant files: "/src/auth.rs", "/src/users.rs"
========
```

---

## Workflow Examples

### Starting a New Feature

```bash
# Create and checkout new branch
git checkout -b feature/user-authentication

# Initialize KEG
keg init
# Output: ✅ Created context file: .keg/feature-user-authentication-context.txt

# Work in Cursor - it automatically logs progress

# Later, generate context for a new session
keg tap
# Output: AI-optimized prompt ready to copy
```

### Switching Between Branches

```bash
# On feature branch
git status  # feature/payment-integration

# Switch to another feature
git checkout feature/user-profiles
keg init  # Updates Cursor rules to use user-profiles context

# Switch back
git checkout feature/payment-integration
keg init  # Updates back to payment context

# Each branch maintains its own context!
```

### Debugging Session

```bash
# Start debugging a production issue
git checkout -b bugfix/memory-leak

# Initialize tracking
keg init

# Work with Cursor to debug
# AI logs attempts, findings, solutions

# Generate summary for PR
keg tap
# Copy the context for your PR description
```

### Code Review Preparation

```bash
# Before requesting review
keg view  # Check what's been tracked

# Generate comprehensive context
keg tap

# Copy to clipboard (in TUI, press 'c')
# Paste in PR description or share with reviewer
```

---

## Advanced Usage

### Interactive TUI Mode

Run KEG without arguments for the interactive interface:

```bash
keg
```

Features:
- Beautiful KEG logo in red
- Menu navigation with arrow keys or `j`/`k`
- Quick commands: `i` (init), `v` (view), `t` (tap)
- Scrollable content with `↑`/`↓`
- Copy to clipboard with `c`
- Real-time progress indicators during AI generation

### Configuration

KEG looks for configuration in `~/.keg/config.toml`:

```toml
# Optional: Set OpenRouter API key
openrouter_api_key = "your-api-key-here"

# Optional: Customize models
primary_model = "anthropic/claude-3.5-sonnet"
fallback_model = "openai/gpt-4-turbo"
```

### Git Integration

KEG automatically:
- Detects your current branch
- Finds merge-base with main/master
- Lists only branch-specific commits
- Sanitizes branch names for file system

### Directory Structure

```
your-project/
├── .keg/
│   ├── main-context.txt
│   ├── feature-auth-context.txt
│   └── bugfix-memory-context.txt
├── .cursor/
│   └── rules/
│       └── keg.mdc
└── [your source files]
```

---

## Troubleshooting

### KEG doesn't track context

**Check:**
1. Run `keg init` after switching branches
2. Verify `.cursor/rules/keg.mdc` exists
3. Restart Cursor after init
4. Check `.keg/<branch>-context.txt` is being written

### AI generation fails

**Solutions:**
- Add OpenRouter API key to `~/.keg/config.toml`
- Check internet connection
- Verify API key has credits
- Try with fallback model

### Branch name issues

**KEG automatically handles:**
- Slashes: `feature/thing` → `feature-thing`
- Spaces: `my branch` → `my-branch`
- Special characters: sanitized to `-`

### Context file is empty

**This is normal when:**
- Just initialized (Cursor will populate on use)
- Haven't used Cursor yet with KEG
- Cursor rules aren't applied (restart Cursor)

### TUI display issues

**Try:**
- Increase terminal size
- Use a terminal with UTF-8 support
- Check terminal color settings
- Use CLI commands instead of TUI

---

## Best Practices

1. **Init on branch switch** - Always run `keg init` when changing branches
2. **Review before sharing** - Use `keg view` to check context before generating prompts
3. **Clean context regularly** - Delete old context files for merged branches
4. **Commit context selectively** - Add `.keg/` to `.gitignore` (unless team sharing)
5. **Use descriptive branch names** - They become part of your context file names

---

## Tips & Tricks

- **Quick branch setup**: Add alias `alias ki='keg init'` to your shell
- **Copy without TUI**: `keg tap | pbcopy` (macOS) or `keg tap | xclip` (Linux)
- **Check multiple branches**: `ls .keg/` to see all tracked branches
- **Clean old contexts**: `rm .keg/*-context.txt` for branches that are merged
- **Share with team**: Commit specific context files when useful for documentation

---

## Integration with Other Tools

### GitHub CLI
```bash
# Generate context and create PR
keg tap | gh pr create --body-file -
```

### tmux/screen
```bash
# Run KEG TUI in a persistent session
tmux new -s keg
keg
# Detach: Ctrl+b, d
# Reattach: tmux attach -t keg
```

### VS Code (via terminal)
```bash
# Use integrated terminal
keg init
keg tap
```

---

*Happy coding with context on tap! 🍺*