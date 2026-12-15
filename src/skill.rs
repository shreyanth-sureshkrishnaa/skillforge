use serde::Deserialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncState {
    Synced,
    Modified,
    CollectionOnly,
    GlobalOnly,
}

impl SyncState {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Synced => "SYNC",
            Self::Modified => "DIFF",
            Self::CollectionOnly => "VAULT",
            Self::GlobalOnly => "LOCAL",
        }
    }
}

#[derive(Debug, Deserialize, Default)]
struct Frontmatter {
    name: Option<String>,
    description: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SkillEntry {
    pub id: String,
    pub in_collection: bool,
    pub in_global: bool,
    pub is_symlink_global: bool,
    pub sync_state: SyncState,
    pub frontmatter_name: Option<String>,
    pub description: String,
    pub line_count: usize,
    pub warnings: Vec<String>,
    pub supporting_files: Vec<String>,
    pub preview_lines: Vec<String>,
    pub selected: bool,
}

pub fn is_valid_skill_slug(name: &str) -> bool {
    if name.is_empty() || name.len() > 64 {
        return false;
    }
    if name.starts_with('-') || name.ends_with('-') || name.contains("--") {
        return false;
    }
    name.chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn collect_skill_dirs(root: &Path) -> BTreeMap<String, PathBuf> {
    let mut map = BTreeMap::new();
    let Ok(entries) = fs::read_dir(root) else {
        return map;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir()
            && let Some(name) = path.file_name().and_then(|n| n.to_str())
            && !name.starts_with('.')
        {
            map.insert(name.to_string(), path);
        }
    }
    map
}

fn parse_skill_md(dir: &Path) -> (Option<String>, String, usize, Vec<String>, Vec<String>) {
    let skill_md = dir.join("SKILL.md");
    let mut warnings = Vec::new();

    if !skill_md.exists() {
        warnings.push("Missing SKILL.md".to_string());
        return (None, String::new(), 0, warnings, Vec::new());
    }

    let Ok(content) = fs::read_to_string(&skill_md) else {
        warnings.push("Unreadable SKILL.md".to_string());
        return (None, String::new(), 0, warnings, Vec::new());
    };

    let line_count = content.lines().count();
    if line_count > 500 {
        warnings.push(format!("SKILL.md is {line_count} lines (>500 recommended)"));
    }

    let mut fm_name = None;
    let mut description = String::new();
    let mut body_start_idx = 0;

    let lines: Vec<&str> = content.lines().collect();
    if lines.first().copied() == Some("---")
        && let Some(end_pos) = lines.iter().skip(1).position(|l| *l == "---")
    {
        let fm_block = lines[1..=end_pos].join("\n");
        if let Ok(parsed) = yaml_serde::from_str::<Frontmatter>(&fm_block) {
            fm_name = parsed.name;
            description = parsed.description.unwrap_or_default().trim().to_string();
        } else {
            warnings.push("Invalid YAML frontmatter".to_string());
        }
        body_start_idx = end_pos + 2;
    } else {
        warnings.push("Missing YAML frontmatter".to_string());
    }

    if description.is_empty() {
        warnings.push("Empty description".to_string());
    }

    let preview_lines = lines
        .into_iter()
        .skip(body_start_idx)
        .take(40)
        .map(|s| s.to_string())
        .collect();

    (fm_name, description, line_count, warnings, preview_lines)
}

fn list_supporting_files(dir: &Path) -> Vec<String> {
    let mut files = Vec::new();
    fn walk(base: &Path, current: &Path, out: &mut Vec<String>) {
        let Ok(entries) = fs::read_dir(current) else {
            return;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                walk(base, &p, out);
            } else if let Ok(rel) = p.strip_prefix(base) {
                let rel_str = rel.display().to_string();
                if rel_str != "SKILL.md" {
                    out.push(rel_str);
                }
            }
        }
    }
    walk(dir, dir, &mut files);
    files.sort();
    files
}

fn dir_fingerprint(dir: &Path) -> String {
    let mut acc = String::new();
    fn hash_walk(current: &Path, acc: &mut String) {
        let Ok(entries) = fs::read_dir(current) else {
            return;
        };
        let mut items: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        items.sort();
        for p in items {
            if let Ok(meta) = fs::symlink_metadata(&p) {
                let len = meta.len();
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                acc.push_str(&format!("{}:{len}:{mtime};", p.display()));
                if p.is_dir() && !meta.file_type().is_symlink() {
                    hash_walk(&p, acc);
                }
            }
        }
    }
    hash_walk(dir, &mut acc);
    acc
}

pub fn scan_skills(
    collection_dir: &Path,
    global_dir: &Path,
    previous_selection: &std::collections::BTreeSet<String>,
) -> Vec<SkillEntry> {
    let col_map = collect_skill_dirs(collection_dir);
    let glob_map = collect_skill_dirs(global_dir);

    let mut all_names = std::collections::BTreeSet::new();
    all_names.extend(col_map.keys().cloned());
    all_names.extend(glob_map.keys().cloned());

    let mut skills = Vec::new();
    for id in all_names {
        let in_collection = col_map.contains_key(&id);
        let in_global = glob_map.contains_key(&id);

        let is_symlink_global = glob_map
            .get(&id)
            .and_then(|p| fs::symlink_metadata(p).ok())
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false);

        let sync_state = match (in_collection, in_global) {
            (true, true) => {
                if is_symlink_global {
                    SyncState::Synced
                } else {
                    let c_fp = dir_fingerprint(&col_map[&id]);
                    let g_fp = dir_fingerprint(&glob_map[&id]);
                    if c_fp == g_fp {
                        SyncState::Synced
                    } else {
                        SyncState::Modified
                    }
                }
            }
            (true, false) => SyncState::CollectionOnly,
            (false, true) => SyncState::GlobalOnly,
            (false, false) => unreachable!(),
        };

        let primary_dir = col_map
            .get(&id)
            .or_else(|| glob_map.get(&id))
            .expect("skill exists in at least one side");

        let (fm_name, description, line_count, mut warnings, preview_lines) =
            parse_skill_md(primary_dir);

        if !is_valid_skill_slug(&id) {
            warnings.push("Slug should be lowercase [a-z0-9-] (<=64 chars)".to_string());
        }
        if let Some(ref name) = fm_name
            && name != &id
        {
            warnings.push(format!("Frontmatter name '{name}' != folder '{id}'"));
        }

        let supporting_files = list_supporting_files(primary_dir);

        skills.push(SkillEntry {
            selected: previous_selection.contains(&id),
            id,
            in_collection,
            in_global,
            is_symlink_global,
            sync_state,
            frontmatter_name: fm_name,
            description,
            line_count,
            warnings,
            supporting_files,
            preview_lines,
        });
    }

    skills
}