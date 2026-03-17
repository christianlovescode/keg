use anyhow::{anyhow, Result};
use chrono::{DateTime, Utc};
use git2::{Commit, Repository, Time};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitHistoryAnalysis {
    pub commits: Vec<CommitInfo>,
    pub contributors: Vec<ContributorInfo>,
    pub file_changes: HashMap<String, FileChangeStats>,
    pub patterns: Vec<RepositoryPattern>,
    pub branch_divergence: Option<BranchDivergence>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommitInfo {
    pub sha: String,
    pub message: String,
    pub author: String,
    pub author_email: String,
    pub date: DateTime<Utc>,
    pub files_changed: Vec<String>,
    pub additions: usize,
    pub deletions: usize,
    pub diff_summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContributorInfo {
    pub name: String,
    pub email: String,
    pub commit_count: usize,
    pub lines_added: usize,
    pub lines_removed: usize,
    pub files_touched: HashSet<String>,
    pub expertise_areas: Vec<String>,
    pub recent_activity: bool,
}

use std::collections::HashSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileChangeStats {
    pub path: String,
    pub change_count: usize,
    pub contributors: HashSet<String>,
    pub last_modified: DateTime<Utc>,
    pub churn_level: String, // "low", "medium", "high"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepositoryPattern {
    pub pattern_type: String,
    pub description: String,
    pub files_involved: Vec<String>,
    pub severity: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BranchDivergence {
    pub current_branch: String,
    pub base_branch: String,
    pub commits_ahead: usize,
    pub commits_behind: usize,
    pub divergent_commits: Vec<CommitInfo>,
}

pub struct GitHistoryAnalyzer<'repo> {
    repo: &'repo Repository,
    max_commits: Option<usize>,
}

impl<'repo> GitHistoryAnalyzer<'repo> {
    pub fn new(repo: &'repo Repository) -> Self {
        GitHistoryAnalyzer {
            repo,
            max_commits: Some(1000), // Default limit
        }
    }

    pub fn with_commit_limit(mut self, limit: usize) -> Self {
        self.max_commits = Some(limit);
        self
    }

    pub fn analyze_history(&self, _task_description: &str) -> Result<GitHistoryAnalysis> {
        println!("📚 Analyzing git history...");

        let commits = self.get_commit_history()?;
        let contributors = self.analyze_contributors(&commits)?;
        let file_changes = self.analyze_file_changes(&commits)?;
        let patterns = self.identify_patterns(&commits, &file_changes)?;
        let branch_divergence = self.analyze_branch_divergence()?;

        println!("✅ Analyzed {} commits from {} contributors",
                 commits.len(), contributors.len());

        Ok(GitHistoryAnalysis {
            commits,
            contributors,
            file_changes,
            patterns,
            branch_divergence,
        })
    }

    fn get_commit_history(&self) -> Result<Vec<CommitInfo>> {
        let mut revwalk = self.repo.revwalk()?;
        revwalk.push_head()?;
        revwalk.set_sorting(git2::Sort::TIME)?;

        let mut commits = Vec::new();
        let limit = self.max_commits.unwrap_or(usize::MAX);

        for (i, oid) in revwalk.enumerate() {
            if i >= limit {
                break;
            }

            let oid = oid?;
            let commit = self.repo.find_commit(oid)?;

            if let Some(commit_info) = self.extract_commit_info(&commit)? {
                commits.push(commit_info);
            }
        }

        Ok(commits)
    }

    fn extract_commit_info(&self, commit: &Commit) -> Result<Option<CommitInfo>> {
        let sha = commit.id().to_string();
        let message = commit.message().unwrap_or("").to_string();
        let author = commit.author();
        let author_name = author.name().unwrap_or("Unknown").to_string();
        let author_email = author.email().unwrap_or("").to_string();

        let time = author.when();
        let date = self.git_time_to_datetime(time)?;

        // Get diff statistics
        let (files_changed, additions, deletions, diff_summary) =
            self.get_commit_diff_stats(commit)?;

        Ok(Some(CommitInfo {
            sha,
            message,
            author: author_name,
            author_email,
            date,
            files_changed,
            additions,
            deletions,
            diff_summary,
        }))
    }

    fn get_commit_diff_stats(&self, commit: &Commit) -> Result<(Vec<String>, usize, usize, String)> {
        let tree = commit.tree()?;
        let parent_tree = if commit.parent_count() > 0 {
            Some(commit.parent(0)?.tree()?)
        } else {
            None
        };

        let diff = if let Some(parent_tree) = parent_tree {
            self.repo.diff_tree_to_tree(Some(&parent_tree), Some(&tree), None)?
        } else {
            self.repo.diff_tree_to_tree(None, Some(&tree), None)?
        };

        let stats = diff.stats()?;
        let additions = stats.insertions();
        let deletions = stats.deletions();

        let mut files_changed = Vec::new();
        let mut diff_details: Vec<String> = Vec::new();

        diff.foreach(
            &mut |delta, _| {
                if let Some(path) = delta.new_file().path() {
                    files_changed.push(path.to_string_lossy().to_string());
                }
                true
            },
            None,
            None,
            Some(&mut |_delta, _hunk, _line| {
                // Collect hunk information for detailed diff
                true
            }),
        )?;

        // Generate a summary of the diff
        let diff_summary = if files_changed.len() <= 5 {
            format!("Modified: {}", files_changed.join(", "))
        } else {
            format!("Modified {} files including: {}",
                   files_changed.len(),
                   files_changed.iter().take(3).cloned().collect::<Vec<_>>().join(", "))
        };

        Ok((files_changed, additions, deletions, diff_summary))
    }

    fn git_time_to_datetime(&self, time: Time) -> Result<DateTime<Utc>> {
        use chrono::TimeZone;
        Ok(Utc.timestamp_opt(time.seconds(), 0)
            .single()
            .ok_or_else(|| anyhow!("Invalid git timestamp"))?)
    }

    fn analyze_contributors(&self, commits: &[CommitInfo]) -> Result<Vec<ContributorInfo>> {
        let mut contributor_map: HashMap<String, ContributorInfo> = HashMap::new();

        for commit in commits {
            let key = format!("{} <{}>", commit.author, commit.author_email);
            let contributor = contributor_map.entry(key.clone()).or_insert_with(|| {
                ContributorInfo {
                    name: commit.author.clone(),
                    email: commit.author_email.clone(),
                    commit_count: 0,
                    lines_added: 0,
                    lines_removed: 0,
                    files_touched: HashSet::new(),
                    expertise_areas: Vec::new(),
                    recent_activity: false,
                }
            });

            contributor.commit_count += 1;
            contributor.lines_added += commit.additions;
            contributor.lines_removed += commit.deletions;

            for file in &commit.files_changed {
                contributor.files_touched.insert(file.clone());
            }

            // Check if activity is recent (within last 30 days)
            let thirty_days_ago = Utc::now() - chrono::Duration::days(30);
            if commit.date > thirty_days_ago {
                contributor.recent_activity = true;
            }
        }

        // Identify expertise areas based on files touched
        for contributor in contributor_map.values_mut() {
            contributor.expertise_areas = self.identify_expertise_areas(&contributor.files_touched);
        }

        // Sort by commit count (most active first)
        let mut contributors: Vec<_> = contributor_map.into_values().collect();
        contributors.sort_by(|a, b| b.commit_count.cmp(&a.commit_count));

        Ok(contributors)
    }

    fn identify_expertise_areas(&self, files_touched: &HashSet<String>) -> Vec<String> {
        let mut areas = HashSet::new();

        for file in files_touched {
            // Identify areas based on file patterns
            if file.contains("auth") || file.contains("login") {
                areas.insert("Authentication".to_string());
            }
            if file.contains("api") || file.contains("endpoint") {
                areas.insert("API Development".to_string());
            }
            if file.contains("test") || file.ends_with(".test.") {
                areas.insert("Testing".to_string());
            }
            if file.contains("db") || file.contains("database") || file.contains("migration") {
                areas.insert("Database".to_string());
            }
            if file.contains("ui") || file.contains("component") || file.contains("view") {
                areas.insert("UI/Frontend".to_string());
            }
            if file.contains("config") || file.contains(".env") || file.contains("settings") {
                areas.insert("Configuration".to_string());
            }

            // Language-specific areas
            if file.ends_with(".rs") {
                areas.insert("Rust".to_string());
            }
            if file.ends_with(".js") || file.ends_with(".ts") {
                areas.insert("JavaScript/TypeScript".to_string());
            }
            if file.ends_with(".py") {
                areas.insert("Python".to_string());
            }
            if file.ends_with(".go") {
                areas.insert("Go".to_string());
            }
            if file.ends_with(".java") {
                areas.insert("Java".to_string());
            }
            if file.ends_with(".php") {
                areas.insert("PHP".to_string());
            }
            if file.ends_with(".html") {
                areas.insert("HTML".to_string());
            }
            if file.ends_with(".css") {
                areas.insert("CSS".to_string());
            }
            if file.ends_with(".sql") {
                areas.insert("SQL".to_string());
            }
            if file.ends_with(".yml") || file.ends_with(".yaml") {
                areas.insert("YAML".to_string());
            }
            if file.ends_with(".sh") {
                areas.insert("Shell".to_string());
            }
            if file.ends_with(".rb") {
                areas.insert("Ruby".to_string());
            }
           
        }

        areas.into_iter().collect()
    }

    fn analyze_file_changes(&self, commits: &[CommitInfo]) -> Result<HashMap<String, FileChangeStats>> {
        let mut file_stats: HashMap<String, FileChangeStats> = HashMap::new();

        for commit in commits {
            for file in &commit.files_changed {
                let stats = file_stats.entry(file.clone()).or_insert_with(|| {
                    FileChangeStats {
                        path: file.clone(),
                        change_count: 0,
                        contributors: HashSet::new(),
                        last_modified: commit.date,
                        churn_level: "low".to_string(),
                    }
                });

                stats.change_count += 1;
                stats.contributors.insert(commit.author.clone());

                if commit.date > stats.last_modified {
                    stats.last_modified = commit.date;
                }
            }
        }

        // Calculate churn levels
        let max_changes = file_stats.values().map(|s| s.change_count).max().unwrap_or(1);
        for stats in file_stats.values_mut() {
            stats.churn_level = if stats.change_count > max_changes / 2 {
                "high".to_string()
            } else if stats.change_count > max_changes / 4 {
                "medium".to_string()
            } else {
                "low".to_string()
            };
        }

        Ok(file_stats)
    }

    fn identify_patterns(&self, commits: &[CommitInfo], file_changes: &HashMap<String, FileChangeStats>) -> Result<Vec<RepositoryPattern>> {
        let mut patterns = Vec::new();

        // Identify high-churn files
        let high_churn_files: Vec<_> = file_changes
            .values()
            .filter(|stats| stats.churn_level == "high")
            .map(|stats| stats.path.clone())
            .collect();

        if !high_churn_files.is_empty() {
            patterns.push(RepositoryPattern {
                pattern_type: "High Churn".to_string(),
                description: format!("Files with high change frequency: {} files", high_churn_files.len()),
                files_involved: high_churn_files,
                severity: "warning".to_string(),
            });
        }

        // Identify frequently modified modules
        let mut module_changes: HashMap<String, usize> = HashMap::new();
        for (file, stats) in file_changes {
            if let Some(module) = self.extract_module_name(file) {
                *module_changes.entry(module).or_insert(0) += stats.change_count;
            }
        }

        if let Some((hot_module, change_count)) = module_changes.iter().max_by_key(|(_, count)| *count) {
            if *change_count > 10 {
                patterns.push(RepositoryPattern {
                    pattern_type: "Hot Module".to_string(),
                    description: format!("Module '{}' has {} changes - potential refactoring candidate", hot_module, change_count),
                    files_involved: file_changes.keys()
                        .filter(|f| f.contains(hot_module))
                        .cloned()
                        .collect(),
                    severity: "info".to_string(),
                });
            }
        }

        // Identify commit message patterns
        let mut message_patterns: HashMap<String, usize> = HashMap::new();
        for commit in commits {
            let first_word = commit.message.split_whitespace().next().unwrap_or("").to_lowercase();
            if !first_word.is_empty() {
                *message_patterns.entry(first_word).or_insert(0) += 1;
            }
        }

        if let Some((pattern, count)) = message_patterns.iter().max_by_key(|(_, count)| *count) {
            patterns.push(RepositoryPattern {
                pattern_type: "Commit Pattern".to_string(),
                description: format!("Most common commit type: '{}' ({}% of commits)",
                                   pattern, (*count * 100) / commits.len()),
                files_involved: Vec::new(),
                severity: "info".to_string(),
            });
        }

        Ok(patterns)
    }

    fn extract_module_name(&self, file_path: &str) -> Option<String> {
        let path_parts: Vec<&str> = file_path.split('/').collect();
        if path_parts.len() > 1 {
            Some(path_parts[path_parts.len() - 2].to_string())
        } else {
            None
        }
    }

    fn analyze_branch_divergence(&self) -> Result<Option<BranchDivergence>> {
        let head = self.repo.head()?;
        let current_branch = head.shorthand().unwrap_or("HEAD").to_string();

        // Try to find the main branch
        let main_branches = ["main", "master", "develop"];
        let mut base_branch = None;

        for branch_name in &main_branches {
            if let Ok(branch) = self.repo.find_branch(branch_name, git2::BranchType::Local) {
                if branch.name()? != Some(&current_branch) {
                    base_branch = Some(branch_name.to_string());
                    break;
                }
            }
        }

        if let Some(base_branch_name) = base_branch {
            // Calculate divergence - this is simplified
            // In a real implementation, you'd use git2's merge-base functionality
            Ok(Some(BranchDivergence {
                current_branch,
                base_branch: base_branch_name,
                commits_ahead: 0,  // Would calculate actual divergence
                commits_behind: 0, // Would calculate actual divergence
                divergent_commits: Vec::new(), // Would include actual divergent commits
            }))
        } else {
            Ok(None)
        }
    }

    pub fn format_history_summary(&self, analysis: &GitHistoryAnalysis, task: &str) -> String {
        let mut summary = String::new();

        summary.push_str(&format!("## Git History Analysis\n\n"));
        summary.push_str(&format!("**Repository Activity**: {} commits analyzed\n", analysis.commits.len()));
        summary.push_str(&format!("**Contributors**: {} active contributors\n\n", analysis.contributors.len()));

        // Top contributors
        summary.push_str("### Key Contributors\n");
        for contributor in analysis.contributors.iter().take(5) {
            summary.push_str(&format!(
                "- **{}** (@{}): {} commits, {} expertise areas: {}\n",
                contributor.name,
                contributor.email.split('@').next().unwrap_or("unknown"),
                contributor.commit_count,
                contributor.expertise_areas.len(),
                contributor.expertise_areas.join(", ")
            ));
        }

        // Patterns and recommendations
        if !analysis.patterns.is_empty() {
            summary.push_str("\n### Repository Patterns\n");
            for pattern in &analysis.patterns {
                summary.push_str(&format!("- **{}**: {}\n", pattern.pattern_type, pattern.description));
            }
        }

        summary.push_str(&format!("\n### Task-Specific Recommendations\n"));
        summary.push_str(&format!("For the task '{}', consider consulting:\n", task));

        // Find relevant contributors based on task keywords
        let task_lower = task.to_lowercase();
        for contributor in analysis.contributors.iter().take(3) {
            let relevant_areas: Vec<_> = contributor.expertise_areas.iter()
                .filter(|area| {
                    let area_lower = area.to_lowercase();
                    task_lower.contains(&area_lower) ||
                    area_lower.contains("api") && task_lower.contains("api") ||
                    area_lower.contains("auth") && task_lower.contains("auth")
                })
                .collect();

            if !relevant_areas.is_empty() {
                summary.push_str(&format!(
                    "- **{}**: Expert in {} (relevant to your task)\n",
                    contributor.name,
                    relevant_areas.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
                ));
            }
        }

        summary
    }
}