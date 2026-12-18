//! 统一的实例文件完整性校验与修复清单生成服务。
//!
//! 同时服务于：
//! - 手动校验（`verify_instance`）：`VerifyOptions::deep()`，校验客户端 JAR、依赖库（含 SHA-1）、原生库与资产对象；
//! - 启动前快速校验补齐（`services/launch.rs`）：`VerifyOptions::pre_launch()`，校验客户端 JAR、依赖库与原生库（ZIP/存在性）并输出可自动下载修复的 `DownloadItem`。

use crate::config::AppConfig;
use crate::instance::{launch_id, InstanceStore};
use crate::meta::{AssetIndex, Env, ResolvedVersion};
use pomelo_downloader::DownloadItem;
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct VerifyReport {
    pub ok: bool,
    pub missing: usize,
    pub total: usize,
    pub details: Vec<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct VerifyOptions {
    /// 是否对提供了 SHA-1 的依赖库/原生库执行全量哈希比对（手动深度校验开启，启动前快速校验关闭）。
    pub check_sha1: bool,
    /// 是否遍历并校验 `assets/indexes/<id>.json` 下的资产对象。
    pub check_assets: bool,
}

impl VerifyOptions {
    pub const fn deep() -> Self {
        Self {
            check_sha1: true,
            check_assets: true,
        }
    }

    pub const fn pre_launch() -> Self {
        Self {
            check_sha1: false,
            check_assets: false,
        }
    }
}

#[derive(Debug)]
pub struct VersionAudit {
    pub total: usize,
    pub missing: usize,
    pub details: Vec<String>,
    pub repair_items: Vec<DownloadItem>,
    pub broken_labels: Vec<String>,
    pub unrecoverable_error: Option<String>,
}

impl VersionAudit {
    pub fn into_report(self) -> VerifyReport {
        VerifyReport {
            ok: self.missing == 0,
            missing: self.missing,
            total: self.total,
            details: self.details,
        }
    }
}

/// 统一解析客户端核心 JAR 路径：优先独立版本自身 `<id>.jar`，不存在时回退基础 `<jar_id>.jar`。
pub fn resolve_client_jar_path(store: &InstanceStore, resolved: &ResolvedVersion) -> PathBuf {
    let own_jar = store
        .versions_dir()
        .join(&resolved.id)
        .join(format!("{}.jar", resolved.id));
    if own_jar.is_file() {
        own_jar
    } else {
        store
            .versions_dir()
            .join(&resolved.jar_id)
            .join(format!("{}.jar", resolved.jar_id))
    }
}

fn check_file_integrity(p: &Path, expected_sha1: Option<&str>, check_sha1: bool) -> bool {
    if !p.is_file() {
        return false;
    }
    if check_sha1 {
        if let Some(expected) = expected_sha1.map(str::trim).filter(|s| !s.is_empty()) {
            return pomelo_downloader::sha1_file(p)
                .map(|actual| actual.eq_ignore_ascii_case(expected))
                .unwrap_or(false);
        }
    }
    if p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("jar"))
    {
        return pomelo_downloader::is_valid_zip_archive(p);
    }
    std::fs::metadata(p).map(|m| m.len() > 0).unwrap_or(false)
}

