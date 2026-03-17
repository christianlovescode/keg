use anyhow::{Result, Context, anyhow};
use std::fs;
use std::path::Path;
use std::os::unix::fs::PermissionsExt;

const POST_COMMIT_HOOK: &str = r#"#!/bin/sh
# KEG post-commit hook - logs commit messages to context file

# Get commit info
COMMIT_MSG=$(git log -1 --pretty=%B)
COMMIT_SHA=$(git rev-parse HEAD)
BRANCH=$(git rev-parse --abbrev-ref HEAD)
TIMESTAMP=$(date -u +"%Y-%m-%d %H:%M:%S")

# Append to context file
cat >> .keg/context.txt <<EOF

---
Git Commit: $COMMIT_SHA
Branch: $BRANCH
Time: $TIMESTAMP
Message: $COMMIT_MSG
---
EOF
"#;

pub fn install() -> Result<()> {
    let git_dir = Path::new(".git");
    if !git_dir.exists() {
        return Err(anyhow!("Not in a git repository"));
    }

    let hooks_dir = git_dir.join("hooks");
    fs::create_dir_all(&hooks_dir)
        .context("Failed to create hooks directory")?;

    let hook_path = hooks_dir.join("post-commit");

    if hook_path.exists() {
        return Err(anyhow!(
            "post-commit hook already exists. Remove it first with 'keg hook remove'"
        ));
    }

    fs::write(&hook_path, POST_COMMIT_HOOK)
        .context("Failed to write post-commit hook")?;

    // Make executable
    #[cfg(unix)]
    {
        let mut perms = fs::metadata(&hook_path)?.permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&hook_path, perms)?;
    }

    println!("✅ Installed post-commit hook at {}", hook_path.display());
    println!("   Commits will now be logged to .keg/context.txt");

    Ok(())
}

pub fn remove() -> Result<()> {
    let hook_path = Path::new(".git/hooks/post-commit");

    if !hook_path.exists() {
        println!("ℹ️  No post-commit hook found");
        return Ok(());
    }

    // Check if it's our hook by looking for KEG marker
    let content = fs::read_to_string(&hook_path)?;
    if !content.contains("KEG post-commit hook") {
        return Err(anyhow!(
            "post-commit hook exists but wasn't created by KEG. Remove manually if needed."
        ));
    }

    fs::remove_file(&hook_path)
        .context("Failed to remove post-commit hook")?;

    println!("✅ Removed post-commit hook");

    Ok(())
}