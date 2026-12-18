//! 原生库（natives）JAR 解压与路径穿越防护。

use crate::error::{DlError, DlResult};
use std::path::Path;

/// 解压 natives（跳过 META-INF、排除规则命中项），拒绝路径穿越。
pub fn extract_natives(jar: &Path, out_dir: &Path, excludes: &[String]) -> DlResult<()> {
    std::fs::create_dir_all(out_dir)?;
    let file = std::fs::File::open(jar)?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| DlError::Zip(e.to_string()))?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| DlError::Zip(e.to_string()))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_string();
        if name.starts_with("META-INF/") {
            continue;
        }
        if excludes.iter().any(|ex| name.starts_with(ex)) {
            continue;
        }
        if name.starts_with("__MACOSX") || name.contains("/.") {
            continue;
        }
        let Some(enclosed) = entry.enclosed_name() else { continue };
        let dest = out_dir.join(enclosed);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = std::fs::File::create(&dest)?;
        std::io::copy(&mut entry, &mut out)?;
    }
    Ok(())
}
