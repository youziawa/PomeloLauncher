//! 跨平台目录联接（Windows Junction / Unix Symlink）与目录树合并复制工具。

use crate::error::Result;
use std::path::Path;

pub(crate) const fn shared_link_names() -> [&'static str; 4] {
    ["mods", "resourcepacks", "shaderpacks", "config"]
}

pub(crate) fn copy_tree_skip_links(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)?.flatten() {
        let p = entry.path();
        if is_reparse(&p) {
            continue;
        }
        let target = dst.join(entry.file_name());
        if p.is_dir() {
            copy_tree_skip_links(&p, &target)?;
        } else if p.is_file() {
            std::fs::copy(&p, &target)?;
        }
    }
    Ok(())
}

pub(crate) fn merge_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    if !from.exists() || is_reparse(from) {
        return Ok(());
    }
    if !to.exists() {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        return std::fs::rename(from, to);
    }
    if from.is_dir() {
        for entry in std::fs::read_dir(from)?.flatten() {
            merge_tree(&entry.path(), &to.join(entry.file_name()))?;
        }
        if dir_empty(from) {
            let _ = std::fs::remove_dir(from);
        }
    }
    Ok(())
}

pub(crate) fn dir_empty(path: &Path) -> bool {
    std::fs::read_dir(path)
        .map(|mut it| it.next().is_none())
        .unwrap_or(false)
}

pub fn is_reparse(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        path.symlink_metadata()
            .map(|m| m.file_attributes() & 0x400 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        path.symlink_metadata()
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
    }
}

pub(crate) fn ensure_shared_link(link: &Path, target: &Path) -> std::io::Result<()> {
    if is_reparse(link)
        || link
            .symlink_metadata()
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
    {
        return Ok(());
    }
    if link.exists() {
        if link.is_dir() && dir_empty(link) {
            std::fs::remove_dir(link)?;
        } else {
            return Ok(());
        }
    }
    if let Some(parent) = link.parent() {
        std::fs::create_dir_all(parent)?;
    }
    link_dir(link, target)
}

fn link_dir(link: &Path, target: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .creation_flags(0x0800_0000)
            .status()?;
        if status.success() {
            Ok(())
        } else {
            Err(std::io::Error::other("无法建立目录联接"))
        }
    }
    #[cfg(not(windows))]
    {
        std::os::unix::fs::symlink(target, link)
    }
}

pub fn ensure_dir(path: &Path) -> Result<()> {
    std::fs::create_dir_all(path)?;
    Ok(())
}
