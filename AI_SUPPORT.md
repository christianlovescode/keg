# KEG Multi-AI Assistant Support

KEG now supports multiple AI coding assistants, automatically configuring each one to use the same branch-specific context file. This solves the common problem of losing context when switching between different AI tools.

## Supported AI Assistants

### ✅ Cursor IDE
- **Config File**: `.cursor/rules/keg.mdc`
- **How it works**: Cursor reads the rules file and automatically logs to your branch context
- **Auto-logging**: Yes - Cursor will append to context file after each response

### ✅ Claude Code (Anthropic CLI)
- **Config File**: `.claude/claude_code_instructions.md`
- **How it works**: Claude Code reads project instructions and follows the logging format
- **Auto-logging**: Yes - with proper instructions

### ✅ GitHub Copilot CLI
- **Config File**: `.github/copilot-instructions.md`
- **How it works**: Copilot reads project context and understands the context file location
- **Auto-logging**: Partial - mainly for context awareness

### ✅ Aider
- **Config File**: `.aider.conf.yml`
- **How it works**: Aider's `--read` flag automatically includes the context file
- **Auto-logging**: No - but reads existing context

## How It Works

When you run `keg init`, KEG automatically:

1. **Creates/updates ALL config files** for every supported AI assistant
2. **Points them to the same context file**: `.keg/<branch-name>-context.txt`
3. **Configures logging templates** where supported
4. **Ensures consistency** across all tools

## Example Workflow

```bash
# Start working on a feature
git checkout -b feature/new-auth
keg init

# Output:
# ✅ Updated AI assistant rules:
#    • Cursor IDE (.cursor/rules/keg.mdc)
#    • Claude Code (.claude/claude_code_instructions.md)
#    • GitHub Copilot (.github/copilot-instructions.md)
#    • Aider (.aider.conf.yml)
```

Now you can freely switch between:
- Using Cursor IDE for visual editing
- Using Claude Code in the terminal
- Using Aider for complex refactoring
- Using GitHub Copilot for quick completions

**They all share the same context!**

## Manual Integration

### For Other AI Tools

If you use an AI tool not listed above, you can manually point it to the context file:

1. Find your context file: `.keg/<branch-name>-context.txt`
2. Configure your AI tool to read this file
3. If possible, configure it to append logs in the KEG format

### Log Format

When manually logging, use this format:

```
Timestamp: 2025-09-26T14:30:00Z
Branch: "feature/new-auth"
Type: "todos" | "decision" | "bug" | "notes"
Summary: What was accomplished or decided
Relevant files: /src/auth.rs, /src/users.rs
========
```

## Benefits

1. **No Context Loss**: Switch between AI tools without losing your conversation history
2. **Team Collaboration**: Share context files with teammates using different AI tools
3. **Tool Flexibility**: Use the right tool for each task while maintaining continuity
4. **Debugging Trails**: All AI assistants contribute to the same debugging history

## Adding New AI Tools

To request support for additional AI tools, please open an issue with:
- Tool name and website
- Location of its configuration files
- Any documentation about custom instructions or rules

## Troubleshooting

### Context not being read
- Run `keg init` after switching branches
- Restart your AI tool after initialization
- Check that config files exist in your project root

### Multiple tools conflicting
- KEG manages this automatically
- Each tool reads the same file, preventing conflicts
- Append-only logging prevents data loss

### Custom AI tool integration
- Check if your tool supports reading external files
- Look for "instructions", "context", or "rules" features
- Use the manual integration guide above