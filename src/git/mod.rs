use anyhow::{anyhow, Result};
use git2::Repository;
use sha2::{Digest, Sha256};
use std::path::Path;

pub mod history;

pub struct GitRepo {
    pub repo: Repository,
    pub repo_id: String,
}

impl GitRepo {
    pub fn open_current_dir() -> Result<Self> {
        let current_dir = std::env::current_dir()?;
        Self::open(&current_dir)
    }

    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self> {
        let repo = Repository::open(&path)
            .map_err(|_| anyhow!("Error: Not a git repository. Run in a repo with .git/."))?;

        let repo_path = repo.path().to_path_buf();
        let repo_id = Self::calculate_repo_id(&repo_path)?;

        Ok(GitRepo { repo, repo_id })
    }

    fn calculate_repo_id<P: AsRef<Path>>(repo_path: P) -> Result<String> {
        let canonical_path = repo_path.as_ref().canonicalize()?;
        let path_str = canonical_path.to_string_lossy();

        let mut hasher = Sha256::new();
        hasher.update(path_str.as_bytes());
        let hash = hasher.finalize();

        Ok(format!("{:x}", hash))
    }

    pub fn get_current_branch(&self) -> Result<String> {
        let head = self.repo.head()?;
        if let Some(branch_name) = head.shorthand() {
            Ok(branch_name.to_string())
        } else {
            Ok("HEAD".to_string())
        }
    }

    pub fn get_repo_root(&self) -> Result<String> {
        let workdir = self.repo.workdir()
            .ok_or_else(|| anyhow!("Repository has no working directory"))?;
        Ok(workdir.to_string_lossy().to_string())
    }
}

pub fn validate_git_repo() -> Result<GitRepo> {
    GitRepo::open_current_dir()
}