/// 对已解析的版本链执行统一的文件完整性审计，同时产出报告与可下载修复项。
pub fn audit_resolved_version(
    store: &InstanceStore,
    resolved: &ResolvedVersion,
    env: &Env,
    opts: VerifyOptions,
    mc_version_label: Option<&str>,
) -> VersionAudit {
    let mut total = 0usize;
    let mut missing = 0usize;
    let mut details = Vec::new();
    let mut repair_items = Vec::new();
    let mut broken_labels = Vec::new();
    let mut unrecoverable_error: Option<String> = None;

    // 1. 客户端核心 JAR
    let client_jar = resolve_client_jar_path(store, resolved);
    let client_art = resolved.downloads.as_ref().and_then(|d| d.client.as_ref());
    total += 1;
    let client_ok = client_jar.is_file() && pomelo_downloader::is_valid_zip_archive(&client_jar);
    if !client_ok {
        missing += 1;
        details.push(format!("缺少或损坏核心客户端：{}.jar", resolved.jar_id));
        if let Some(art) = client_art.filter(|a| !a.url.trim().is_empty()) {
            let target = store
                .versions_dir()
                .join(&resolved.jar_id)
                .join(format!("{}.jar", resolved.jar_id));
            broken_labels.push(format!("{}.jar", resolved.jar_id));
            repair_items.push(DownloadItem {
                url: art.url.clone(),
                target,
                sha1: art.sha1.clone(),
                size: art.size,
            });
        } else if unrecoverable_error.is_none() {
            let ver = mc_version_label.unwrap_or(&resolved.jar_id);
            unrecoverable_error = Some(format!("客户端核心文件不存在或已损坏，请先安装或修复 {ver}"));
        }
    }

    // 2. Classpath 依赖库
    for lib in crate::meta::classpath_libraries(resolved, env) {
        let art = crate::meta::artifact_of(lib);
        let rel = art
            .as_ref()
            .and_then(|a| a.path.clone())
            .or_else(|| crate::meta::library_path(&lib.name));
        let Some(rel) = rel else { continue };
        total += 1;
        let target = store.libraries_dir().join(&rel);
        let expected_sha1 = art.as_ref().and_then(|a| a.sha1.as_deref());
        if !check_file_integrity(&target, expected_sha1, opts.check_sha1) {
            missing += 1;
            if details.len() < 8 {
                details.push(format!("缺少或损坏库：{rel}"));
            }
            if let Some(a) = art.filter(|a| !a.url.trim().is_empty()) {
                broken_labels.push(rel);
                repair_items.push(DownloadItem {
                    url: a.url.clone(),
                    target,
                    sha1: a.sha1.clone(),
                    size: a.size,
                });
            } else if unrecoverable_error.is_none() {
                unrecoverable_error = Some(format!("依赖库缺失或损坏（{rel}），请点击实例设置「修复」"));
            }
        }
    }

    // 3. 原生库 (natives)
    for (_, art, _) in crate::meta::native_artifacts(resolved, env) {
        let Some(rel) = art.path.as_ref() else { continue };
        total += 1;
        let target = store.libraries_dir().join(rel);
        if !check_file_integrity(&target, art.sha1.as_deref(), opts.check_sha1) {
            missing += 1;
            if details.len() < 8 {
                details.push(format!("缺少或损坏原生库：{rel}"));
            }
            if !art.url.trim().is_empty() {
                broken_labels.push(rel.clone());
                repair_items.push(DownloadItem {
                    url: art.url.clone(),
                    target,
                    sha1: art.sha1.clone(),
                    size: art.size,
                });
            }
        }
    }

    // 4. 资产索引与对象（仅深度校验）
    if opts.check_assets {
        if let Some(idx) = &resolved.asset_index {
            let idx_path = store.assets_dir().join("indexes").join(format!("{}.json", idx.id));
            total += 1;
            if let Ok(text) = std::fs::read_to_string(&idx_path) {
                if let Ok(asset_idx) = serde_json::from_str::<AssetIndex>(&text) {
                    for obj in asset_idx.objects.values() {
                        total += 1;
                        if obj.hash.len() < 2 {
                            missing += 1;
                            continue;
                        }
                        let p = store
                            .assets_dir()
                            .join("objects")
                            .join(&obj.hash[0..2])
                            .join(&obj.hash);
                        if !p.is_file() {
                            missing += 1;
                            if details.len() < 8 {
                                let short = &obj.hash[..obj.hash.len().min(8)];
                                details.push(format!("缺少资产对象：{short}"));
                            }
                        }
                    }
                }
            } else {
                missing += 1;
                details.push(format!("缺少资产索引：{}.json", idx.id));
            }
        }
    }

    VersionAudit {
        total,
        missing,
        details,
        repair_items,
        broken_labels,
        unrecoverable_error,
    }
}

