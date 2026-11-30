//! 真实联网端到端测试：验证 Fabric profile + NeoForge 官方安装器 + 启动参数构建。
//! 默认标记 `#[ignore]`，仅在需要实测联网安装链路时通过 `-- --ignored` 执行。

use pomelo_core::auth::OfflineAccount;
use pomelo_core::instance::{is_installed, InstanceStore};
use pomelo_core::java::{required_java_major, scan_java, select_java_major};
use pomelo_core::launch::{build_arguments, LaunchPaths, SessionKind};
use pomelo_core::loaders::{choose_loader, installer_urls, list_for, meta_profile, FABRIC_META};
use pomelo_core::meta::{load_version_chain, resolve_chain, Env, OFFICIAL_MANIFEST};

#[tokio::test]
#[ignore]
async fn real_fabric_and_neoforge_install_and_launch_args() {
    let root = std::env::temp_dir().join(format!("pomelo-e2e-loaders-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let store = InstanceStore::new(&root);

    // 1. 真实 Fabric 1.21.4 profile 拉取与启动参数验证
    let (fab_id, fab_profile) = meta_profile(FABRIC_META, "1.21.4", None).await.unwrap();
    let fab_dir = store.versions_dir().join(&fab_id);
    std::fs::create_dir_all(&fab_dir).unwrap();
    std::fs::write(
        fab_dir.join(format!("{fab_id}.json")),
        serde_json::to_vec_pretty(&fab_profile).unwrap(),
    )
    .unwrap();

    let mut fab_inst = store.create("e2e-fab", "1.21.4", "fabric", "full").unwrap();
    fab_inst.launch_version = Some(fab_id.clone());
    store.save(&fab_inst).unwrap();

    let chain = load_version_chain(&store.versions_dir(), &fab_id, OFFICIAL_MANIFEST)
        .await
        .unwrap();
    let resolved = resolve_chain(&chain).unwrap();
    assert_eq!(resolved.main_class, "net.fabricmc.loader.impl.launch.knot.KnotClient");

    // 模拟 1.21.4.jar 落盘后校验 is_installed 与启动参数
    let base_jar = store.versions_dir().join("1.21.4").join("1.21.4.jar");
    std::fs::create_dir_all(base_jar.parent().unwrap()).unwrap();
    std::fs::write(&base_jar, b"jar").unwrap();
    assert!(is_installed(&store, &fab_inst));

    let fab_paths = LaunchPaths {
        game_dir: store.game_dir(&fab_inst.id),
        libraries_dir: store.libraries_dir(),
        assets_dir: store.assets_dir(),
        natives_dir: store.natives_dir(&resolved.id),
        client_jar: base_jar,
    };
    let fab_args = build_arguments(
        &resolved,
        &fab_paths,
        &fab_inst,
        &OfflineAccount::new("Tester"),
        4096,
        SessionKind::Offline,
        &Env::current(),
    )
    .unwrap();
    let fab_joined = fab_args.join(" ");
    assert!(fab_joined.contains("KnotClient"));
    assert!(fab_joined.contains("fabric-loader"));
    assert!(!fab_joined.contains("${"), "Fabric 参数存在未替换变量: {fab_joined}");

    // 2. 真实 NeoForge 1.21.1 官方安装器实测
    let neo_builds = list_for("neoforge", "1.21.1").await.unwrap();
    let neo_ver = choose_loader(&neo_builds, None).unwrap();
    let urls = installer_urls("neoforge", "1.21.1", &neo_ver);
    let installer_jar = root.join("neoforge-installer.jar");
    let client = reqwest::Client::builder().user_agent("PomeloLauncher/0.1").build().unwrap();
    let mut dl_ok = false;
    for u in urls {
        if let Ok(resp) = client.get(&u).send().await {
            if resp.status().is_success() {
                if let Ok(bytes) = resp.bytes().await {
                    std::fs::write(&installer_jar, &bytes).unwrap();
                    dl_ok = true;
                    break;
                }
            }
        }
    }
    assert!(dl_ok, "NeoForge 安装器下载失败");

    std::fs::create_dir_all(store.shared_dir()).unwrap();
    std::fs::write(store.shared_dir().join("launcher_profiles.json"), r#"{"profiles":{}}"#).unwrap();
    let runtimes = scan_java();
    let java = select_java_major(&runtimes, required_java_major("1.21.1")).unwrap();
    let out = std::process::Command::new(&java.path)
        .arg("-jar")
        .arg(&installer_jar)
        .arg("--installClient")
        .arg(store.shared_dir())
        .current_dir(store.shared_dir())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "NeoForge --installClient 失败: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let neo_id = format!("neoforge-{neo_ver}");
    assert!(store.versions_dir().join(&neo_id).join(format!("{neo_id}.json")).is_file());
    let neo_chain = load_version_chain(&store.versions_dir(), &neo_id, OFFICIAL_MANIFEST)
        .await
        .unwrap();
    let neo_resolved = resolve_chain(&neo_chain).unwrap();
    let mut neo_inst = store.create("e2e-neo", "1.21.1", "neoforge", "full").unwrap();
    neo_inst.launch_version = Some(neo_id.clone());
    neo_inst.loader_version = Some(neo_ver);
    let neo_base_jar = store.versions_dir().join("1.21.1").join("1.21.1.jar");
    std::fs::write(&neo_base_jar, b"jar").unwrap();
    assert!(is_installed(&store, &neo_inst));

    let neo_paths = LaunchPaths {
        game_dir: store.game_dir(&neo_inst.id),
        libraries_dir: store.libraries_dir(),
        assets_dir: store.assets_dir(),
        natives_dir: store.natives_dir(&neo_resolved.id),
        client_jar: neo_base_jar,
    };
    let neo_args = build_arguments(
        &neo_resolved,
        &neo_paths,
        &neo_inst,
        &OfflineAccount::new("Tester"),
        4096,
        SessionKind::Offline,
        &Env::current(),
    )
    .unwrap();
    let neo_joined = neo_args.join(" ");
    assert!(neo_joined.contains("BootstrapLauncher"));
    assert!(!neo_joined.contains("${"), "NeoForge 参数存在未替换变量: {neo_joined}");
    assert!(neo_joined.contains("1.21.1.jar"));

    let _ = std::fs::remove_dir_all(&root);
}
