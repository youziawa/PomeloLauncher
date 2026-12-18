//! 整合包来源元数据与受保护用户路径的差量清理逻辑。

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct ModpackMeta {
    /// "modrinth" | "curseforge"
    pub source: String,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub slug: Option<String>,
    #[serde(default)]
    pub curse_mod_id: Option<i64>,
    #[serde(default)]
    pub version_id: Option<String>,
    #[serde(default)]
    pub version_number: Option<String>,
    #[serde(default)]
    pub curse_file_id: Option<i64>,
    #[serde(default)]
    pub pack_name: String,
    /// 整合包托管的相对路径列表（相对于实例游戏目录），差量更新时仅清理旧包中已移除的托管文件。
    #[serde(default)]
    pub managed_files: Vec<String>,
}

fn normalize_managed_rel(raw: &str) -> String {
    let mut s = raw.replace('\\', "/");
    loop {
        if let Some(rest) = s.strip_prefix('/') {
            s = rest.to_string();
        } else if let Some(rest) = s.strip_prefix("./") {
            s = rest.to_string();
        } else {
            break;
        }
    }
    s
}

/// 保护用户个人数据路径：整合包差量更新绝不删除存档、截图、日志、游戏选项与服务器列表。
pub fn is_protected_user_path(rel: &str) -> bool {
    let lower = normalize_managed_rel(rel).to_ascii_lowercase();
    lower.starts_with("saves/")
        || lower == "saves"
        || lower.starts_with("screenshots/")
        || lower == "screenshots"
        || lower.starts_with("logs/")
        || lower == "logs"
        || lower.starts_with("crash-reports/")
        || lower == "crash-reports"
        || lower == "options.txt"
        || lower == "optionsof.txt"
        || lower == "servers.dat"
}

/// 计算整合包差量更新中需要移除的旧托管文件（规范化路径，忽略大小写并跳过受保护用户数据）。
pub fn compute_modpack_removed_files(old_managed: &[String], new_managed: &[String]) -> Vec<String> {
    let new_set: HashSet<String> = new_managed
        .iter()
        .map(|s| normalize_managed_rel(s).to_ascii_lowercase())
        .collect();
    let mut removed = Vec::new();
    let mut seen = HashSet::new();
    for raw in old_managed {
        let norm = normalize_managed_rel(raw);
        if norm.is_empty() || is_protected_user_path(&norm) {
            continue;
        }
        let key = norm.to_ascii_lowercase();
        if !new_set.contains(&key) && seen.insert(key) {
            removed.push(norm);
        }
    }
    removed
}

/// 安全移除差量更新淘汰的旧托管文件，不越界且不删除受保护目录。
pub fn remove_managed_files(game_dir: &Path, removed: &[String]) -> usize {
    let mut count = 0usize;
    for rel in removed {
        if is_protected_user_path(rel) {
            continue;
        }
        let Ok(safe) = crate::mrpack::safe_rel(rel) else {
            continue;
        };
        let target = game_dir.join(&safe);
        if target.is_file() && std::fs::remove_file(&target).is_ok() {
            count += 1;
            let mut cur = target.parent();
            while let Some(dir) = cur {
                if dir == game_dir {
                    break;
                }
                if std::fs::remove_dir(dir).is_err() {
                    break;
                }
                cur = dir.parent();
            }
        }
    }
    count
}
