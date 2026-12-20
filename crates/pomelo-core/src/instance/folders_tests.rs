use super::*;

fn temp(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pomelo-folders-{}-{}", label, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn current_folder_cannot_be_removed_and_added_folder_becomes_active() {
    let root = temp("active");
    let extra = root.join("disk");
    std::fs::create_dir_all(&extra).unwrap();
    let listed = add(&root, &extra, "QUTC").unwrap();
    assert!(listed.iter().any(|f| f.name == "QUTC"));
    assert_eq!(active_id(&root), listed.iter().find(|f| f.name == "QUTC").unwrap().id);
    assert!(remove(&root, CURRENT).is_err());
    let id = listed.iter().find(|f| f.name == "QUTC").unwrap().id.clone();
    let left = remove(&root, &id).unwrap();
    assert!(!left.iter().any(|f| f.name == "QUTC"));
    assert_eq!(active_id(&root), CURRENT);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn adopt_versions_detects_vanilla_and_fabric_with_isolation() {
    let root = temp("adopt");
    let shared = root.join("official-mc");
    let base = shared.join("versions").join("1.21.1");
    std::fs::create_dir_all(&base).unwrap();
    std::fs::write(base.join("1.21.1.json"), b"{}").unwrap();
    std::fs::write(base.join("1.21.1.jar"), b"jar").unwrap();

    let fab = shared.join("versions").join("fabric-1.21.1");
    std::fs::create_dir_all(fab.join("mods")).unwrap();
    std::fs::write(
        fab.join("fabric-1.21.1.json"),
        r#"{"id":"fabric-1.21.1","inheritsFrom":"1.21.1","libraries":[{"name":"net.fabricmc:fabric-loader:0.16.9"}]}"#,
    )
    .unwrap();

    let store = InstanceStore::in_place(&shared);
    assert_eq!(adopt_versions(&store), 2);
    assert_eq!(adopt_versions(&store), 0);
    let list = store.list();
    assert_eq!(list.len(), 2);
    let f_inst = list.iter().find(|i| i.id == "fabric-1.21.1").unwrap();
    assert_eq!(f_inst.mc_version, "1.21.1");
    assert_eq!(f_inst.loader, "fabric");
    assert_eq!(f_inst.loader_version.as_deref(), Some("0.16.9"));
    assert_eq!(f_inst.isolation, "full");
    assert!(f_inst.installed);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn adding_a_minecraft_folder_adopts_its_versions() {
    let root = temp("mc");
    let mc = root.join("pack").join(".minecraft");
    let ver = mc.join("versions").join("1.21.1");
    std::fs::create_dir_all(&ver).unwrap();
    std::fs::write(ver.join("1.21.1.json"), b"{}").unwrap();
    add(&root, &mc, ".minecraft").unwrap();
    let store = active_store(&root);
    assert!(store.has_shared_override());
    assert_eq!(adopt_versions(&store), 1);
    assert_eq!(store.list()[0].mc_version, "1.21.1");
    let saved = std::fs::read_to_string(crate::config::pmcl_dir(&root).join("game-folders.json")).unwrap();
    assert!(!saved.contains(r"\\?\"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn adopts_hmcl_patches_and_cfg_and_renames_folder() {
    let root = temp("hmcl");
    let shared = root.join("hmcl-mc");
    let ver = shared.join("versions").join("1.20.1-Forge");
    std::fs::create_dir_all(&ver).unwrap();
    std::fs::write(
        ver.join("1.20.1-Forge.json"),
        r#"{"id":"1.20.1-Forge","patches":[{"id":"game","version":"1.20.1"},{"id":"forge","version":"47.3.0"}]}"#,
    )
    .unwrap();
    std::fs::write(ver.join("1.20.1-Forge.jar"), b"jar").unwrap();
    std::fs::write(
        ver.join("hmclversion.cfg"),
        r#"{"usesGlobal":false,"gameDirType":1,"maxMemory":6144,"serverIp":"play.example.com"}"#,
    )
    .unwrap();
    let store = InstanceStore::in_place(&shared);
    assert_eq!(adopt_versions(&store), 1);
    let inst = store.load("1.20.1-Forge").unwrap();
    assert_eq!(inst.mc_version, "1.20.1");
    assert_eq!(inst.loader, "forge");
    assert_eq!(inst.loader_version.as_deref(), Some("47.3.0"));
    assert_eq!(inst.isolation, "full");
    assert_eq!(inst.memory_mb, 6144);
    assert_eq!(inst.auto_server.as_deref(), Some("play.example.com"));
    assert!(inst.installed);

    let extra = root.join("extra-dir");
    std::fs::create_dir_all(&extra).unwrap();
    let folders = add(&root, &extra, "旧名字").unwrap();
    let id = folders.iter().find(|f| f.name == "旧名字").unwrap().id.clone();
    let renamed = rename(&root, &id, "新名字").unwrap();
    assert!(renamed.iter().any(|f| f.id == id && f.name == "新名字"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn adopts_many_versions_and_counts_mods_quickly() {
    let root = temp("perf");
    let shared = root.join("large-mc");
    let versions = shared.join("versions");
    for i in 0..50 {
        let id = format!("1.21.1-v{i}");
        let vdir = versions.join(&id);
        std::fs::create_dir_all(&vdir).unwrap();
        std::fs::write(
            vdir.join(format!("{id}.json")),
            r#"{"id":"x","inheritsFrom":"1.21.1","libraries":[{"name":"net.fabricmc:fabric-loader:0.16.9"}]}"#,
        )
        .unwrap();
    }
    let mods_dir = shared.join("mods");
    std::fs::create_dir_all(&mods_dir).unwrap();
    for i in 0..100 {
        std::fs::write(mods_dir.join(format!("mod-{i}.jar")), b"dummy").unwrap();
    }
    let t0 = std::time::Instant::now();
    let store = InstanceStore::in_place(&shared);
    assert_eq!(adopt_versions(&store), 50);
    assert_eq!(adopt_versions(&store), 0);
    assert_eq!(crate::content::count_mods(&shared), 100);
    let folder = GameFolder {
        id: "test".into(),
        name: "test".into(),
        root: shared.display().to_string(),
        shared: Some(shared.display().to_string()),
        instances: Some(shared.join("pomelo-instances").display().to_string()),
        builtin: false,
    };
    assert_eq!(folder_instance_count(&folder), 50);
    assert!(t0.elapsed().as_millis() < 2000);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn adding_empty_dot_minecraft_uses_in_place_without_nesting() {
    let root = temp("empty-mc");
    let empty_mc = root.join("hmcl-profile").join(".minecraft");
    std::fs::create_dir_all(&empty_mc).unwrap();
    add(&root, &empty_mc, "HMCL 空目录").unwrap();
    let store = active_store(&root);
    assert!(same_dir(store.shared_dir(), &empty_mc));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn looks_like_mc_version_distinguishes_pure_versions_from_custom_names() {
    for ok in ["1.21", "1.21.1", "1.12.2", "1.21.4-rc1", "1.21.4-pre2", "26.1", "26.4-snapshot-1", "24w14a", "b1.7.3"] {
        assert!(looks_like_mc_version(ok), "{ok} 应识别为纯 MC 版本");
    }
    for bad in ["", "1.21-QUTC", "1.21-QUTRS", "1.21.1-Fabric 0.19.3", "XPlus PerioTable Modpack (Fabric)", "fabric-1.21.1"] {
        assert!(!looks_like_mc_version(bad), "{bad} 不应识别为纯 MC 版本");
    }
}

#[test]
fn adopt_versions_extracts_mc_version_from_merged_json_jar_and_heals_stale_pomelo_json() {
    use std::io::Write;

    let root = temp("mc-detect");
    let shared = root.join("mixed-mc");
    let versions = shared.join("versions");

    // 1) PCL2 合并 JSON（无 inheritsFrom/patches，仅有 clientVersion + libraries）
    let pcl_id = "XPlus PerioTable Modpack (Fabric)";
    let pcl_dir = versions.join(pcl_id);
    std::fs::create_dir_all(&pcl_dir).unwrap();
    std::fs::write(
        pcl_dir.join(format!("{pcl_id}.json")),
        r#"{"id":"XPlus PerioTable Modpack (Fabric)","clientVersion":"1.21.1","libraries":[{"name":"net.fabricmc:fabric-loader:0.17.0"},{"name":"net.fabricmc:intermediary:1.21.1"}]}"#,
    )
    .unwrap();
    std::fs::write(pcl_dir.join(format!("{pcl_id}.jar")), b"dummy").unwrap();

    // 2) 无 clientVersion/inheritsFrom，仅靠 libraries 中 fabric-loader 在前 + intermediary 在后
    let fab_id = "1.21.1-Fabric 0.19.3";
    let fab_dir = versions.join(fab_id);
    std::fs::create_dir_all(&fab_dir).unwrap();
    std::fs::write(
        fab_dir.join(format!("{fab_id}.json")),
        r#"{"id":"1.21.1-Fabric 0.19.3","libraries":[{"name":"net.fabricmc:fabric-loader:0.19.3"},{"name":"net.fabricmc:intermediary:1.21.1"}]}"#,
    )
    .unwrap();
    std::fs::write(fab_dir.join(format!("{fab_id}.jar")), b"dummy").unwrap();

    // 3) 改名原版（JSON 无任何 MC 版本线索，但 JAR 内含 version.json）
    let qutc_id = "1.21-QUTC";
    let qutc_dir = versions.join(qutc_id);
    std::fs::create_dir_all(&qutc_dir).unwrap();
    std::fs::write(qutc_dir.join(format!("{qutc_id}.json")), r#"{"id":"1.21-QUTC"}"#).unwrap();
    {
        let jar_file = std::fs::File::create(qutc_dir.join(format!("{qutc_id}.jar"))).unwrap();
        let mut zw = zip::ZipWriter::new(jar_file);
        let opts = zip::write::SimpleFileOptions::default();
        zw.start_file("version.json", opts).unwrap();
        zw.write_all(br#"{"id":"1.21","name":"1.21"}"#).unwrap();
        zw.finish().unwrap();
    }

    // 4) NeoForge arguments.game --fml.mcVersion
    let nf_id = "NeoPack";
    let nf_dir = versions.join(nf_id);
    std::fs::create_dir_all(&nf_dir).unwrap();
    std::fs::write(
        nf_dir.join(format!("{nf_id}.json")),
        r#"{"id":"NeoPack","arguments":{"game":["--fml.mcVersion","1.21.4"]},"libraries":[{"name":"net.neoforged:neoforge:21.4.80"}]}"#,
    )
    .unwrap();
    std::fs::write(nf_dir.join(format!("{nf_id}.jar")), b"dummy").unwrap();

    // 5) 模拟旧版已误写入 mc_version == id 的 pomelo.json（且 pomelo.json 比 <id>.json 更新）
    let stale_id = "OldAdoptedPack";
    let stale_dir = versions.join(stale_id);
    std::fs::create_dir_all(&stale_dir).unwrap();
    std::fs::write(
        stale_dir.join(format!("{stale_id}.json")),
        r#"{"id":"OldAdoptedPack","libraries":[{"name":"net.fabricmc:fabric-loader:0.16.10"},{"name":"net.fabricmc:intermediary:1.20.4"}]}"#,
    )
    .unwrap();
    std::fs::write(stale_dir.join(format!("{stale_id}.jar")), b"dummy").unwrap();

    let store = InstanceStore::in_place(&shared);
    let stale_inst = Instance {
        id: stale_id.into(),
        name: stale_id.into(),
        mc_version: stale_id.into(),
        loader: "fabric".into(),
        loader_version: Some("0.16.10".into()),
        created_at: "1970-01-01 00:00".into(),
        memory_mb: 4096,
        java_path: None,
        installed: true,
        last_played: None,
        launch_version: Some(stale_id.into()),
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
    store.save(&stale_inst).unwrap();

    assert_eq!(adopt_versions(&store), 4);

    let pcl = store.load(pcl_id).unwrap();
    assert_eq!(pcl.mc_version, "1.21.1");
    assert_eq!(pcl.loader, "fabric");
    assert_eq!(pcl.loader_version.as_deref(), Some("0.17.0"));
    assert_eq!(pcl.launch_version.as_deref(), Some(pcl_id));
    assert!(pcl.installed);

    let fab = store.load(fab_id).unwrap();
    assert_eq!(fab.mc_version, "1.21.1");
    assert_eq!(fab.loader, "fabric");
    assert_eq!(fab.loader_version.as_deref(), Some("0.19.3"));
    assert_eq!(fab.launch_version.as_deref(), Some(fab_id));

    let qutc = store.load(qutc_id).unwrap();
    assert_eq!(qutc.mc_version, "1.21");
    assert_eq!(qutc.loader, "vanilla");
    assert_eq!(qutc.launch_version.as_deref(), Some(qutc_id));
    assert!(qutc.installed);

    let nf = store.load(nf_id).unwrap();
    assert_eq!(nf.mc_version, "1.21.4");
    assert_eq!(nf.loader, "neoforge");
    assert_eq!(nf.loader_version.as_deref(), Some("21.4.80"));
    assert_eq!(nf.launch_version.as_deref(), Some(nf_id));

    let healed = store.load(stale_id).unwrap();
    assert_eq!(healed.mc_version, "1.20.4", "旧 pomelo.json 应自动自愈为真实 MC 版本");
    assert_eq!(healed.launch_version.as_deref(), Some(stale_id));
    assert!(healed.installed);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn detects_neoforge_1_21_fancymodloader_and_heals_misclassified_forge_meta() {
    let root = std::env::temp_dir().join(format!("pomelo-neoforge-heal-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let versions = root.join(".minecraft").join("versions");
    let atm_id = "All the Mods 10";
    let atm_dir = versions.join(atm_id);
    std::fs::create_dir_all(&atm_dir).unwrap();
    std::fs::write(
        atm_dir.join(format!("{atm_id}.json")),
        serde_json::json!({
            "id": atm_id,
            "inheritsFrom": "1.21.1",
            "mainClass": "cpw.mods.bootstraplauncher.BootstrapLauncher",
            "arguments": {
                "game": [
                    "--fml.neoForgeVersion", "21.1.172",
                    "--fml.fmlVersion", "4.0.38",
                    "--fml.mcVersion", "1.21.1",
                    "--fml.neoFormVersion", "20240808.144430"
                ]
            },
            "libraries": [
                { "name": "net.neoforged.fancymodloader:loader:4.0.38" },
                { "name": "net.neoforged:bus:8.0.2" }
            ]
        })
        .to_string(),
    )
    .unwrap();
    // 模拟旧版启动器将 NeoForge 误判并写入 pomelo.json 为无版本号 forge
    std::fs::write(
        atm_dir.join("pomelo.json"),
        serde_json::json!({
            "id": atm_id,
            "name": atm_id,
            "mc_version": "1.21.1",
            "loader": "forge",
            "loader_version": null,
            "created_at": "2026-12-20 18:00",
            "memory_mb": 4096,
            "installed": true,
            "launch_version": atm_id,
            "uses_global": true,
            "isolation": "full",
            "version_isolated_layout": true
        })
        .to_string(),
    )
    .unwrap();

    let store = InstanceStore::new(&root);
    let _ = adopt_versions(&store);
    let healed = store.load(atm_id).unwrap();
    assert_eq!(healed.mc_version, "1.21.1");
    assert_eq!(healed.loader, "neoforge");
    assert_eq!(healed.loader_version.as_deref(), Some("21.1.172"));
    assert_eq!(healed.launch_version.as_deref(), Some(atm_id));

    let _ = std::fs::remove_dir_all(&root);
}
