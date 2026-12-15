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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffDirection {
    LibraryNewer,
    GlobalNewer,
    Diverged,
}

#[derive(Debug, Clone)]
pub struct SkillEntry {
    pub id: String,
    pub in_collection: bool,
    pub in_global: bool,
    pub is_symlink_global: bool,
    pub sync_state: SyncState,
    pub diff_direction: Option<DiffDirection>,
    pub collection_path: Option<PathBuf>,
    pub global_path: Option<PathBuf>,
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

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn dir_fingerprint(dir: &Path) -> (String, u64) {
    let mut acc = String::new();
    let mut latest_mtime: u64 = 0;

    fn hash_walk(base: &Path, current: &Path, acc: &mut String, latest_mtime: &mut u64) {
        let Ok(entries) = fs::read_dir(current) else {
            return;
        };
        let mut items: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        items.sort();
        for p in items {
            let rel = p.strip_prefix(base).unwrap_or(&p);
            if let Ok(meta) = fs::symlink_metadata(&p) {
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                if mtime > *latest_mtime {
                    *latest_mtime = mtime;
                }
                if meta.file_type().is_symlink() {
                    let target = fs::read_link(&p)
                        .map(|t| t.display().to_string())
                        .unwrap_or_default();
                    acc.push_str(&format!("L:{}:{target};", rel.display()));
                } else if p.is_dir() {
                    acc.push_str(&format!("D:{};", rel.display()));
                    hash_walk(base, &p, acc, latest_mtime);
                } else {
                    let len = meta.len();
                    let content_hash = fs::read(&p).map(|b| fnv1a_64(&b)).unwrap_or(0);
                    acc.push_str(&format!("F:{}:{len}:{content_hash:016x};", rel.display()));
                }
            }
        }
    }

    hash_walk(dir, dir, &mut acc, &mut latest_mtime);
    (acc, latest_mtime)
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

        let (sync_state, diff_direction) = match (in_collection, in_global) {
            (true, true) => {
                if is_symlink_global {
                    (SyncState::Synced, None)
                } else {
                    let (c_fp, c_mtime) = dir_fingerprint(&col_map[&id]);
                    let (g_fp, g_mtime) = dir_fingerprint(&glob_map[&id]);
                    if c_fp == g_fp {
                        (SyncState::Synced, None)
                    } else {
                        let dir = if c_mtime > g_mtime {
                            DiffDirection::LibraryNewer
                        } else if g_mtime > c_mtime {
                            DiffDirection::GlobalNewer
                        } else {
                            DiffDirection::Diverged
                        };
                        (SyncState::Modified, Some(dir))
                    }
                }
            }
            (true, false) => (SyncState::CollectionOnly, None),
            (false, true) => (SyncState::GlobalOnly, None),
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
            collection_path: col_map.get(&id).cloned(),
            global_path: glob_map.get(&id).cloned(),
            id,
            in_collection,
            in_global,
            is_symlink_global,
            sync_state,
            diff_direction,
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_test_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("skillforge_test_{label}_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn slug_validation_rules() {
        assert!(is_valid_skill_slug("my-skill-1"));
        assert!(!is_valid_skill_slug(""));
        assert!(!is_valid_skill_slug("-leading"));
        assert!(!is_valid_skill_slug("trailing-"));
        assert!(!is_valid_skill_slug("double--dash"));
        assert!(!is_valid_skill_slug("UpperCase"));
    }

    #[test]
    fn fingerprint_matches_identical_dirs_across_locations() {
        let root = temp_test_dir("fp");
        let a = root.join("lib/demo");
        let b = root.join("glob/demo");
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        fs::write(a.join("SKILL.md"), "---\nname: demo\ndescription: hi\n---\nBody\n").unwrap();
        fs::write(b.join("SKILL.md"), "---\nname: demo\ndescription: hi\n---\nBody\n").unwrap();

        let (fp_a, _) = dir_fingerprint(&a);
        let (fp_b, _) = dir_fingerprint(&b);
        assert_eq!(fp_a, fp_b);

        fs::write(b.join("SKILL.md"), "---\nname: demo\ndescription: changed\n---\nBody\n").unwrap();
        let (fp_b2, _) = dir_fingerprint(&b);
        assert_ne!(fp_a, fp_b2);

        let _ = fs::remove_dir_all(&root);
    }
}