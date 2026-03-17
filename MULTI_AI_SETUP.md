# KEG Multi-AI Tool Integration Guide

## Overview

KEG now supports seamless integration with multiple AI coding assistants, allowing you to switch between your terminal and IDE without losing context. All AI tools share the same branch-specific context file.

## Supported AI Tools

| Tool | Type | Auto-Logging | Detection Method |
|------|------|--------------|------------------|
| **Cursor IDE** | Visual Editor | ✅ Full | `.cursor` directory or `cursor` command |
| **Claude Code** | Terminal CLI | ✅ Full | `claude` command |
| **Codex CLI** | Terminal CLI | ✅ Full | `codex` command |

## Quick Setup

### Automatic Setup (Recommended)

```bash
# Detect and configure all installed AI tools
keg setup

# Or during branch initialization
keg init  # Automatically detects and configures tools
```

### Manual Setup for Specific Tool

```bash
# Setup individual tools
keg setup cursor
keg setup claude
keg setup codex
```

## How It Works

### 1. Claude Code Integration

When you use Claude Code, KEG installs hooks that:
- Trigger on `PostToolUse` and `UserPromptSubmit` events
- Parse the conversation transcript JSON
- Extract assistant responses
- Append to `.keg/<branch>-context.txt`

**Configuration Location:** `.claude/settings.json`

**Hook Location:** `~/.keg/hooks/keg-claude-hook.sh`

### 2. Codex CLI Integration

Codex integration works through:
- Post-response hooks in `~/.codex/config.toml`
- Transcript parsing from `~/.codex/transcripts/`
- Automatic context appending

**Configuration Location:** `~/.codex/config.toml`

**Hook Location:** `~/.keg/hooks/keg-codex-hook.sh`

### 3. Cursor IDE Integration

Cursor uses rule files to:
- Read `.cursor/rules/keg.mdc`
- Automatically log after each response
- Follow the KEG logging template

**Configuration Location:** `.cursor/rules/keg.mdc`

## Context File Format

All tools write to the same format:

```
Timestamp: 2025-09-26T14:30:00Z
Branch: "feature/new-auth"
Type: "todos" | "decision" | "bug" | "notes"
Tool: Claude Code | Codex CLI | Cursor
Summary: [Assistant response or decision summary]
========
```

## Workflow Example

```bash
# Start a new feature
git checkout -b feature/payments

# Initialize KEG (auto-detects tools)
keg init
> 🔍 Detected AI tools:
>    • Cursor IDE
>    • Claude Code
>    • Codex CLI
> 🔧 Configuring integrations...
>    ✅ Configured Cursor IDE (rules file)
>    ✅ Configured Claude Code (hooks enabled)
>    ✅ Configured Codex CLI (hooks enabled)

# Use any tool - they all log to same context
cursor .                    # Visual editing in IDE
claude "implement payment"  # Terminal assistant
codex "add tests"          # Another terminal tool

# Generate unified context from all tools
keg tap
> AI prompt generated from all three tools' contributions
```

## Verification

### Check Tool Detection

```bash
keg setup
> Detecting installed AI tools...
> Found 3 tool(s):
>   • Cursor IDE
>   • Claude Code
>   • Codex CLI
```

### Verify Hook Installation

```bash
# Check Claude Code hooks
cat .claude/settings.json | jq .hooks

# Check Codex config
cat ~/.codex/config.toml | grep hooks

# Check Cursor rules
cat .cursor/rules/keg.mdc
```

### Monitor Context File

```bash
# Watch context being written in real-time
tail -f .keg/$(git branch --show-current)-context.txt
```

## Troubleshooting

### Tools Not Detected

1. **Ensure tools are installed:**
   ```bash
   which claude   # Claude Code
   which codex    # Codex CLI
   which cursor   # Cursor IDE
   ```

2. **Run setup manually:**
   ```bash
   keg setup claude
   ```

### Hooks Not Working

1. **Check hook script permissions:**
   ```bash
   ls -la ~/.keg/hooks/
   # Should show -rwxr-xr-x (executable)
   ```

2. **Test hook manually:**
   ```bash
   echo '{"transcript_path": "/path/to/transcript.json"}' | ~/.keg/hooks/keg-claude-hook.sh
   ```

3. **Check git branch:**
   ```bash
   git branch --show-current
   # Must be on a valid branch
   ```

### Context Not Being Written

1. **Verify file exists:**
   ```bash
   ls -la .keg/*-context.txt
   ```

2. **Check tool configuration:**
   ```bash
   # Re-run setup
   keg setup
   ```

3. **Restart AI tool** after configuration changes

## Advanced Configuration

### Custom Hook Scripts

You can modify hook scripts in `~/.keg/hooks/` to:
- Filter specific types of responses
- Add custom formatting
- Integrate with other tools

### Project-Specific Settings

For Claude Code, use project-level settings:
```bash
# .claude/settings.json (committed to repo)
# .claude/settings.local.json (git-ignored)
```

### Selective Tool Setup

Configure only specific tools per project:
```bash
# Only use Cursor and Claude, skip Codex
keg setup cursor
keg setup claude
```

## Benefits

1. **No Context Loss** - Switch freely between terminal and IDE
2. **Unified History** - All tools contribute to same context
3. **Branch Isolation** - Each branch maintains separate context
4. **Team Sharing** - Commit context files for collaboration
5. **Tool Flexibility** - Use the right tool for each task

## Security Notes

- Hook scripts run with your user permissions
- Never commit API keys or secrets to context files
- Review hook scripts before installation
- Use `.gitignore` for sensitive context files

## Coming Soon

- Support for more AI tools (Aider, Continue.dev, etc.)
- Context merging from multiple branches
- Cloud sync for context files
- Team collaboration features

---

*For issues or feature requests, visit [GitHub Issues](https://github.com/yourusername/keg/issues)*