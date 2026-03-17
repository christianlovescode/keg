use anyhow::{Result, Context, anyhow};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Sha256, Digest};
use std::collections::{HashSet, HashMap};
use std::fs::{File, OpenOptions};
use std::io::{BufReader, BufRead, BufWriter, Write, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use git2::Repository;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LedgerEntry {
    pub ts: DateTime<Utc>,
    #[serde(default)]
    pub branch: String,
    pub source: String,
    pub kind: EntryKind,
    pub items: Vec<LedgerItem>,
    #[serde(default)]
    pub meta: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "lowercase")]
pub enum EntryKind {
    Todos,
    Decision,
    Bug,
    Notes,
}

impl EntryKind {
    pub fn priority(&self) -> u8 {
        match self {
            EntryKind::Todos => 1,
            EntryKind::Decision => 2,
            EntryKind::Bug => 3,
            EntryKind::Notes => 4,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LedgerItem {
    #[serde(default = "generate_id_default")]
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub files: Vec<String>,
}

fn generate_id_default() -> String {
    String::new()
}

impl LedgerItem {
    pub fn compute_id(&mut self) {
        if self.id.is_empty() {
            let mut hasher = Sha256::new();
            hasher.update(self.text.as_bytes());
            let result = hasher.finalize();
            self.id = format!("{:x}", result).chars().take(12).collect();
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct HandoffData {
    pub selected: Vec<SelectedItem>,
    pub stats: HandoffStats,
}

#[derive(Debug, Clone, Serialize)]
pub struct SelectedItem {
    pub kind: EntryKind,
    pub text: String,
    pub files: Vec<String>,
    pub ts: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct HandoffStats {
    pub total_lines: usize,
    pub skipped_lines: usize,
    pub deduped_count: usize,
}

pub struct LedgerReader {
    path: PathBuf,
    max_scan_bytes: usize,
    strict_branch: bool,
    wildcard_empty_branch: bool,
    current_branch: String,
    merge_base_time: Option<DateTime<Utc>>,
}

impl LedgerReader {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            max_scan_bytes: 2_097_152, // 2MB default
            strict_branch: false,
            wildcard_empty_branch: true,
            current_branch: String::new(),
            merge_base_time: None,
        }
    }

    pub fn with_branch_filter(
        mut self,
        current_branch: String,
        strict_branch: bool,
        merge_base_time: Option<DateTime<Utc>>,
    ) -> Self {
        self.current_branch = current_branch;
        self.strict_branch = strict_branch;
        self.merge_base_time = merge_base_time;
        self
    }

    pub fn with_scan_limit(mut self, max_bytes: usize) -> Self {
        self.max_scan_bytes = max_bytes;
        self
    }

    pub fn with_full_scan(mut self) -> Self {
        self.max_scan_bytes = usize::MAX;
        self
    }

    pub fn read_entries(&self) -> Result<(Vec<LedgerEntry>, HandoffStats)> {
        if !self.path.exists() {
            return Ok((Vec::new(), HandoffStats {
                total_lines: 0,
                skipped_lines: 0,
                deduped_count: 0,
            }));
        }

        let file = File::open(&self.path)?;
        let file_size = file.metadata()?.len() as usize;

        let mut reader = BufReader::new(file);

        // Seek to start position if file is larger than scan limit
        if file_size > self.max_scan_bytes && self.max_scan_bytes != usize::MAX {
            let start_pos = (file_size - self.max_scan_bytes) as u64;
            reader.seek(SeekFrom::Start(start_pos))?;
            // Read and discard partial line
            let mut _discard = String::new();
            reader.read_line(&mut _discard)?;
        }

        let mut entries = Vec::new();
        let mut total_lines = 0;
        let mut skipped_lines = 0;
        let mut seen_ids: HashSet<String> = HashSet::new();
        let mut deduped_count = 0;

        for line in reader.lines() {
            total_lines += 1;
            let line = match line {
                Ok(l) => l,
                Err(_) => {
                    skipped_lines += 1;
                    continue;
                }
            };

            if line.trim().is_empty() {
                continue;
            }

            let mut entry: LedgerEntry = match serde_json::from_str(&line) {
                Ok(e) => e,
                Err(_) => {
                    skipped_lines += 1;
                    continue;
                }
            };

            // Ensure all items have IDs
            for item in &mut entry.items {
                item.compute_id();
            }

            // Apply branch filter
            if !self.matches_branch_filter(&entry) {
                continue;
            }

            // Apply time filter
            if let Some(merge_base) = self.merge_base_time {
                if entry.ts < merge_base {
                    continue;
                }
            }

            entries.push(entry);
        }

        // Deduplicate by item ID, keeping the most recent
        let mut deduped_entries = Vec::new();
        let mut item_map: HashMap<String, (DateTime<Utc>, LedgerEntry, LedgerItem)> = HashMap::new();

        for entry in entries {
            for item in entry.items.clone() {
                let existing = item_map.get(&item.id);
                if existing.is_none() || existing.as_ref().unwrap().0 < entry.ts {
                    item_map.insert(item.id.clone(), (entry.ts, entry.clone(), item));
                } else {
                    deduped_count += 1;
                }
            }
        }

        // Reconstruct deduplicated entries
        let mut entry_groups: HashMap<(DateTime<Utc>, String, EntryKind), Vec<LedgerItem>> = HashMap::new();
        for (_id, (_ts, entry, item)) in item_map {
            let key = (entry.ts, entry.source.clone(), entry.kind.clone());
            entry_groups.entry(key).or_insert_with(Vec::new).push(item);
        }

        for ((ts, source, kind), items) in entry_groups {
            deduped_entries.push(LedgerEntry {
                ts,
                branch: self.current_branch.clone(),
                source,
                kind,
                items,
                meta: HashMap::new(),
            });
        }

        // Sort by timestamp (newest first)
        deduped_entries.sort_by(|a, b| b.ts.cmp(&a.ts));

        Ok((deduped_entries, HandoffStats {
            total_lines,
            skipped_lines,
            deduped_count,
        }))
    }

    fn matches_branch_filter(&self, entry: &LedgerEntry) -> bool {
        if self.strict_branch {
            entry.branch == self.current_branch
        } else {
            entry.branch == self.current_branch ||
            (entry.branch.is_empty() && self.wildcard_empty_branch)
        }
    }

    pub fn select_for_checkpoint(&self, entries: Vec<LedgerEntry>, file_overlap: HashSet<String>, full: bool) -> HandoffData {
        let max_total = if full { 50 } else { 6 };
        let mut selected = Vec::new();
        let mut seen_ids: HashSet<String> = HashSet::new();

        // Calculate relevance scores
        let mut scored_items: Vec<(f64, LedgerEntry, LedgerItem)> = Vec::new();

        for entry in entries {
            for item in entry.items.clone() {
                if seen_ids.contains(&item.id) {
                    continue;
                }
                seen_ids.insert(item.id.clone());

                let mut score = 0.0;

                // Priority by kind
                score += (5 - entry.kind.priority()) as f64 * 100.0;

                // Recency (exponential decay)
                let age_days = (Utc::now() - entry.ts).num_days() as f64;
                score += 50.0 * (-age_days / 7.0).exp();

                // File overlap
                if !item.files.is_empty() && !file_overlap.is_empty() {
                    let overlap_count = item.files.iter()
                        .filter(|f| {
                            let file_basename = Path::new(f).file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("");
                            file_overlap.contains(*f) || file_overlap.contains(file_basename)
                        })
                        .count();
                    score += overlap_count as f64 * 20.0;
                }

                scored_items.push((score, entry.clone(), item));
            }
        }

        // Sort by score (highest first)
        scored_items.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());

        // Select top items respecting kind limits
        let mut kind_counts: HashMap<EntryKind, usize> = HashMap::new();

        for (_, entry, item) in scored_items.iter().take(max_total * 2) {
            let kind_count = kind_counts.entry(entry.kind.clone()).or_insert(0);

            let kind_limit = match entry.kind {
                EntryKind::Todos => if full { 20 } else { 6 },
                EntryKind::Decision => if full { 10 } else { 3 },
                EntryKind::Bug => if full { 10 } else { 3 },
                EntryKind::Notes => if full { 10 } else { 3 },
            };

            if *kind_count >= kind_limit || selected.len() >= max_total {
                continue;
            }

            selected.push(SelectedItem {
                kind: entry.kind.clone(),
                text: item.text.clone(),
                files: item.files.clone(),
                ts: entry.ts,
            });

            *kind_count += 1;
        }

        HandoffData {
            selected,
            stats: HandoffStats {
                total_lines: 0,
                skipped_lines: 0,
                deduped_count: seen_ids.len(),
            },
        }
    }
}

pub struct LedgerWriter {
    path: PathBuf,
}

impl LedgerWriter {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn append_entry(&self, entry: &mut LedgerEntry) -> Result<()> {
        // Ensure all items have IDs
        for item in &mut entry.items {
            item.compute_id();
        }

        // Create parent directory if needed
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .context("Failed to open ledger file for writing")?;

        let mut writer = BufWriter::new(file);
        let json = serde_json::to_string(entry)?;
        writeln!(writer, "{}", json)?;
        writer.flush()?;

        Ok(())
    }
}

pub fn tail_ledger(path: &Path, n: usize, pretty: bool) -> Result<()> {
    if !path.exists() {
        return Err(anyhow!("Ledger file not found: {}", path.display()));
    }

    let reader = LedgerReader::new(path.to_path_buf()).with_full_scan();
    let (entries, stats) = reader.read_entries()?;

    if pretty {
        for entry in entries.iter().take(n) {
            println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
            println!("Time:   {}", entry.ts.format("%Y-%m-%d %H:%M:%S"));
            println!("Branch: {}", if entry.branch.is_empty() { "(any)" } else { &entry.branch });
            println!("Kind:   {:?}", entry.kind);
            println!("Source: {}", entry.source);
            if !entry.meta.is_empty() {
                println!("Meta:   {:?}", entry.meta);
            }
            println!("Items:  {} items", entry.items.len());
            for item in &entry.items {
                println!("  • {}", item.text);
                if !item.files.is_empty() {
                    println!("    Files: {}", item.files.join(", "));
                }
            }
            println!();
        }
    } else {
        println!("{:<20} {:<20} {:<10} {:<6} {:<10}", "Timestamp", "Branch", "Kind", "Items", "Source");
        println!("{}", "-".repeat(70));
        for entry in entries.iter().take(n) {
            println!(
                "{:<20} {:<20} {:<10} {:<6} {:<10}",
                entry.ts.format("%Y-%m-%d %H:%M"),
                if entry.branch.is_empty() { "(any)" } else { &entry.branch[..entry.branch.len().min(20)] },
                format!("{:?}", entry.kind),
                entry.items.len(),
                entry.source
            );
        }
    }

    if stats.skipped_lines > 0 {
        eprintln!("\n⚠️  Skipped {} malformed lines", stats.skipped_lines);
    }

    Ok(())
}

pub fn vacuum_ledger(path: &Path, drop_invalid: bool) -> Result<()> {
    if !path.exists() {
        return Err(anyhow!("Ledger file not found: {}", path.display()));
    }

    let reader = LedgerReader::new(path.to_path_buf()).with_full_scan();
    let (entries, stats) = reader.read_entries()?;

    // Create temp file
    let temp_path = path.with_extension("tmp");
    let temp_file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&temp_path)?;

    let mut writer = BufWriter::new(temp_file);

    // Write deduplicated entries
    let mut written_ids = HashSet::new();
    let mut kept_count = 0;

    for entry in entries {
        let mut new_entry = entry.clone();
        new_entry.items.retain(|item| {
            if written_ids.contains(&item.id) {
                false
            } else {
                written_ids.insert(item.id.clone());
                true
            }
        });

        if !new_entry.items.is_empty() {
            let json = serde_json::to_string(&new_entry)?;
            writeln!(writer, "{}", json)?;
            kept_count += 1;
        }
    }

    writer.flush()?;
    drop(writer);

    // Atomic rename
    std::fs::rename(&temp_path, path)?;

    println!("✅ Vacuum complete:");
    println!("  • Processed {} lines", stats.total_lines);
    println!("  • Kept {} entries", kept_count);
    println!("  • Removed {} duplicates", stats.deduped_count);
    if stats.skipped_lines > 0 {
        println!("  • {} invalid lines",
            if drop_invalid { "Dropped" } else { "Preserved" },
        );
        println!("    {}", stats.skipped_lines);
    }

    Ok(())
}

pub fn get_current_branch() -> Result<String> {
    let repo = Repository::open_from_env()?;
    let head = repo.head()?;

    if let Some(name) = head.shorthand() {
        Ok(name.to_string())
    } else {
        Ok(String::new())
    }
}

pub fn get_merge_base_time(repo: &Repository, trunk: Option<&str>) -> Result<Option<DateTime<Utc>>> {
    let head = repo.head()?.target()
        .ok_or_else(|| anyhow!("HEAD has no target"))?;

    let trunk_name = trunk.unwrap_or_else(|| {
        if repo.find_reference("refs/remotes/origin/main").is_ok() {
            "origin/main"
        } else if repo.find_reference("refs/remotes/origin/master").is_ok() {
            "origin/master"
        } else if repo.find_reference("refs/heads/main").is_ok() {
            "main"
        } else {
            "master"
        }
    });

    let trunk_ref = repo.revparse_single(trunk_name)?;
    let trunk_oid = trunk_ref.id();

    let merge_base = repo.merge_base(head, trunk_oid)?;
    let commit = repo.find_commit(merge_base)?;

    let timestamp = commit.time().seconds();
    let datetime = DateTime::<Utc>::from_timestamp(timestamp, 0)
        .ok_or_else(|| anyhow!("Invalid timestamp"))?;

    Ok(Some(datetime))
}