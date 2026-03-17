use anyhow::{anyhow, Context, Result};
use chrono::{DateTime, Utc, TimeZone};
use git2::{DiffFindOptions, DiffOptions, Repository, Sort};
use regex::Regex;
use rusqlite::{Connection, OpenFlags};
use rusqlite::types::ValueRef;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

fn log_cursor(msg: &str) {
    use std::io::Write;
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open("/tmp/keg_cursor_reader.log")
    {
        let _ = writeln!(file, "[{}] {}", chrono::Utc::now().format("%F %T"), msg);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationSummary {
    pub id: String,
    pub title: String,
    pub relevance: f32,
    pub ai_summary: String,
    #[serde(default)]
    pub key_decisions: Vec<String>,
    #[serde(default)]
    pub todos: Vec<String>,
    #[serde(default)]
    pub file_refs: Vec<String>,
    pub when: String,
    #[serde(skip_serializing_if = "Option::is_none")] 
    pub full_messages: Option<Vec<Message>>, // only when --full
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub role: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")] 
    pub files: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SynthInput {
    pub project: ProjectInfo,
    pub branch: String,
    pub git: GitWindow,
    pub conversations: Vec<ConversationSummary>,
    pub constraints: Constraints,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectInfo { pub name: String, pub root: String }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitWindow {
    pub from_sha: String,
    pub to_sha: String,
    pub highlights: Vec<String>,
    pub added: Vec<String>,
    pub changed: Vec<String>,
    pub removed: Vec<String>,
    pub authors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Constraints {
    #[serde(default)] pub style: Vec<String>,
    #[serde(default)] pub perf: Vec<String>,
    #[serde(default)] pub tests: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub limit: usize,
    pub full: bool,
    pub full_all: bool,
    pub project_all: bool,
    pub strict_branch: bool,
    pub trunk: Option<String>,
    pub cursor_db: Option<String>,
    pub require_file_overlap: bool,
    pub branch_window: bool,
    pub since: Option<String>,
    pub to: Option<String>,
}

pub fn build_synth_input(
    project_root: &Path,
    repo: &Repository,
    branch_name: &str,
    opts: &Options,
) -> Result<SynthInput> {
    log_cursor(&format!(
        "build_synth_input start: branch='{}' limit={} full={} strict={} since={:?} to={:?} project={}",
        branch_name,
        opts.limit,
        opts.full,
        opts.strict_branch,
        opts.since,
        opts.to,
        project_root.display()
    ));
    let (from_sha, to_sha, added, changed, removed, authors, merge_base_time) =
        compute_branch_window(repo, branch_name, opts)?;
    log_cursor(&format!(
        "git window: from={} to={} added={} changed={} removed={} authors={}",
        &from_sha[..8], &to_sha[..8], added.len(), changed.len(), removed.len(), authors.len()
    ));
    // Log a sample of files for diagnostics
    for f in added.iter().chain(changed.iter()).chain(removed.iter()).take(10) {
        log_cursor(&format!("git file: {}", f));
    }

    let branch_files: HashSet<String> = added
        .iter()
        .chain(changed.iter())
        .chain(removed.iter())
        .cloned()
        .collect();

    let db_paths = discover_cursor_dbs(opts.cursor_db.as_deref())?;
    log_cursor(&format!("discovered {} db(s)", db_paths.len()));
    for p in &db_paths { log_cursor(&format!("db: {}", p.display())); }
    let mut convos: Vec<ConversationCandidate> = Vec::new();
    let mut any_locked = false;
    for db in db_paths {
        match open_db_readonly(&db) {
            Ok(conn) => {
                log_cursor(&format!("opened db read-only: {}", db.display()));
                let mut items = extract_conversations_summary_first(&conn, project_root, &branch_files.iter().cloned().collect::<Vec<_>>())?;
                log_cursor(&format!("extracted {} conversation candidates from {}", items.len(), db.display()));
                convos.append(&mut items);
            }
            Err(e) => {
                // Surface a helpful hint only once
                if e.to_string().contains("database is locked") {
                    any_locked = true;
                }
                log_cursor(&format!("failed to open db {}: {}", db.display(), e));
            }
        }
    }

    if any_locked {
        eprintln!("⚠️ Cursor database appears locked. Close Cursor and retry.");
        log_cursor("warning: database locked detected");
    }

    // Filter to project scope (require file paths under project root)
    let project_root_str = project_root.to_string_lossy().to_string();
    let convos_proj: Vec<_> = convos
        .into_iter()
        .filter(|c| {
            let in_proj = c.file_refs.iter().any(|p| p.starts_with(&project_root_str));
            let via_ws = c
                .workspace_path
                .as_deref()
                .map(|p| project_root_str.starts_with(p))
                .unwrap_or(false);
            in_proj || via_ws
        })
        .collect();
    log_cursor(&format!(
        "candidates after project filter: {} (root={})",
        convos_proj.len(), project_root.display()
    ));

    // Rank
    let ranked = rank_conversations(convos_proj.clone(), branch_name, &branch_files)?;
    log_cursor(&format!("ranked {} conversations", ranked.len()));
    if opts.project_all {
        log_cursor("project_all enabled; skipping branch filters");
        let mut top = ranked;
        top.truncate(opts.limit.max(1));
        return Ok(SynthInput {
            project: ProjectInfo { name: project_root.file_name().and_then(|s| s.to_str()).unwrap_or("project").to_string(), root: project_root.to_string_lossy().to_string() },
            branch: branch_name.to_string(),
            git: GitWindow { from_sha, to_sha, highlights: Vec::new(), added, changed, removed, authors },
            conversations: top.into_iter().enumerate().map(|(idx, c)| ConversationSummary {
                id: c.id,
                title: c.title,
                relevance: c.relevance,
                ai_summary: c.ai_summary,
                key_decisions: c.key_decisions,
                todos: c.todos,
                file_refs: c.file_refs,
                when: c.when.to_rfc3339(),
                full_messages: if opts.full_all { c.full_messages.clone() } else if opts.full && idx < 2 { c.full_messages } else { None },
            }).collect(),
            constraints: Constraints::default(),
        });
    }
    // Apply branch relevance filters; prefer overlap or branch-name matches first
    // Build filtered branch tokens (length>=4, alphabetic, not in stoplist)
    let stoplist: HashSet<&'static str> = [
        "test","tests","task","todo","wip","fix","feat","feature","update","bug","bugfix","refactor","doc","docs","merge","branch","review"
    ].into_iter().collect();
    let branch_name_tokens: HashSet<String> = branch_name
        .split(|c: char| c == '-' || c == '/' || c == '_' )
        .map(|s| s.to_lowercase())
        .filter(|t| t.len() >= 4 && t.chars().all(|c| c.is_alphabetic()))
        .filter(|t| !stoplist.contains(t.as_str()))
        .collect();
    // Build token sets for overlap
    let mut branch_tok: HashSet<String> = HashSet::new();
    for f in &branch_files {
        if let Some(name) = Path::new(f).file_name().and_then(|s| s.to_str()) { branch_tok.insert(name.to_string()); }
        if let Some(parent) = Path::new(f).parent().and_then(|p| p.to_str()) { branch_tok.insert(parent.to_string()); }
    }

    // Strong matches: require file-overlap OR branch-name match (configurable)
    let strong_matches: Vec<_> = ranked
        .clone()
        .into_iter()
        .filter(|c| {
            let text = format!("{} {}", c.title, c.ai_summary).to_lowercase();
            let branch_match = branch_name_tokens.iter().any(|t| text.contains(t));

            let mut convo_tokens: HashSet<String> = HashSet::new();
            for f in &c.file_refs {
                if let Some(name) = Path::new(f).file_name().and_then(|s| s.to_str()) { convo_tokens.insert(name.to_string()); }
                if let Some(parent) = Path::new(f).parent().and_then(|p| p.to_str()) { convo_tokens.insert(parent.to_string()); }
            }
            let overlap = !convo_tokens.is_disjoint(&branch_tok);

            if opts.require_file_overlap { overlap } else { overlap || branch_match }
        })
        .collect();
    log_cursor(&format!("strong matches (overlap|branch): {}", strong_matches.len()));

    let mut filtered: Vec<_> = strong_matches;
    // Branch-window fallback: if no strong matches and allowed, include convos updated since merge-base
    if filtered.is_empty() && !opts.strict_branch && opts.branch_window {
        filtered = ranked
            .into_iter()
            .filter(|c| c.when >= merge_base_time)
            .collect();
        log_cursor(&format!("branch-window fallback engaged; {} conversations after merge-base", filtered.len()));
    }

    let mut top = filtered;
    top.truncate(opts.limit.max(1));
    for (i, c) in top.iter().enumerate().take(5) {
        log_cursor(&format!("top[{}] score={:.3} when={} title={} files={}"
            , i, c.relevance, c.when, c.title, c.file_refs.len()));
    }

    // Expand messages optionally for top 1–2
    let mut output_convos: Vec<ConversationSummary> = Vec::new();
    for (idx, c) in top.into_iter().enumerate() {
        output_convos.push(ConversationSummary {
            id: c.id,
            title: c.title,
            relevance: c.relevance,
            ai_summary: c.ai_summary,
            key_decisions: c.key_decisions,
            todos: c.todos,
            file_refs: c.file_refs,
            when: c.when.to_rfc3339(),
            full_messages: if opts.full_all { c.full_messages.clone() } else if opts.full && idx < 2 { c.full_messages } else { None },
        });
    }

    let project = ProjectInfo {
        name: project_root
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("project")
            .to_string(),
        root: project_root.to_string_lossy().to_string(),
    };

    Ok(SynthInput {
        project,
        branch: branch_name.to_string(),
        git: GitWindow {
            from_sha,
            to_sha,
            highlights: Vec::new(),
            added,
            changed,
            removed,
            authors,
        },
        conversations: output_convos,
        constraints: Constraints::default(),
    })
}

fn compute_branch_window(
    repo: &Repository,
    branch_name: &str,
    opts: &Options,
) -> Result<(String, String, Vec<String>, Vec<String>, Vec<String>, Vec<String>, DateTime<Utc>)> {
    // Determine to_sha
    let to_ref = opts.to.clone().unwrap_or_else(|| "HEAD".to_string());
    let to_oid = repo.revparse_single(&to_ref)?.id();

    // Determine base (since)
    let base_oid = if let Some(since) = &opts.since {
        repo.revparse_single(since)?.id()
    } else if let Some(trunk_ref) = &opts.trunk {
        let head_oid = repo.revparse_single("HEAD")?.id();
        let trunk_oid = repo.revparse_single(trunk_ref)?.id();
        repo.merge_base(head_oid, trunk_oid)?
    } else {
        // Resolve trunk (local or remote) among common names
        let head_oid = repo.revparse_single("HEAD")?.id();
        let trunk_oid = resolve_trunk_oid(repo).unwrap_or(head_oid);
        repo.merge_base(head_oid, trunk_oid)?
    };

    // Time of merge base
    let base_commit = repo.find_commit(base_oid)?;
    let mb_time = chrono::Utc.timestamp_opt(base_commit.time().seconds(), 0).single().ok_or_else(|| anyhow!("Invalid merge-base time"))?;
    log_cursor(&format!("branch window: head={} base={} trunk={:?}", repo.revparse_single("HEAD").ok().map(|o| o.id().to_string()).unwrap_or_default(), base_oid.to_string(), opts.trunk));

    // Compute file sets and authors between base..to
    let mut revwalk = repo.revwalk()?;
    revwalk.push(to_oid)?;
    revwalk.hide(base_oid)?;
    revwalk.set_sorting(Sort::TIME)?;

    let mut authors = BTreeSet::new();
    let mut added = HashSet::new();
    let mut changed = HashSet::new();
    let mut removed = HashSet::new();

    for oid_res in revwalk {
        let oid = oid_res?;
        let commit = repo.find_commit(oid)?;
        let tree = commit.tree()?;
        let parent_tree = if commit.parent_count() > 0 { Some(commit.parent(0)?.tree()?) } else { None };

        let mut diff_opts = DiffOptions::new();
        let mut diff = match parent_tree {
            Some(pt) => repo.diff_tree_to_tree(Some(&pt), Some(&tree), Some(&mut diff_opts))?,
            None => repo.diff_tree_to_tree(None, Some(&tree), Some(&mut diff_opts))?,
        };
        let mut find_opts = DiffFindOptions::new();
        find_opts.renames(true);
        diff.find_similar(Some(&mut find_opts))?;

        diff.foreach(
            &mut |delta, _| {
                use git2::Delta;
                match delta.status() {
                    Delta::Added => { if let Some(p) = delta.new_file().path() { added.insert(p.to_string_lossy().to_string()); } },
                    Delta::Deleted => { if let Some(p) = delta.old_file().path() { removed.insert(p.to_string_lossy().to_string()); } },
                    _ => {
                        if let Some(p) = delta.new_file().path() { changed.insert(p.to_string_lossy().to_string()); }
                    }
                }
                true
            },
            None,
            None,
            None,
        )?;

        let author = commit.author();
        let name = author.name().unwrap_or("Unknown");
        let email = author.email().unwrap_or("");
        authors.insert(format!("{} <{}>", name, email));
    }

    // Fallback: if nothing diverged (no files/authors), build a window from the last N commits on HEAD
    if added.is_empty() && changed.is_empty() && removed.is_empty() {
        log_cursor("git window empty; falling back to last 100 commits on HEAD");
        let mut revwalk2 = repo.revwalk()?;
        revwalk2.push(to_oid)?;
        revwalk2.set_sorting(Sort::TIME)?;
        let mut oldest: Option<git2::Oid> = None;
        let mut count = 0usize;
        for oid_res in revwalk2 {
            let oid = oid_res?;
            let commit = repo.find_commit(oid)?;
            let tree = commit.tree()?;
            let parent_tree = if commit.parent_count() > 0 { Some(commit.parent(0)?.tree()?) } else { None };

            let mut diff_opts = DiffOptions::new();
            let mut diff = match parent_tree {
                Some(pt) => repo.diff_tree_to_tree(Some(&pt), Some(&tree), Some(&mut diff_opts))?,
                None => repo.diff_tree_to_tree(None, Some(&tree), Some(&mut diff_opts))?,
            };
            let mut find_opts = DiffFindOptions::new();
            find_opts.renames(true);
            diff.find_similar(Some(&mut find_opts))?;

            diff.foreach(
                &mut |delta, _| {
                    use git2::Delta;
                    match delta.status() {
                        Delta::Added => { if let Some(p) = delta.new_file().path() { added.insert(p.to_string_lossy().to_string()); } },
                        Delta::Deleted => { if let Some(p) = delta.old_file().path() { removed.insert(p.to_string_lossy().to_string()); } },
                        _ => { if let Some(p) = delta.new_file().path() { changed.insert(p.to_string_lossy().to_string()); } }
                    }
                    true
                },
                None,
                None,
                None,
            )?;

            let author = commit.author();
            let name = author.name().unwrap_or("Unknown");
            let email = author.email().unwrap_or("");
            authors.insert(format!("{} <{}>", name, email));

            oldest = Some(oid);
            count += 1;
            if count >= 100 { break; }
        }

        let from_str = oldest.map(|o| o.to_string()).unwrap_or_else(|| base_oid.to_string());
        return Ok((
            from_str,
            to_oid.to_string(),
            added.into_iter().collect(),
            changed.into_iter().collect(),
            removed.into_iter().collect(),
            authors.into_iter().collect(),
            mb_time,
        ));
    }

    Ok((
        base_oid.to_string(),
        to_oid.to_string(),
        added.into_iter().collect(),
        changed.into_iter().collect(),
        removed.into_iter().collect(),
        authors.into_iter().collect(),
        mb_time,
    ))
}

fn resolve_trunk_oid(repo: &Repository) -> Option<git2::Oid> {
    let candidates = ["main", "master", "develop"];
    // Try local branches
    for name in candidates.iter() {
        if let Ok(obj) = repo.revparse_single(&format!("refs/heads/{}", name)) {
            return Some(obj.id());
        }
        if let Ok(obj) = repo.revparse_single(name) { // fallback
            return Some(obj.id());
        }
    }
    // Try remote tracking branches
    for name in candidates.iter() {
        if let Ok(obj) = repo.revparse_single(&format!("refs/remotes/origin/{}", name)) {
            return Some(obj.id());
        }
        if let Ok(obj) = repo.revparse_single(&format!("origin/{}", name)) {
            return Some(obj.id());
        }
    }
    None
}

fn discover_cursor_dbs(override_path: Option<&str>) -> Result<Vec<PathBuf>> {
    if let Some(p) = override_path {
        let pb = PathBuf::from(p);
        if pb.exists() { return Ok(vec![pb]); }
        return Err(anyhow!("cursor-db override not found: {}", p));
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    let home = dirs::home_dir().ok_or_else(|| anyhow!("Cannot resolve home directory"))?;

    #[cfg(target_os = "macos")]
    {
        let base = home.join("Library/Application Support");
        for product in ["Cursor", "Cursor Beta", "Code", "Code - Insiders"].iter() {
            let p = base.join(product).join("User/globalStorage/state.vscdb");
            if p.exists() { candidates.push(p); }
        }
        // Also scan workspaceStorage (per-workspace data)
        let ws = base.join("Cursor/User/workspaceStorage");
        if ws.exists() {
            if let Ok(rd) = ws.read_dir() {
                for entry in rd.flatten() {
                    let pp = entry.path().join("state.vscdb");
                    if pp.exists() { candidates.push(pp); }
                }
            }
        }
    }

    #[cfg(target_os = "linux")]
    {
        let base = home.join(".config");
        for product in ["Cursor", "cursor", "Code", "Code - Insiders"].iter() {
            let p = base.join(product).join("User/globalStorage/state.vscdb");
            if p.exists() { candidates.push(p); }
        }
        let ws = base.join("Cursor/User/workspaceStorage");
        if ws.exists() {
            if let Ok(rd) = ws.read_dir() {
                for entry in rd.flatten() {
                    let pp = entry.path().join("state.vscdb");
                    if pp.exists() { candidates.push(pp); }
                }
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        if let Some(roaming) = dirs::config_dir() { // e.g., C:\Users\user\AppData\Roaming
            for product in ["Cursor", "Code", "Code - Insiders"].iter() {
                let p = roaming.join(product).join("User/globalStorage/state.vscdb");
                if p.exists() { candidates.push(p); }
            }
            let ws = roaming.join("Cursor/User/workspaceStorage");
            if ws.exists() {
                if let Ok(rd) = ws.read_dir() {
                    for entry in rd.flatten() {
                        let pp = entry.path().join("state.vscdb");
                        if pp.exists() { candidates.push(pp); }
                    }
                }
            }
        }
    }

    if candidates.is_empty() {
        Err(anyhow!("No Cursor/VSCode state.vscdb databases found"))
    } else {
        Ok(candidates)
    }
}

fn open_db_readonly(path: &Path) -> Result<Connection> {
    // First attempt
    match Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY) {
        Ok(conn) => {
            conn.busy_timeout(Duration::from_millis(200)).ok();
            Ok(conn)
        }
        Err(e) => {
            // Retry once after short backoff if locked
            let msg = e.to_string();
            if msg.contains("database is locked") || msg.contains("busy") {
                thread::sleep(Duration::from_millis(250));
                let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
                    .context("Database is locked. Close Cursor and retry.")?;
                conn.busy_timeout(Duration::from_millis(200)).ok();
                Ok(conn)
            } else {
                Err(e.into())
            }
        }
    }
}

#[derive(Debug, Clone)]
struct ConversationCandidate {
    id: String,
    title: String,
    when: DateTime<Utc>,
    message_count: usize,
    ai_summary: String,
    key_decisions: Vec<String>,
    todos: Vec<String>,
    file_refs: Vec<String>,
    full_messages: Option<Vec<Message>>,
    workspace_path: Option<String>,
    relevance: f32,
}

fn extract_conversations_summary_first(
    conn: &Connection,
    project_root: &Path,
    branch_files: &[String],
) -> Result<Vec<ConversationCandidate>> {
    // Discover tables
    let mut stmt = conn.prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'")?;
    let table_names: Vec<String> = stmt
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let mut results: Vec<ConversationCandidate> = Vec::new();

    // Preferred path: Cursor stores data in a KV table named 'cursorDiskKV'
    if table_names.iter().any(|t| t == "cursorDiskKV") {
        log_cursor("using specialized extractor for cursorDiskKV");
        // Try a targeted query by relevantFiles first (DB-side filtering)
        if let Ok(mut v) = extract_from_cursor_disk_kv_by_relevant_files(conn, project_root, branch_files) {
            if !v.is_empty() { results.append(&mut v); }
        }
        // Also run the generic composerData scan as a fallback to catch other references
        if let Ok(mut v2) = extract_from_cursor_disk_kv(conn) { results.append(&mut v2); }
    }

    for tbl in table_names {
        let cols = table_columns(conn, &tbl)?;
        let cols_lower: HashSet<String> = cols.iter().map(|s| s.to_lowercase()).collect();

        // Heuristic 1: key/value store with JSON values
        if cols_lower.contains("key") && (cols_lower.contains("value") || cols_lower.contains("content")) {
            let key_col = find_column_case_insensitive(&cols, &["key"]).unwrap_or_else(|| "key".to_string());
            let val_col = find_column_case_insensitive(&cols, &["value", "content"]).unwrap_or_else(|| "value".to_string());
            let query = format!("SELECT {}, {} FROM {}", key_col, val_col, tbl);
            let mut st = conn.prepare(&query)?;
            let rows = st.query_map([], |row| {
                let vref = row.get_ref(1)?;
                let val: Option<String> = match vref {
                    ValueRef::Null => None,
                    ValueRef::Text(t) => Some(String::from_utf8_lossy(t).to_string()),
                    ValueRef::Blob(b) => Some(String::from_utf8_lossy(b).to_string()),
                    ValueRef::Integer(i) => Some(i.to_string()),
                    ValueRef::Real(f) => Some(f.to_string()),
                };
                Ok(val)
            })?;
            for r in rows {
                if let Some(v) = r? {
                    if let Ok(json) = serde_json::from_str::<JsonValue>(&v) {
                        collect_from_json_blob(&json, &mut results);
                    }
                }
            }
        }

        // Heuristic 2: obvious columns
        let has_id = cols_lower.contains("id");
        let has_title = cols_lower.contains("title") || cols_lower.contains("name");
        let has_updated = cols_lower.contains("updated") || cols_lower.contains("updated_at") || cols_lower.contains("timestamp") || cols_lower.contains("lastupdated");
        if has_id && has_title && has_updated {
            let ts_col = find_column_case_insensitive(&cols, &["updated_at", "lastupdated", "timestamp", "updated"]).unwrap();
            let title_col = find_column_case_insensitive(&cols, &["title", "name"]).unwrap();
            let guess_msg_col = find_column_case_insensitive(&cols, &["messages", "content", "body", "text"]);

            let q = if let Some(msgc) = guess_msg_col.as_ref() {
                format!("SELECT id, {}, {}, {} FROM {}", title_col, ts_col, msgc, tbl)
            } else {
                format!("SELECT id, {}, {} FROM {}", title_col, ts_col, tbl)
            };
            let mut st = conn.prepare(&q)?;
            let col_count = st.column_count();
            let rows = st.query_map([], |row| {
                // id
                let id: String = match row.get_ref(0)? {
                    ValueRef::Text(t) => String::from_utf8_lossy(t).to_string(),
                    ValueRef::Integer(i) => i.to_string(),
                    ValueRef::Null => "".into(),
                    ValueRef::Real(f) => f.to_string(),
                    ValueRef::Blob(b) => String::from_utf8_lossy(b).to_string(),
                };
                // title
                let title: String = match row.get_ref(1)? {
                    ValueRef::Null => "Untitled".into(),
                    ValueRef::Text(t) => String::from_utf8_lossy(t).to_string(),
                    ValueRef::Blob(b) => String::from_utf8_lossy(b).to_string(),
                    ValueRef::Integer(i) => i.to_string(),
                    ValueRef::Real(f) => f.to_string(),
                };
                // timestamp (robust parse)
                let ts_i64: i64 = match row.get_ref(2)? {
                    ValueRef::Null => 0,
                    ValueRef::Integer(i) => i,
                    ValueRef::Real(f) => f as i64,
                    ValueRef::Text(t) => String::from_utf8_lossy(t).parse::<i64>().unwrap_or(0),
                    ValueRef::Blob(b) => String::from_utf8_lossy(b).parse::<i64>().unwrap_or(0),
                };
                let when = ts_to_utc(ts_i64);
                // content/messages
                let content: Option<String> = if col_count > 3 {
                    match row.get_ref(3)? {
                        ValueRef::Null => None,
                        ValueRef::Text(t) => Some(String::from_utf8_lossy(t).to_string()),
                        ValueRef::Blob(b) => Some(String::from_utf8_lossy(b).to_string()),
                        ValueRef::Integer(i) => Some(i.to_string()),
                        ValueRef::Real(f) => Some(f.to_string()),
                    }
                } else { None };
                Ok((id, title, when, content))
            })?;
            for r in rows {
                let (id, title, when, content) = r?;
                let (ai_summary, files, msgs) = summarize_from_optional_content(&content);
                results.push(ConversationCandidate {
                    id,
                    title,
                    when,
                    message_count: msgs.as_ref().map(|m| m.len()).unwrap_or(0),
                    ai_summary,
                    key_decisions: Vec::new(),
                    todos: Vec::new(),
                    file_refs: files,
                    full_messages: msgs, // gate exposure behind --full later
                    workspace_path: None,
                    relevance: 0.0,
                });
            }
        }
    }

    // Deduplicate by id
    let mut seen = HashSet::new();
    results.retain(|c| seen.insert(c.id.clone()));
    Ok(results)
}

fn escape_json_str_for_like(s: &str) -> String {
    s.replace('"', "\\\"")
}

fn extract_from_cursor_disk_kv_by_relevant_files(
    conn: &Connection,
    project_root: &Path,
    branch_files: &[String],
) -> Result<Vec<ConversationCandidate>> {
    let project_root_str = project_root.to_string_lossy().to_string();
    let mut like_patterns: Vec<String> = Vec::new();

    // Match any relevantFiles under project root (absolute)
    let esc_root = escape_json_str_for_like(&project_root_str);
    like_patterns.push(format!("%\"relevantFiles\":[%\"{}%", esc_root));

    // For each branch file, match absolute and relative occurrences
    let mut count = 0usize;
    for rel in branch_files.iter() {
        if count >= 50 { break; }
        let rel_trim = rel.trim_start_matches("./");
        let abs_path = format!("{}/{}", project_root_str.trim_end_matches('/'), rel_trim);
        let esc_abs = escape_json_str_for_like(&abs_path);
        let esc_rel = escape_json_str_for_like(rel_trim);
        like_patterns.push(format!("%\"relevantFiles\":[%\"{}%", esc_abs));
        like_patterns.push(format!("%\"relevantFiles\":[%\"{}%", esc_rel));
        count += 1;
    }

    // Build SQL with dynamic ORs
    let mut sql = String::from(
        "SELECT key, value FROM cursorDiskKV \
         WHERE key LIKE 'composerData:%' \
           AND length(value) > ? \
           AND value LIKE '%\"relevantFiles\":[%'",
    );

    if !like_patterns.is_empty() {
        sql.push_str(" AND (");
        for (i, _pat) in like_patterns.iter().enumerate() {
            if i > 0 { sql.push_str(" OR "); }
            sql.push_str(" value LIKE ? ");
        }
        sql.push(')');
    }
    sql.push_str(" ORDER BY ROWID DESC LIMIT ?");

    let mut params: Vec<String> = Vec::new();
    // first param: min size threshold
    let min_size = 100usize;
    // Prepare statement
    let mut stmt = conn.prepare(&sql)?;

    // rusqlite needs concrete types; we'll bind as a vector of ToSql
    use rusqlite::ToSql;
    let mut values: Vec<&dyn ToSql> = Vec::new();
    values.push(&min_size);
    for pat in &like_patterns { params.push(pat.clone()); }
    for p in &params { values.push(p); }
    let limit_val: i64 = 2000;
    values.push(&limit_val);

    let mut rows = stmt.query(rusqlite::params_from_iter(values))?;
    let mut out: Vec<ConversationCandidate> = Vec::new();
    while let Some(row) = rows.next()? {
        let key: String = row.get(0)?;
        let val: String = row.get(1)?;
        let id = key.trim_start_matches("composerData:").to_string();
        if let Ok(json) = serde_json::from_str::<JsonValue>(&val) {
            if let Some(cc) = build_candidate_from_conversation_json(&id, &json, conn) {
                out.push(cc);
            }
        }
    }
    log_cursor(&format!("extract_by_relevant_files found {} items (patterns: {})", out.len(), like_patterns.len()));
    Ok(out)
}

fn extract_from_cursor_disk_kv(conn: &Connection) -> Result<Vec<ConversationCandidate>> {
    let sql = "SELECT key, value FROM cursorDiskKV WHERE key LIKE 'composerData:%' AND length(value) > 50 ORDER BY ROWID DESC LIMIT 2000";
    let mut st = conn.prepare(sql)?;
    let rows = st.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
    let mut out: Vec<ConversationCandidate> = Vec::new();
    for r in rows {
        let (key, val) = r?;
        let id = key.trim_start_matches("composerData:").to_string();
        if let Ok(json) = serde_json::from_str::<JsonValue>(&val) {
            if let Some(mut cc) = build_candidate_from_conversation_json(&id, &json, conn) {
                out.push(cc);
            }
        }
    }
    Ok(out)
}

fn build_candidate_from_conversation_json(id: &str, json: &JsonValue, conn: &Connection) -> Option<ConversationCandidate> {
    // Detect modern by presence of _v and fullConversationHeadersOnly
    let is_modern = json.get("_v").and_then(|v| v.as_i64()).is_some() && json.get("fullConversationHeadersOnly").is_some();

    let mut title = json.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let mut ai_summary = json
        .get("latestConversationSummary")
        .and_then(|v| v.get("summary")).and_then(|v| v.get("summary")).and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let mut when = Utc::now();
    let mut file_refs: HashSet<String> = HashSet::new();
    let mut key_decisions = Vec::new();
    let mut todos = Vec::new();
    let mut full_messages: Option<Vec<Message>> = None;
    let mut message_count = 0usize;

    if !is_modern {
        // Legacy format
        if let Some(arr) = json.get("conversation").and_then(|v| v.as_array()) {
            message_count = arr.len();
            let mut msgs: Vec<Message> = Vec::new();
            for item in arr {
                let role = item.get("type").and_then(|v| v.as_i64()).map(|t| if t == 1 {"user"} else {"assistant"}).unwrap_or("assistant").to_string();
                let text = item.get("text").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let files_vec = collect_files_from_message_json(item);
                for f in &files_vec { file_refs.insert(f.clone()); }
                let files = if files_vec.is_empty() { None } else { Some(files_vec) };
                msgs.push(Message { role, text, files });

                if let Some(ts) = item.get("timestamp").and_then(|v| v.as_str()) {
                    if let Ok(dt) = DateTime::parse_from_rfc3339(ts).map(|dt| dt.with_timezone(&Utc)) {
                        when = dt; // keep updating; last wins
                    }
                }
            }
            if ai_summary.is_empty() { ai_summary = synthesize_summary(&msgs); }
            if title.is_empty() { title = truncate(&ai_summary, 60); }
            full_messages = Some(msgs);
        }
        if let Some(files) = json.get("relevantFiles").and_then(|v| v.as_array()) {
            for f in files.iter().filter_map(|x| x.as_str()) { file_refs.insert(f.to_string()); }
        }
    } else {
        // Modern format: iterate headers, collect files from each bubble to improve matching
        let headers = json.get("fullConversationHeadersOnly").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        message_count = headers.len();
        if let Some(comp_id) = json.get("composerId").and_then(|v| v.as_str()) {
            // Cap number of bubbles to avoid excessive IO (e.g., 200)
            for header in headers.iter().take(200) {
                if let Some(bubble_id) = header.get("bubbleId").and_then(|v| v.as_str()) {
                    if let Some(bubble) = get_bubble_message(conn, comp_id, bubble_id) {
                        if let Some(ts) = bubble.get("timestamp").and_then(|v| v.as_str()) {
                            if let Ok(dt) = DateTime::parse_from_rfc3339(ts).map(|dt| dt.with_timezone(&Utc)) { if dt > when { when = dt; } }
                        }
                        if let Some(arr) = bubble.get("relevantFiles").and_then(|v| v.as_array()) { for f in arr.iter().filter_map(|x| x.as_str()) { file_refs.insert(f.to_string()); } }
                        if let Some(arr) = bubble.get("attachedFoldersNew").and_then(|v| v.as_array()) { for f in arr.iter().filter_map(|x| x.as_str()) { file_refs.insert(f.to_string()); } }
                        if let Some(ctx) = bubble.get("context").and_then(|v| v.get("fileSelections")).and_then(|v| v.as_array()) {
                            for sel in ctx { if let Some(fs) = sel.get("uri").and_then(|u| u.get("fsPath")).and_then(|v| v.as_str()) { file_refs.insert(fs.to_string()); } }
                        }
                    }
                }
            }
        }
        // Fallback title
        if title.is_empty() { title = json.get("text").and_then(|v| v.as_str()).unwrap_or("").chars().take(60).collect(); }
        if ai_summary.is_empty() { ai_summary = json.get("text").and_then(|v| v.as_str()).unwrap_or("").to_string(); }
        // Try to extract context file selections
        if let Some(ctx) = json.get("context").and_then(|v| v.get("fileSelections")).and_then(|v| v.as_array()) {
            for sel in ctx {
                if let Some(fs) = sel.get("uri").and_then(|u| u.get("fsPath")).and_then(|v| v.as_str()) { file_refs.insert(fs.to_string()); }
            }
        }
    }

    let files: Vec<String> = file_refs.into_iter().collect();
    Some(ConversationCandidate {
        id: id.to_string(),
        title,
        when,
        message_count,
        ai_summary,
        key_decisions,
        todos,
        file_refs: files,
        full_messages,
        workspace_path: None,
        relevance: 0.0,
    })
}

fn get_bubble_message(conn: &Connection, composer_id: &str, bubble_id: &str) -> Option<JsonValue> {
    let key = format!("bubbleId:{}:{}", composer_id, bubble_id);
    if let Ok(mut st) = conn.prepare("SELECT value FROM cursorDiskKV WHERE key = ?") {
        if let Ok(mut rows) = st.query([key]) {
            if let Ok(opt_row) = rows.next() {
                if let Some(row) = opt_row {
                    if let Ok(v) = row.get::<_, String>(0) {
                        if let Ok(json) = serde_json::from_str::<JsonValue>(&v) { return Some(json); }
                    }
                }
            }
        }
    }
    None
}

fn collect_files_from_message_json(item: &JsonValue) -> Vec<String> {
    let mut files = Vec::new();
    if let Some(arr) = item.get("relevantFiles").and_then(|v| v.as_array()) {
        for f in arr.iter().filter_map(|x| x.as_str()) { files.push(f.to_string()); }
    }
    if let Some(arr) = item.get("attachedFoldersNew").and_then(|v| v.as_array()) {
        for f in arr.iter().filter_map(|x| x.as_str()) { files.push(f.to_string()); }
    }
    // Also scan message text lightly for file-like paths
    if let Some(text) = item.get("text").and_then(|v| v.as_str()) {
        for p in extract_file_refs_text(text) { files.push(p); }
    }
    files
}

fn find_column_case_insensitive(cols: &[String], candidates: &[&str]) -> Option<String> {
    for cand in candidates {
        let lc = cand.to_lowercase();
        if let Some(found) = cols.iter().find(|c| c.to_lowercase() == lc) {
            return Some(found.clone());
        }
    }
    None
}

fn table_columns(conn: &Connection, table: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({})", table))?;
    let cols: Vec<String> = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(cols)
}

fn ts_to_utc(ts: i64) -> DateTime<Utc> {
    // Handle values which might be millis or seconds
    if ts > 10_000_000_000 { // likely ms
        let secs = ts / 1000;
        Utc.timestamp_opt(secs, 0).single().unwrap_or_else(|| Utc::now())
    } else {
        Utc.timestamp_opt(ts, 0).single().unwrap_or_else(|| Utc::now())
    }
}

fn summarize_from_optional_content(content: &Option<String>) -> (String, Vec<String>, Option<Vec<Message>>) {
    if let Some(c) = content {
        // Try parse as JSON array of messages
        if let Ok(json) = serde_json::from_str::<JsonValue>(c) {
            let mut msgs: Vec<Message> = Vec::new();
            if let Some(arr) = json.as_array() {
                for item in arr {
                    if let (Some(role), Some(text)) = (item.get("role").and_then(|v| v.as_str()), item.get("text").and_then(|v| v.as_str())) {
                        let files = item.get("files").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect());
                        msgs.push(Message { role: role.to_string(), text: text.to_string(), files });
                    }
                }
            }
            let files = extract_file_refs_from_messages(&msgs);
            let summary = synthesize_summary(&msgs);
            return (summary, files, Some(msgs));
        }

        // Fallback: treat as plain text blob
        let files = extract_file_refs_text(c);
        let summary = synthesize_summary_from_text(c);
        return (summary, files, None);
    }
    ("".to_string(), Vec::new(), None)
}

fn extract_file_refs_from_messages(msgs: &[Message]) -> Vec<String> {
    let mut set = HashSet::new();
    for m in msgs {
        for p in extract_file_refs_text(&m.text) { set.insert(p); }
        if let Some(fs) = &m.files { for f in fs { set.insert(f.clone()); } }
    }
    set.into_iter().collect()
}

fn extract_file_refs_text(text: &str) -> Vec<String> {
    // Simple path regex to capture /a/b/c.ext or a\\b\\c.ext
    let re = Regex::new(r"[A-Za-z0-9_./\\-]+\.[A-Za-z0-9]{1,10}").unwrap();
    let mut out = Vec::new();
    for m in re.find_iter(text) {
        let s = m.as_str().to_string();
        // skip urls
        if s.contains("://") { continue; }
        out.push(s);
    }
    out
}

fn synthesize_summary(msgs: &[Message]) -> String {
    if msgs.is_empty() { return String::new(); }
    let first = msgs.first().map(|m| m.text.as_str()).unwrap_or("");
    let last = msgs.last().map(|m| m.text.as_str()).unwrap_or("");
    format!("{} … {}", truncate(first, 160), truncate(last, 160))
}

fn synthesize_summary_from_text(text: &str) -> String {
    let t = text.replace('\n', " ");
    truncate(&t, 200)
}

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max { s.to_string() } else { format!("{}…", &s[..max]) }
}

fn rank_conversations(
    mut convos: Vec<ConversationCandidate>,
    branch_name: &str,
    branch_files: &HashSet<String>,
) -> Result<Vec<ConversationCandidate>> {
    // Prepare file token sets
    let mut branch_tokens: HashSet<String> = HashSet::new();
    for f in branch_files {
        if let Some(name) = Path::new(f).file_name().and_then(|s| s.to_str()) { branch_tokens.insert(name.to_string()); }
        if let Some(parent) = Path::new(f).parent().and_then(|p| p.to_str()) { branch_tokens.insert(parent.to_string()); }
    }

    let branch_name_tokens: HashSet<String> = branch_name
        .split(|c: char| c == '-' || c == '/' || c == '_' )
        .filter(|t| !t.is_empty())
        .map(|s| s.to_lowercase())
        .collect();

    // HEAD is now for recency decay
    let head_time = Utc::now();

    for c in convos.iter_mut() {
        // file overlap score: jaccard over basenames + dirs
        let mut convo_tokens: HashSet<String> = HashSet::new();
        for f in &c.file_refs {
            if let Some(name) = Path::new(f).file_name().and_then(|s| s.to_str()) { convo_tokens.insert(name.to_string()); }
            if let Some(parent) = Path::new(f).parent().and_then(|p| p.to_str()) { convo_tokens.insert(parent.to_string()); }
        }
        let inter: usize = convo_tokens.intersection(&branch_tokens).count();
        let union: usize = convo_tokens.union(&branch_tokens).count().max(1);
        let file_overlap = inter as f32 / union as f32;

        // recency boost: exponential decay from head
        let age_secs = (head_time - c.when).num_seconds().max(0) as f32;
        let recency = (-(age_secs / 86_400.0)).exp(); // per-day decay

        // branch name match
        let text = format!("{} {}", c.title, c.ai_summary).to_lowercase();
        let branch_match = branch_name_tokens.iter().any(|t| text.contains(t)) as i32 as f32;

        c.relevance = 0.5 * recency + 0.35 * file_overlap + 0.15 * branch_match;
    }

    convos.sort_by(|a, b| b.relevance.partial_cmp(&a.relevance).unwrap());

    // Optionally filter to merge_base recency if strict
    Ok(convos)
}

fn collect_from_json_blob(json: &JsonValue, out: &mut Vec<ConversationCandidate>) {
    match json {
        JsonValue::Array(arr) => {
            for v in arr { collect_from_json_blob(v, out); }
        }
        JsonValue::Object(map) => {
            // Detect a conversation-like object
            let id = map.get("id").and_then(|v| v.as_str()).or_else(|| map.get("conversationId").and_then(|v| v.as_str())).map(|s| s.to_string());
            let title = map.get("title").and_then(|v| v.as_str()).or_else(|| map.get("name").and_then(|v| v.as_str())).map(|s| s.to_string());
            let ts = map.get("updated_at").and_then(|v| v.as_i64())
                .or_else(|| map.get("updated").and_then(|v| v.as_i64()))
                .or_else(|| map.get("timestamp").and_then(|v| v.as_i64()))
                .unwrap_or(0);
            let when = ts_to_utc(ts);

            let mut messages: Vec<Message> = Vec::new();
            if let Some(msgs) = map.get("messages").and_then(|v| v.as_array()) {
                for m in msgs {
                    if let (Some(role), Some(text)) = (
                        m.get("role").and_then(|v| v.as_str()),
                        m.get("text").and_then(|v| v.as_str()),
                    ) {
                        let files = m.get("files").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect());
                        messages.push(Message { role: role.to_string(), text: text.to_string(), files });
                    }
                }
            }

            if let (Some(id), Some(title)) = (id, title) {
                let files = extract_file_refs_from_messages(&messages);
                let ai_summary = if !messages.is_empty() { synthesize_summary(&messages) } else { String::new() };
                out.push(ConversationCandidate {
                    id,
                    title,
                    when,
                    message_count: messages.len(),
                    ai_summary,
                    key_decisions: Vec::new(),
                    todos: Vec::new(),
                    file_refs: files,
                    full_messages: None,
                    workspace_path: map.get("workspacePath").and_then(|v| v.as_str()).map(|s| s.to_string()),
                    relevance: 0.0,
                });
            }

            // Recurse into nested fields to find conversations array
            for (_k, v) in map.iter() {
                collect_from_json_blob(v, out);
            }
        }
        _ => {}
    }
}
