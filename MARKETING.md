# 🍺 KEG - Context on Tap

## Never Lose Your Train of Thought Again

KEG is a branch-centric context management tool that seamlessly integrates with Cursor IDE to preserve your development context across sessions. Whether you're juggling multiple features, switching between branches, or picking up where you left off days later, KEG ensures your AI assistant always has the full picture.

---

## 🎯 The Problem

Ever experienced these frustrations?

- **Context Amnesia**: Your AI assistant forgets everything when you start a new session
- **Branch Juggling**: Switching between features means explaining everything from scratch
- **Lost Decisions**: That important architectural decision from yesterday? Gone.
- **Repetitive Explanations**: "So what we're trying to do is..." for the 10th time

## 💡 The Solution: KEG

KEG automatically tracks and preserves your development context PER BRANCH, creating a seamless experience where your AI assistant always knows:

- ✅ What you're working on
- ✅ Decisions you've made
- ✅ TODOs and completed tasks
- ✅ Bugs you've encountered
- ✅ The full history of your branch

## 🚀 Key Features

### 🌳 **Branch-Centric Design**
Each git branch gets its own context file. Switch branches, switch contexts. It's that simple.

### 🤖 **Cursor IDE Integration**
Automatically configures Cursor to log all AI interactions to your branch's context file. No manual copying, no lost history.

### 🧠 **AI-Enhanced Prompts**
Generate comprehensive context prompts with one command. KEG uses AI to analyze your commits, worklog, and decisions to create the perfect prompt.

### 📋 **One-Click Context Sharing**
Copy your entire context to clipboard instantly. Perfect for sharing with team members or starting fresh sessions.

### 🎨 **Beautiful TUI**
A gorgeous terminal interface with the iconic KEG logo, real-time progress indicators, and scrollable content views.

---

## 🎬 Quick Start

```bash
# Install KEG
cargo install keg

# In your project directory
cd my-awesome-project

# Initialize KEG for your current branch
keg init

# That's it! Cursor will now automatically log to your branch context
```

## 🔄 Workflow

1. **Start a Feature**
   ```bash
   git checkout -b feature/new-awesome-thing
   keg init  # Creates .keg/feature-new-awesome-thing-context.txt
   ```

2. **Work with Cursor**
   - Cursor automatically logs TODOs, decisions, and progress
   - No manual intervention needed

3. **Generate AI Context**
   ```bash
   keg tap  # Creates an AI-optimized prompt with full context
   ```

4. **Switch Branches**
   ```bash
   git checkout main
   keg init  # Updates Cursor to use main's context
   ```

---

## 🎯 Perfect For

- **Feature Development**: Keep detailed context for complex features
- **Bug Hunting**: Track debugging sessions and attempted solutions
- **Code Reviews**: Generate comprehensive context for reviewers
- **Team Collaboration**: Share branch context with teammates
- **Project Handoffs**: Transfer complete context when changing developers

---

## 🏆 Why Developers Love KEG

> "I can finally switch between three different features without losing my mind. KEG remembers everything so my AI doesn't have to." - *Senior Full Stack Developer*

> "The automatic Cursor integration is magic. I just work normally and KEG handles the rest." - *DevOps Engineer*

> "Generated a perfect context prompt for a code review in seconds. Reviewer had everything they needed." - *Tech Lead*

---

## 🛠️ Built With Love

- **Rust** for blazing fast performance
- **Git2** for deep git integration
- **Ratatui** for the beautiful TUI
- **AI-Powered** context generation

---

## 📦 Installation

### From Source
```bash
git clone https://github.com/yourusername/keg
cd keg
cargo build --release
cargo install --path .
```

### Prerequisites
- Rust toolchain
- Git
- Cursor IDE (for automatic logging)

---

## 🤝 Open Source

KEG is proudly open source. Contribute, fork, or star us on GitHub!

[GitHub Repository](https://github.com/yourusername/keg) | [Report Issues](https://github.com/yourusername/keg/issues)

---

*Context on Tap - Never lose your development context again*