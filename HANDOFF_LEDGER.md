# KEG Handoff Ledger Documentation

## Overview

The KEG Handoff Ledger is a self-logging system that allows AI assistants (Cursor, Claude, Copilot, etc.) to persist TODO items, decisions, bugs, and notes across sessions. This ensures that context and action items are never lost when switching between different AI models or chat sessions.

## Quick Start

1. **Create the ledger file** (one-time setup):
   ```bash
   mkdir -p .keg
   touch .keg/handoff.jsonl
   ```

2. **Add the house rule to your project instructions** (see below)

3. **Run checkpoint to include ledger items**:
   ```bash
   keg checkpoint
   ```

## House Rule for AI Assistants

Copy and paste this rule into your Cursor/Claude project instructions (`.cursorrules`, `.claude`, or project settings):

```
HOUSE RULE: SELF-LOG ACTION ITEMS TO .keg/handoff.jsonl

After you finish answering, if you proposed tasks, TODOs, bugs, or decisions:
1) Extract up to 6 concise bullets.
2) Build a JSON Lines record with fields:
   ts (ISO time), branch (current git branch if known else ""), source ("cursor"|"claude"|...),
   kind ("todos"|"notes"|"decision"|"bug"),
   items [{id (sha256(text)), text, files?}]
3) Open or create .keg/handoff.jsonl at the repo root and APPEND the JSON record as a single line.
4) Don't overwrite older lines. If writing fails, include the JSON in your reply so I can paste it.

Example:
{"ts":"2025-09-26T00:00:00Z","branch":"feat/search","source":"cursor","kind":"todos","items":[{"id":"b8a1d3...","text":"Refactor ranker to accept feature gates","files":["src/rank/mod.rs"]},{"id":"0c3f2a...","text":"Add unit tests for cold-start path","files":["tests/ranker.rs"]}]}
```

## CLI Commands

### View Recent Ledger Entries

```bash
# Show last 10 entries (default)
keg ledger tail

# Show last 20 entries with details
keg ledger tail -n 20 --pretty

# Use a custom ledger file
keg ledger tail --handoff-file /path/to/ledger.jsonl
```

### Clean Up Duplicates

```bash
# Remove duplicate entries (keeps most recent)
keg ledger vacuum

# Drop invalid/malformed lines
keg ledger vacuum --drop-invalid
```

### Run Checkpoint with Ledger

```bash
# Standard checkpoint (includes up to 6 ledger items)
keg checkpoint

# Include more items from ledger
keg checkpoint --full

# Use strict branch filtering
keg checkpoint --strict-branch

# Custom ledger file
keg checkpoint --handoff-file /path/to/ledger.jsonl
```

### Git Hook Integration

```bash
# Install post-commit hook (auto-logs commits to ledger)
keg hook install

# Remove the hook
keg hook remove
```

## JSONL Schema

Each line in `.keg/handoff.jsonl` is a JSON object:

```json
{
  "ts": "2025-09-26T12:30:45Z",      // ISO 8601 timestamp (UTC)
  "branch": "feat/search-ranking",    // Git branch name (or empty string)
  "source": "cursor",                 // AI source: cursor|claude|copilot|other|git
  "kind": "todos",                    // Kind: todos|notes|decision|bug
  "items": [
    {
      "id": "b8a1d3c4e5f6",          // SHA-256 hash of text (first 8-40 chars)
      "text": "Refactor ranker to accept feature gates",
      "files": ["src/rank/mod.rs"]   // Optional: related files
    }
  ],
  "meta": {                          // Optional metadata
    "agent_model": "gpt-4",
    "thread_hint": "search refactor"
  }
}
```

## Configuration

### Global Config (`~/.keg/config.toml`)

```toml
trunk = "main"                      # Default trunk branch
ledger_max_scan_bytes = 2097152    # Max bytes to scan (2MB default)
ledger_path = ""                    # Global ledger path (if not in repo)
ledger_wildcard_empty_branch = true # Treat empty branch as wildcard
```

### Repo Config (`.keg/config.toml`)

```toml
trunk = "develop"                   # Override trunk for this repo
ledger_max_scan_bytes = 5242880    # Scan up to 5MB
```

## How It Works

1. **AI assistants append entries** to `.keg/handoff.jsonl` after each interaction
2. **KEG checkpoint reads the ledger** and filters entries by:
   - Current branch (or wildcard if branch is empty)
   - Time window (since merge-base with trunk)
   - File overlap with changed files
3. **Entries are ranked** by:
   - Kind priority (todos > decisions > bugs > notes)
   - Recency (exponential decay)
   - File relevance (Jaccard similarity)
4. **Top items are included** in the checkpoint (max 6 by default, more with `--full`)

## Best Practices

1. **Keep entries concise** - One clear action/decision per item
2. **Include file references** - Helps with relevance ranking
3. **Use appropriate kinds** - TODOs for tasks, decisions for architectural choices
4. **Run vacuum periodically** - Keeps the ledger clean and fast
5. **Commit the ledger** - Include `.keg/handoff.jsonl` in version control for team visibility

## Troubleshooting

### No items appearing in checkpoint

- Check ledger exists: `ls -la .keg/handoff.jsonl`
- Verify entries match current branch: `keg ledger tail --pretty`
- Try without strict mode: `keg checkpoint` (without `--strict-branch`)

### Invalid JSON errors

- Check for malformed lines: `keg ledger tail`
- Clean up: `keg ledger vacuum --drop-invalid`

### Large ledger file

- Check size: `ls -lh .keg/handoff.jsonl`
- Vacuum duplicates: `keg ledger vacuum`
- Increase scan limit: Set `ledger_max_scan_bytes` in config

## Example Workflow

```bash
# Developer starts new feature
git checkout -b feat/new-feature

# Works with AI assistant (which logs TODOs)
# ... AI appends to .keg/handoff.jsonl ...

# Run checkpoint to see progress
keg checkpoint

# AI-logged TODOs appear in checkpoint:
# ## Agent-Logged TODOs (Handoff Ledger)
# ### TODOs:
# - Refactor ranker to accept feature gates [src/rank/mod.rs]
# - Add unit tests for cold-start path [tests/ranker.rs]
# - Update documentation for new API

# Clean up duplicates periodically
keg ledger vacuum

# View recent activity
keg ledger tail --pretty
```

## Integration with CI/CD

Add to your CI pipeline to ensure TODOs are tracked:

```yaml
- name: Check for unresolved TODOs
  run: |
    keg ledger tail --handoff-file .keg/handoff.jsonl -n 50 | grep "todos"
    if [ $? -eq 0 ]; then
      echo "Found unresolved TODOs in ledger"
      exit 1
    fi
```

## Security & Privacy

- All data is stored locally in your repository
- No external services or APIs are used for the ledger
- Sensitive information should not be logged to the ledger
- Use `.gitignore` to exclude ledger if needed (not recommended for team collaboration)