/// 深度校验指定实例的客户端、依赖库（SHA-1/ZIP）、原生库与资产对象。
pub async fn verify_instance(
    store: InstanceStore,
    cfg: &AppConfig,
    id: &str,
) -> Result<VerifyReport, String> {
    let inst = store.load(id).map_err(|e| e.to_string())?;
    let manifest_url = if cfg.source != "official" {
        crate::meta::BMCLAPI_MANIFEST
    } else {
        crate::meta::OFFICIAL_MANIFEST
    };
    let lid = launch_id(&inst);
    let chain = crate::meta::load_version_chain(&store.versions_dir(), &lid, manifest_url)
        .await
        .map_err(|e| e.to_string())?;
    let resolved = crate::meta::resolve_chain(&chain).map_err(|e| e.to_string())?;
    let env = Env::current();
    let mc_ver = inst.mc_version.clone();

    tokio::task::spawn_blocking(move || {
        audit_resolved_version(
            &store,
            &resolved,
            &env,
            VerifyOptions::deep(),
            Some(&mc_ver),
        )
        .into_report()
    })
    .await
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::{Artifact, AssetIndexRef, Library, LibraryDownloads, VersionDownloads};
    use std::io::Write;

    fn temp_store(label: &str) -> (PathBuf, InstanceStore) {
        let dir = std::env::temp_dir().join(format!("pomelo-verify-{}-{}", label, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = InstanceStore::in_place(&dir);
        (dir, store)
    }

    fn write_valid_jar(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let f = std::fs::File::create(path).unwrap();
        let mut zw = zip::ZipWriter::new(f);
        zw.start_file("META-INF/MANIFEST.MF", zip::write::SimpleFileOptions::default())
            .unwrap();
        zw.write_all(b"Manifest-Version: 1.0\n").unwrap();
        zw.finish().unwrap();
    }

    fn sample_resolved(id: &str, jar_id: &str, lib_sha1: Option<String>, with_asset: bool) -> ResolvedVersion {
        ResolvedVersion {
            id: id.into(),
            jar_id: jar_id.into(),
            main_class: "net.minecraft.client.main.Main".into(),
            assets: "17".into(),
            asset_index: with_asset.then(|| AssetIndexRef {
                id: "17".into(),
                url: Some("https://example.com/17.json".into()),
                sha1: None,
                size: None,
                total_size: None,
            }),
            java_version: None,
            downloads: Some(VersionDownloads {
                client: Some(Artifact {
                    path: None,
                    url: "https://example.com/client.jar".into(),
                    sha1: None,
                    size: None,
                }),
                server: None,
            }),
            libraries: vec![Library {
                name: "com.example:demo:1.0".into(),
                downloads: Some(LibraryDownloads {
                    artifact: Some(Artifact {
                        path: Some("com/example/demo/1.0/demo-1.0.jar".into()),
                        url: "https://example.com/demo-1.0.jar".into(),
                        sha1: lib_sha1,
                        size: None,
                    }),
                    classifiers: Default::default(),
                }),
                url: None,
                sha1: None,
                size: None,
                rules: Vec::new(),
                natives: Default::default(),
                extract: None,
            }],
            arguments: Default::default(),
            minecraft_arguments: None,
            logging: None,
            kind: None,
        }
    }

    #[test]
    fn standalone_jar_and_uppercase_sha1_pass_both_modes_and_deep_catches_missing_asset() {
        let (dir, store) = temp_store("consistent");
        let own_jar = store.versions_dir().join("MyPack").join("MyPack.jar");
        write_valid_jar(&own_jar);

        let lib_path = store.libraries_dir().join("com/example/demo/1.0/demo-1.0.jar");
        write_valid_jar(&lib_path);
        let upper_sha1 = pomelo_downloader::sha1_file(&lib_path).unwrap().to_uppercase();

        let resolved = sample_resolved("MyPack", "1.21.1", Some(upper_sha1), true);
        let env = Env::current();

        let pre = audit_resolved_version(&store, &resolved, &env, VerifyOptions::pre_launch(), Some("1.21.1"));
        assert_eq!(pre.missing, 0);
        assert!(pre.repair_items.is_empty());

        let deep = audit_resolved_version(&store, &resolved, &env, VerifyOptions::deep(), Some("1.21.1"));
        assert_eq!(deep.missing, 1, "深度校验应捕获缺失的资产索引 17.json");
        assert!(deep.details.iter().any(|d| d.contains("17.json")));

        // 破坏依赖库后，两种模式都应检出并产出同一修复项
        std::fs::write(&lib_path, b"not-a-zip").unwrap();
        let pre_bad = audit_resolved_version(&store, &resolved, &env, VerifyOptions::pre_launch(), Some("1.21.1"));
        let deep_bad = audit_resolved_version(&store, &resolved, &env, VerifyOptions::deep(), Some("1.21.1"));
        assert_eq!(pre_bad.missing, 1);
        assert_eq!(pre_bad.repair_items.len(), 1);
        assert_eq!(deep_bad.missing, 2); // 损坏库 + 缺失资产索引
        assert_eq!(deep_bad.repair_items.len(), 1);
        assert_eq!(pre_bad.repair_items[0].target, deep_bad.repair_items[0].target);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
