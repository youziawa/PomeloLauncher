//! 整合包导出（Modrinth `.mrpack` formatVersion 1）与启动脚本导出（.bat / .sh）。

use crate::error::{PomeloError, Result};
use crate::instance::{is_reparse, Instance};
use serde_json::json;
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;

/// 按公开 Modrinth `.mrpack` 规范打包 `modrinth.index.json` + `overrides/`。
pub fn export_mrpack(
    inst: &Instance,
    game_dir: &Path,
    dest_zip: &Path,
    include_dirs: &[&str],
) -> Result<usize> {
    if let Some(parent) = dest_zip.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut deps = HashMap::new();
    deps.insert("minecraft".to_string(), inst.mc_version.clone());
    if let Some(lv) = inst.loader_version.as_deref().filter(|s| !s.is_empty()) {
        let key = match inst.loader.as_str() {
            "fabric" => Some("fabric-loader"),
            "quilt" => Some("quilt-loader"),
            "forge" => Some("forge"),
            "neoforge" => Some("neoforge"),
            _ => None,
        };
        if let Some(k) = key {
            deps.insert(k.to_string(), lv.to_string());
        }
    }

    let index = json!({
        "formatVersion": 1,
        "game": "minecraft",
        "versionId": "1.0.0",
        "name": inst.name,
        "summary": format!("Exported by PomeloLauncher ({})", inst.mc_version),
        "dependencies": deps,
        "files": []
    });

    let file = std::fs::File::create(dest_zip)?;
    let mut zip = zip::ZipWriter::new(file);
    let opt = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    zip.start_file("modrinth.index.json", opt)
        .map_err(|e| PomeloError::Verify(e.to_string()))?;
    zip.write_all(&serde_json::to_vec_pretty(&index)?)?;

    let mut count = 0usize;
    for sub in include_dirs {
        let src = game_dir.join(sub);
        if !src.is_dir() || is_reparse(&src) {
            continue;
        }
        count += write_dir_to_zip(&mut zip, &src, &format!("overrides/{sub}"), opt)?;
    }
    for extra in ["options.txt", "servers.dat"] {
        let f = game_dir.join(extra);
        if f.is_file() {
            zip.start_file(format!("overrides/{extra}"), opt)
                .map_err(|e| PomeloError::Verify(e.to_string()))?;
            zip.write_all(&std::fs::read(&f)?)?;
            count += 1;
        }
    }
    zip.finish().map_err(|e| PomeloError::Verify(e.to_string()))?;
    Ok(count)
}

fn write_dir_to_zip<W: Write + std::io::Seek>(
    zip: &mut zip::ZipWriter<W>,
    dir: &Path,
    prefix: &str,
    opt: zip::write::SimpleFileOptions,
) -> Result<usize> {
    let mut count = 0usize;
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let p = entry.path();
        if is_reparse(&p) {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let rel = format!("{prefix}/{name}");
        if p.is_dir() {
            count += write_dir_to_zip(zip, &p, &rel, opt)?;
        } else if p.is_file() {
            zip.start_file(rel, opt)
                .map_err(|e| PomeloError::Verify(e.to_string()))?;
            zip.write_all(&std::fs::read(&p)?)?;
            count += 1;
        }
    }
    Ok(count)
}

/// 生成可独立运行的启动脚本（自动替换访问令牌为占位符）。
pub fn format_launch_script(java: &Path, args: &[String], game_dir: &Path, windows: bool) -> String {
    let mut sanitized = Vec::with_capacity(args.len());
    let mut mask_next = false;
    for a in args {
        if mask_next {
            sanitized.push("<YOUR_ACCESS_TOKEN>".to_string());
            mask_next = false;
            continue;
        }
        if a == "--accessToken" {
            mask_next = true;
        }
        sanitized.push(a.clone());
    }

    if windows {
        let quote = |s: &str| format!("\"{}\"", s.replace('"', "\\\""));
        let cmd = std::iter::once(quote(&java.display().to_string()))
            .chain(sanitized.iter().map(|s| quote(s)))
            .collect::<Vec<_>>()
            .join(" ");
        format!(
            "@echo off\r\nchcp 65001 >nul\r\ncd /d {}\r\n{}\r\npause\r\n",
            quote(&game_dir.display().to_string()),
            cmd
        )
    } else {
        let quote = |s: &str| format!("'{}'", s.replace('\'', "'\\''"));
        let cmd = std::iter::once(quote(&java.display().to_string()))
            .chain(sanitized.iter().map(|s| quote(s)))
            .collect::<Vec<_>>()
            .join(" ");
        format!(
            "#!/usr/bin/env bash\nset -euo pipefail\ncd {}\nexec {}\n",
            quote(&game_dir.display().to_string()),
            cmd
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::Instance;

    #[test]
    fn exports_valid_mrpack_and_redacts_launch_script() {
        let root = std::env::temp_dir().join(format!("pomelo-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let game = root.join("game");
        std::fs::create_dir_all(game.join("mods")).unwrap();
        std::fs::write(game.join("mods").join("demo.jar"), b"abc").unwrap();

        let inst = Instance {
            id: "pack1".into(),
            name: "柚子整合包".into(),
            mc_version: "1.21.4".into(),
            loader: "fabric".into(),
            loader_version: Some("0.16.9".into()),
            created_at: "2026-01-01 00:00".into(),
            memory_mb: 4096,
            java_path: None,
            installed: true,
            last_played: None,
            launch_version: None,
            uses_global: true,
            isolation: "full".into(),
            custom_game_dir: None,
            favorite: false,
            tag: None,
            play_time_secs: 0,
            gc: None,
            jvm_args: None,
            window_width: None,
            window_height: None,
            fullscreen: false,
            auto_server: None,
            auto_memory: None,
            version_isolated_layout: true,
            last_account_id: None,
            modpack: None,
        };
        let out_zip = root.join("out.mrpack");
        let n = export_mrpack(&inst, &game, &out_zip, &["mods"]).unwrap();
        assert_eq!(n, 1);
        let idx = crate::mrpack::read_index(&out_zip).unwrap();
        assert_eq!(idx.name, "柚子整合包");
        assert_eq!(idx.loader, "fabric");

        let script = format_launch_script(
            Path::new("java.exe"),
            &["--accessToken".into(), "SECRET_JWT".into()],
            &game,
            true,
        );
        assert!(!script.contains("SECRET_JWT"));
        assert!(script.contains("<YOUR_ACCESS_TOKEN>"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
