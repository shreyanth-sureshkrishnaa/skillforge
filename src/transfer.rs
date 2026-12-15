use crate::config::TransferMode;
use crate::skill::is_valid_skill_slug;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    DeployToGlobal,
    PullToCollection,
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    if !src.exists() {
        return Err(format!("Source does not exist: {}", src.display()));
    }
    if dst.exists() {
        fs::remove_dir_all(dst).map_err(|e| format!("Failed replacing {}: {e}", dst.display()))?;
    }
    fs::create_dir_all(dst).map_err(|e| format!("Failed creating {}: {e}", dst.display()))?;

    for entry in fs::read_dir(src).map_err(|e| format!("Failed reading {}: {e}", src.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        let meta = fs::symlink_metadata(&src_path).map_err(|e| e.to_string())?;

        if meta.file_type().is_symlink() {
            let target = fs::read_link(&src_path).map_err(|e| e.to_string())?;
            #[cfg(unix)]
            std::os::unix::fs::symlink(&target, &dst_path).map_err(|e| e.to_string())?;
        } else if meta.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else {
            fs::copy(&src_path, &dst_path).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn link_dir(src: &Path, dst: &Path) -> Result<(), String> {
    if !src.exists() {
        return Err(format!("Source does not exist: {}", src.display()));
    }
    if let Ok(meta) = fs::symlink_metadata(dst) {
        if meta.file_type().is_symlink() || meta.is_file() {
            fs::remove_file(dst).map_err(|e| format!("Failed removing link {}: {e}", dst.display()))?;
        } else if meta.is_dir() {
            fs::remove_dir_all(dst)
                .map_err(|e| format!("Failed removing dir {}: {e}", dst.display()))?;
        }
    }
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(src, dst).map_err(|e| format!("Symlink failed: {e}"))?;
    #[cfg(not(unix))]
    copy_dir_recursive(src, dst)?;
    Ok(())
}

pub fn transfer_skill(
    skill_id: &str,
    collection_dir: &Path,
    global_dir: &Path,
    direction: Direction,
    mode: TransferMode,
) -> Result<String, String> {
    fs::create_dir_all(collection_dir).map_err(|e| e.to_string())?;
    fs::create_dir_all(global_dir).map_err(|e| e.to_string())?;

    let (src, dst, action_label) = match direction {
        Direction::DeployToGlobal => (
            collection_dir.join(skill_id),
            global_dir.join(skill_id),
            "Deployed",
        ),
        Direction::PullToCollection => (
            global_dir.join(skill_id),
            collection_dir.join(skill_id),
            "Pulled",
        ),
    };

    match mode {
        TransferMode::Copy => copy_dir_recursive(&src, &dst)?,
        TransferMode::Symlink => link_dir(&src, &dst)?,
    }

    Ok(format!("{action_label} '{skill_id}' ({})", mode.label()))
}

pub fn remove_from_global(skill_id: &str, global_dir: &Path) -> Result<(), String> {
    let target = global_dir.join(skill_id);
    let Ok(meta) = fs::symlink_metadata(&target) else {
        return Err(format!("'{skill_id}' is not in global"));
    };

    if meta.file_type().is_symlink() || meta.is_file() {
        fs::remove_file(&target).map_err(|e| format!("Failed unlinking {skill_id}: {e}"))?;
    } else if meta.is_dir() {
        fs::remove_dir_all(&target).map_err(|e| format!("Failed removing {skill_id}: {e}"))?;
    }
    Ok(())
}

pub fn create_skill_scaffold(
    target_dir: &Path,
    slug: &str,
    description: &str,
) -> Result<PathBuf, String> {
    if !is_valid_skill_slug(slug) {
        return Err("Slug must be lowercase [a-z0-9-], <=64 chars, no edge/double '-'".into());
    }

    let skill_dir = target_dir.join(slug);
    if skill_dir.exists() {
        return Err(format!("Skill '{}' already exists", skill_dir.display()));
    }

    fs::create_dir_all(skill_dir.join("references")).map_err(|e| e.to_string())?;

    let desc = if description.trim().is_empty() {
        "Describe when OpenCode should activate this skill."
    } else {
        description.trim()
    };

    let template = format!(
        "---\nname: {slug}\ndescription: {desc}\n---\n\n# {slug}\n\nConcise instructions for OpenCode go here.\n"
    );

    fs::write(skill_dir.join("SKILL.md"), template).map_err(|e| e.to_string())?;
    Ok(skill_dir)
}