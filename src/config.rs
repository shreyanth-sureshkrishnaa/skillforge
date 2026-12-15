use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TransferMode {
    Copy,
    Symlink,
}

impl TransferMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::Copy => Self::Symlink,
            Self::Symlink => Self::Copy,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Copy => "copy",
            Self::Symlink => "symlink",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub global_skills_dir: PathBuf,
    pub collection_dir: PathBuf,
    pub transfer_mode: TransferMode,
}

impl Default for AppConfig {
    fn default() -> Self {
        let home = home_dir();
        Self {
            global_skills_dir: home.join(".config/opencode/skills"),
            collection_dir: home.join("skills"),
            transfer_mode: TransferMode::Copy,
        }
    }
}

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn expand_tilde(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("~/") {
        home_dir().join(rest)
    } else if trimmed == "~" {
        home_dir()
    } else {
        PathBuf::from(trimmed)
    }
}

pub fn compact_path(path: &Path) -> String {
    let home = home_dir();
    if let Ok(rel) = path.strip_prefix(&home) {
        if rel.as_os_str().is_empty() {
            "~".to_string()
        } else {
            format!("~/{}", rel.display())
        }
    } else {
        path.display().to_string()
    }
}

impl AppConfig {
    pub fn config_path() -> PathBuf {
        home_dir().join(".config/skillforge/config.toml")
    }

    pub fn load_existing() -> Result<Option<Self>, String> {
        let path = Self::config_path();
        if !path.exists() {
            return Ok(None);
        }
        let raw = fs::read_to_string(&path)
            .map_err(|e| format!("Failed reading config: {e}"))?;
        let cfg: Self =
            toml::from_str(&raw).map_err(|e| format!("Invalid config.toml: {e}"))?;
        Ok(Some(cfg))
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating config dir: {e}"))?;
        }
        let encoded =
            toml::to_string_pretty(self).map_err(|e| format!("Failed serializing config: {e}"))?;
        fs::write(&path, encoded).map_err(|e| format!("Failed writing config: {e}"))?;
        Ok(())
    }

    /// Scans common locations for existing skill folders to offer as quick picks on first boot.
    pub fn discover_candidate_libraries() -> Vec<(PathBuf, usize)> {
        let home = home_dir();
        let candidates = [
            home.join("skills"),
            home.join("agent-skills"),
            home.join(".skills"),
            home.join(".agents/skills"),
            home.join(".claude/skills"),
            home.join("Projects/skills"),
            home.join("Documents/skills"),
            home.join(".local/share/opencode-skill-collection"),
        ];

        let mut results = Vec::new();
        for dir in candidates {
            let count = count_skill_folders(&dir);
            if dir.exists() || dir == home.join("skills") {
                results.push((dir, count));
            }
        }
        results
    }
}

fn count_skill_folders(dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|e| {
            let p = e.path();
            p.is_dir() && p.join("SKILL.md").exists()
        })
        .count()
}