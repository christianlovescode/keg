# KEG Context Ledger Documentation

## Overview

The KEG Context Ledger is a **format-agnostic** system that allows AI assistants to log their work in `.keg/context.txt`. Unlike rigid JSON formats, agents can write in ANY format they want - plain text, markdown, JSON, or their native format. KEG uses AI to intelligently extract TODOs, decisions, bugs, and notes during checkpoint generation.

## Key Design Principle

**The context file is NOT coupled to any specific format**. AI agents can write however they naturally express information, and KEG's AI-powered parser will understand and extract the relevant items.

## Quick Start

1. **Create the context file** (one-time setup):
   ```bash
   mkdir -p .keg
   touch .keg/context.txt
   ```

2. **Add this simple rule to your AI assistant's instructions**:
   ```
   After each interaction, append your notes, TODOs, and decisions to .keg/context.txt
   ```

3. **Run checkpoint to include context**:
   ```bash
   keg checkpoint
   ```

## Example Context Formats (All Are Valid!)

### Natural Language Format
```
2025-09-26: Refactored the authentication module to use JWT tokens.
TODO: Add rate limiting to the login endpoint
TODO: Write tests for the new JWT validation
Decision: We'll use RS256 for token signing for better security
Bug found: User sessions aren't being cleared on logout
```

### Markdown Format
```
## Session 2025-09-26

### Completed
- Implemented user authentication
- Set up database migrations

### TODOs
- [ ] Add email verification
- [ ] Implement password reset flow
- [ ] Add OAuth providers

### Decisions
- Using PostgreSQL for better JSON support
- Keeping authentication stateless with JWTs
```

### Structured Format (Agent's Choice)
```
---
timestamp: 2025-09-26T14:30:00Z
agent: cursor
tasks:
  - Refactor search ranking algorithm
  - Add feature flags for A/B testing
bugs:
  - Memory leak in image processing pipeline
notes:
  - Consider using Redis for session storage
---
```

### JSON Format (If Agent Prefers)
```json
{
  "session": "2025-09-26",
  "todos": [
    "Implement caching layer",
    "Add monitoring metrics"
  ],
  "decisions": [
    "Use Redis for caching"
  ]
}
```

## How It Works

1. **Agents append freely** - Any format, any structure
2. **KEG reads the context** - During `keg checkpoint`
3. **AI extracts items** - Uses LLM to understand and categorize content
4. **Smart fallback** - If AI parsing fails, shows raw context

## CLI Commands

### View Recent Context
```bash
# Show last 10 entries
keg ledger tail

# Show last 20 entries
keg ledger tail -n 20

# Use custom context file
keg ledger tail --context-file /path/to/context.txt
```

### Clean Up Old Entries
```bash
# Keep only last 100 sections
keg ledger vacuum

# Custom retention
keg ledger vacuum --keep 50
```

### Checkpoint with Context
```bash
# Standard checkpoint (AI extracts up to 10 items)
keg checkpoint

# Include more context items
keg checkpoint --full

# Use custom context file
keg checkpoint --context-file /path/to/context.txt
```

### Git Integration
```bash
# Auto-log commits to context
keg hook install

# Remove hook
keg hook remove
```

## AI Extraction Process

When running `keg checkpoint`, the AI:

1. **Reads** the context file
2. **Analyzes** the content regardless of format
3. **Extracts** items into categories:
   - TODOs: Action items to be done
   - Decisions: Architectural/design choices
   - Bugs: Issues found
   - Notes: Important observations
4. **Ranks** items by relevance and recency
5. **Includes** top items in the checkpoint

## Configuration

### Global Config (`~/.keg/config.toml`)
```toml
# API key for AI parsing
openrouter_api_key = "your-key"

# Context file settings
context_max_size = 100000  # Max bytes to read
```

### Repo Config (`.keg/config.toml`)
```toml
# Override for this repo
context_file = ".keg/custom-context.md"
```

## Best Practices

1. **Let agents be natural** - Don't force a format
2. **Append, don't overwrite** - Always add to the end
3. **Be descriptive** - More context helps AI extraction
4. **Include file references** - Helps with ranking
5. **Commit the context** - Share with team

## Simple Agent Instructions

Instead of complex JSON rules, just tell agents:

```
Please append any TODOs, decisions, bugs, or important notes to .keg/context.txt after each response.
You can use any format you prefer - plain text, markdown, or structured data.
```

Or even simpler:

```
Log your work to .keg/context.txt
```

## Examples of AI Understanding

The AI can extract meaning from various expressions:

- "Need to refactor auth" → TODO
- "Decided to use Redis" → Decision
- "Found memory leak" → Bug
- "The API uses REST" → Note
- "- [ ] Add tests" → TODO
- "FIXME: Race condition" → Bug
- "Architecture: Microservices" → Decision

## Troubleshooting

### No items in checkpoint
- Check file exists: `cat .keg/context.txt`
- Verify API key is configured
- Check raw context appears with `keg ledger tail`

### AI parsing fails
- Falls back to showing raw context
- Still useful for manual review
- Check API key and connectivity

### Large context file
- Auto-vacuum with: `keg ledger vacuum`
- Only recent content is analyzed
- Older entries are preserved but not processed

## Why Format-Agnostic?

1. **No learning curve** - Agents write naturally
2. **No format errors** - Can't write "invalid" content
3. **Flexibility** - Different agents, different styles
4. **Future-proof** - New agents work immediately
5. **Human-friendly** - Easy to read and edit manually

## Integration Examples

### Cursor
```
After answering, append notes to .keg/context.txt
```

### Claude
```
Log decisions and TODOs to .keg/context.txt
```

### GitHub Copilot
```
Save action items in .keg/context.txt
```

### Custom Script
```bash
echo "TODO: Review PR #123" >> .keg/context.txt
```

## Security & Privacy

- All data stays local
- No format validation = no injection risks
- AI parsing happens locally with your API key
- Context file can be `.gitignore`d if needed