//! M0 核心逻辑测试：规则求值 / 版本合并 / 类路径 / 参数替换 / Java 匹配 / 离线 UUID / 实例存储。

use pomelo_core::auth::offline_uuid;
use pomelo_core::instance::{is_installed, InstanceStore};
use pomelo_core::java::{parse_java_version, required_java_major};
use pomelo_core::launch::{build_arguments, build_classpath, LaunchPaths, SessionKind};
use pomelo_core::meta::{
    classpath_libraries, library_key, library_path, resolve_chain, rules_allow, Arguments, Artifact, Env, Library,
    OsRule, ResolvedVersion, Rule, VersionJson,
};
use serde_json::json;
use std::collections::HashMap;
use std::path::PathBuf;

fn env_win() -> Env {
    Env { os: "windows".into(), arch: "x86_64".into(), os_version: "10.0".into() }
}

fn allow_windows() -> Rule {
    Rule {
        action: "allow".into(),
        os: Some(OsRule { name: Some("windows".into()), version: None, arch: None }),
        features: None,
    }
}

fn lib(name: &str) -> Library {
    Library {
        name: name.into(),
        downloads: Some(pomelo_core::meta::LibraryDownloads {
            artifact: Some(Artifact {
                path: Some(library_path(name).unwrap()),
                sha1: None,
                size: None,
                url: format!("https://libraries.minecraft.net/{}", library_path(name).unwrap()),
            }),
            classifiers: HashMap::new(),
        }),
        url: None,
        sha1: None,
        size: None,
        rules: vec![],
        natives: None,
        extract: None,
    }
}

#[test]
fn rules_default_and_order() {
    let env = env_win();
    assert!(rules_allow(&[], &env), "无规则应允许");
    assert!(rules_allow(&[allow_windows()], &env), "windows 允许规则应命中");
    let linux_only = Rule {
        action: "allow".into(),
        os: Some(OsRule { name: Some("linux".into()), version: None, arch: None }),
        features: None,
    };
    assert!(!rules_allow(&[linux_only], &env), "不匹配的 allow 规则应拒绝");
    let disallow_osx = Rule {
        action: "disallow".into(),
        os: Some(OsRule { name: Some("osx".into()), version: None, arch: None }),
        features: None,
    };
    assert!(rules_allow(&[allow_windows(), disallow_osx], &env), "末次匹配 allow 应允许");
}

#[test]
fn inherits_chain_merges_libraries_and_arguments() {
    let root = VersionJson {
        id: "1.21.4".into(),
        main_class: Some("net.minecraft.client.main.Main".into()),
        assets: Some("17".into()),
        asset_index: None,
        downloads: None,
        libraries: vec![lib("org.ow2.asm:asm:9.5"), lib("org.lwjgl:lwjgl:3.3.3")],
        arguments: Some(Arguments {
            game: vec![json!("--username"), json!("${auth_player_name}")],
            jvm: vec![json!("-Djava.library.path=${natives_directory}"), json!("-cp"), json!("${classpath}")],
        }),
        minecraft_arguments: None,
        java_version: Some(pomelo_core::meta::JavaVersion { component: Some("java-runtime-delta".into()), major_version: 21 }),
        logging: None,
        kind: Some("release".into()),
        release_time: None,
        inherits_from: None,
        jar: None,
        patches: vec![],
    };
    let child = VersionJson {
        id: "fabric-loader-0.16.9-1.21.4".into(),
        inherits_from: Some("1.21.4".into()),
        jar: None,
        main_class: Some("net.fabricmc.loader.impl.launch.knot.KnotClient".into()),
        assets: None,
        asset_index: None,
        downloads: None,
        libraries: vec![lib("org.ow2.asm:asm:9.6")],
        arguments: Some(Arguments { game: vec![json!("--fabric")], jvm: vec![] }),
        minecraft_arguments: None,
        java_version: None,
        logging: None,
        kind: None,
        release_time: None,
        patches: vec![],
    };

    let resolved = resolve_chain(&[child, root]).unwrap();
    assert_eq!(resolved.main_class, "net.fabricmc.loader.impl.launch.knot.KnotClient");
    assert_eq!(resolved.jar_id, "1.21.4");
    assert_eq!(resolved.assets, "17");
    assert_eq!(resolved.libraries.len(), 2, "同 group:artifact 应去重");
    assert!(resolved.libraries[0].name.contains("9.6"), "子版本应覆盖父版本库");
    // 参数：根在前，子版本追加
    assert_eq!(resolved.arguments.game.len(), 3);
    assert_eq!(resolved.arguments.game[2], json!("--fabric"));
    assert_eq!(resolved.arguments.jvm.len(), 3);
    assert_eq!(resolved.java_version.unwrap().major_version, 21);
}

#[test]
fn library_paths() {
    assert_eq!(library_path("org.lwjgl:lwjgl:3.3.3").unwrap(), "org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3.jar");
    assert_eq!(
        library_path("org.lwjgl:lwjgl:3.3.3:natives-windows").unwrap(),
        "org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-windows.jar"
    );
    assert!(library_path("bad").is_none());
}

fn fixture_resolved() -> ResolvedVersion {
    ResolvedVersion {
        id: "1.21.4".into(),
        jar_id: "1.21.4".into(),
        main_class: "net.minecraft.client.main.Main".into(),
        assets: "17".into(),
        asset_index: None,
        downloads: None,
        libraries: vec![lib("org.lwjgl:lwjgl:3.3.3")],
        arguments: Arguments {
            game: vec![
                json!("--username"), json!("${auth_player_name}"),
                json!("--uuid"), json!("${auth_uuid}"),
                json!("--accessToken"), json!("${auth_access_token}"),
                json!("--gameDir"), json!("${game_directory}"),
                json!("--assetsDir"), json!("${assets_root}"),
                json!("--assetIndex"), json!("${assets_index_name}"),
                json!("--version"), json!("${version_name}"),
                json!("--userType"), json!("${user_type}"),
            ],
            jvm: vec![json!("-Djava.library.path=${natives_directory}"), json!("-cp"), json!("${classpath}")],
        },
        minecraft_arguments: None,
        java_version: None,
        logging: None,
        kind: None,
    }
}

#[test]
fn launch_arguments_substitution() {
    let env = env_win();
    let resolved = fixture_resolved();
    let paths = LaunchPaths {
        game_dir: PathBuf::from("D:/data/instances/i1/.minecraft"),
        libraries_dir: PathBuf::from("D:/data/instances/i1/.minecraft/libraries"),
        assets_dir: PathBuf::from("D:/data/instances/i1/.minecraft/assets"),
        natives_dir: PathBuf::from("D:/data/instances/i1/.minecraft/versions/1.21.4/natives"),
        client_jar: PathBuf::from("D:/data/instances/i1/.minecraft/versions/1.21.4/1.21.4.jar"),
    };
    let mut inst = pomelo_core::instance::Instance {
        id: "i1".into(), name: "测试".into(), mc_version: "1.21.4".into(), loader: "vanilla".into(),
        loader_version: None, created_at: "2026-01-01T00:00:00Z".into(), memory_mb: 2048,
        java_path: None, installed: true, last_played: None, launch_version: None,
        uses_global: false, isolation: "full".into(), custom_game_dir: None,
        favorite: false, tag: None, play_time_secs: 0, gc: Some("g1".into()),
        jvm_args: Some("-Ddemo=1".into()), window_width: Some(1280), window_height: Some(720),
        fullscreen: false, auto_server: Some("mc.example:25565".into()), auto_memory: None, version_isolated_layout: true,
        last_account_id: None,
        modpack: None,
    };
    let account = pomelo_core::auth::OfflineAccount::new("Steve");
    let args = build_arguments(&resolved, &paths, &inst, &account, 2048, SessionKind::Offline, &env).unwrap();
    let joined = args.join(" ");
    assert!(args[0] == "-Xmx2048M");
    assert!(joined.contains("-XX:+UseG1GC"));
    assert!(joined.contains("-Ddemo=1"));
    assert!(joined.contains("--width 1280 --height 720"));
    assert!(joined.contains("--quickPlayMultiplayer mc.example:25565"));
    assert!(joined.contains("net.minecraft.client.main.Main"));
    assert!(joined.contains("--username Steve"));
    assert!(joined.contains("--userType legacy"));
    assert!(joined.contains("--assetsDir"));
    assert!(joined.contains("--assetIndex 17"));
    assert!(joined.contains("--version 1.21.4"));
    assert!(!joined.contains("${"), "不应残留占位符");
    assert!(paths.game_dir.exists() || true);
    // classpath 含客户端 jar
    assert!(joined.contains("1.21.4.jar"));

    inst.mc_version = "1.19.4".into();
    let old_args = build_arguments(&resolved, &paths, &inst, &account, 2048, SessionKind::Offline, &env).unwrap().join(" ");
    assert!(old_args.contains("--server mc.example --port 25565"));
}

#[test]
fn classpath_contains_libraries_and_jar() {
    let env = env_win();
    let resolved = fixture_resolved();
    let paths = LaunchPaths {
        game_dir: PathBuf::from("g"),
        libraries_dir: PathBuf::from("L"),
        assets_dir: PathBuf::from("a"),
        natives_dir: PathBuf::from("n"),
        client_jar: PathBuf::from("C/client.jar"),
    };
    let cp = build_classpath(&resolved, &env, &paths);
    assert_eq!(classpath_libraries(&resolved, &env).len(), 1);
    assert!(cp.contains("lwjgl-3.3.3.jar"));
    assert!(cp.ends_with("client.jar"));
}

#[test]
fn java_version_parsing() {
    assert_eq!(
        parse_java_version("openjdk version \"21.0.5\" 2024-10-15\nOpenJDK Runtime Environment"),
        Some((21, "21.0.5".into()))
    );
    assert_eq!(
        parse_java_version("java version \"1.8.0_411\"\nJava(TM) SE Runtime"),
        Some((8, "1.8.0_411".into()))
    );
    assert_eq!(parse_java_version("not a version"), None);
}

#[test]
fn required_java_mapping() {
    assert_eq!(required_java_major("1.16.5"), 8);
    assert_eq!(required_java_major("1.17"), 16);
    assert_eq!(required_java_major("1.18.2"), 17);
    assert_eq!(required_java_major("1.20.4"), 17);
    assert_eq!(required_java_major("1.20.5"), 21);
    assert_eq!(required_java_major("1.21.4"), 21);
    assert_eq!(required_java_major("26.3"), 25);
    assert_eq!(required_java_major("b1.7.3"), 8);
}

#[test]
fn offline_uuid_is_stable_and_valid() {
    let a = offline_uuid("Steve");
    let b = offline_uuid("Steve");
    assert_eq!(a, b);
    assert_eq!(a.len(), 36);
    let parts: Vec<&str> = a.split('-').collect();
    assert_eq!(parts.iter().map(|p| p.len()).collect::<Vec<_>>(), vec![8, 4, 4, 4, 12]);
    assert_eq!(&a[14..15], "3", "UUID version 应为 3");
    assert!(["8", "9", "a", "b"].contains(&&a[19..20]), "UUID variant 应为 RFC4122");
}

#[test]
fn classifier_variants_are_distinct_and_arch_filtered() {
    let env = env_win();
    assert_eq!(library_key("org.lwjgl:lwjgl:3.3.3"), "org.lwjgl:lwjgl");
    assert_eq!(library_key("org.lwjgl:lwjgl:3.3.3:natives-windows"), "org.lwjgl:lwjgl:natives-windows");

    let mut plain = lib("org.lwjgl:lwjgl:3.3.3");
    plain.rules = vec![];
    let mut win64 = lib("org.lwjgl:lwjgl:3.3.3:natives-windows");
    win64.rules = vec![allow_windows()];
    let mut arm64 = lib("org.lwjgl:lwjgl:3.3.3:natives-windows-arm64");
    arm64.rules = vec![allow_windows()];
    let mut x86 = lib("org.lwjgl:lwjgl:3.3.3:natives-windows-x86");
    x86.rules = vec![allow_windows()];

    let mut rv = fixture_resolved();
    rv.libraries = vec![plain, win64, arm64, x86];
    let libs = classpath_libraries(&rv, &env);
    assert_eq!(libs.len(), 2, "x64 应保留普通库与 natives-windows，排除 arm64/x86");
    let keys: Vec<String> = libs.iter().map(|l| library_key(&l.name)).collect();
    assert!(keys.contains(&"org.lwjgl:lwjgl".to_string()));
    assert!(keys.contains(&"org.lwjgl:lwjgl:natives-windows".to_string()));
}

#[test]
fn instance_store_roundtrip() {
    let root = std::env::temp_dir().join(format!("pomelo-test-{}", std::process::id()));
    let store = InstanceStore::new(&root);
    let mut inst = store.create("测试实例", "1.21.4", "vanilla", "full").unwrap();
    assert!(store.game_dir(&inst.id).exists());
    inst.last_account_id = Some("acc-uuid-123".into());
    store.save(&inst).unwrap();
    let loaded = store.load(&inst.id).unwrap();
    assert_eq!(loaded.name, "测试实例");
    assert_eq!(loaded.last_account_id.as_deref(), Some("acc-uuid-123"));
    assert_eq!(store.list().len(), 1);
    assert!(!is_installed(&store, &inst));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn instance_case_only_rename_preserves_version_json() {
    let root = std::env::temp_dir().join(format!("pomelo-case-rename-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let store = InstanceStore::new(&root);
    let inst = store.create("mypack", "1.21.4", "vanilla", "full").unwrap();
    let vdir = store.versions_dir().join(&inst.id);
    std::fs::create_dir_all(&vdir).unwrap();
    let json_path = vdir.join(format!("{}.json", inst.id));
    std::fs::write(&json_path, r#"{"id":"mypack","type":"release","mainClass":"net.minecraft.client.main.Main"}"#).unwrap();

    let renamed = store.rename(&inst.id, "MyPack").unwrap();
    assert_eq!(renamed.id, "MyPack");
    let new_json = store.versions_dir().join("MyPack").join("MyPack.json");
    assert!(new_json.is_file(), "大小写重命名后 MyPack.json 必须仍然存在");
    let text = std::fs::read_to_string(&new_json).unwrap();
    assert!(text.contains("\"MyPack\""), "版本 JSON 内 id 字段应已同步更新");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn mod_dep_alias_matches_hyphenated_mod_id() {
    use std::io::Write;
    let root = std::env::temp_dir().join(format!("pomelo-mod-alias-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let mods_dir = root.join("mods");
    std::fs::create_dir_all(&mods_dir).unwrap();

    let write_fabric_jar = |file: &str, json: &str| {
        let f = std::fs::File::create(mods_dir.join(file)).unwrap();
        let mut z = zip::ZipWriter::new(f);
        let opts = zip::write::SimpleFileOptions::default();
        z.start_file("fabric.mod.json", opts).unwrap();
        z.write_all(json.as_bytes()).unwrap();
        z.finish().unwrap();
    };

    // cloth-config 提供 cloth-config，consumer 依赖 cloth-config2（别名表应命中）
    write_fabric_jar("cloth.jar", r#"{"schemaVersion":1,"id":"cloth-config","version":"15.0.0"}"#);
    write_fabric_jar("consumer.jar", r#"{"schemaVersion":1,"id":"my-mod","version":"1.0.0","depends":{"cloth-config2":">=15.0"}}"#);

    let missing = pomelo_core::instance::content::check_missing_mod_deps(&root, "fabric");
    assert!(missing.is_empty(), "cloth-config 应满足 cloth-config2 别名依赖，但误报: {missing:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn custom_java_rejects_invalid_file_and_persists_valid_runtime() {
    let root = std::env::temp_dir().join(format!("pomelo-custom-java-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();

    // 不存在的路径与非 Java 文件必须拒绝
    assert!(pomelo_core::java::add_custom_java(&root, &root.join("missing.exe")).is_err());
    let dummy = root.join("not-java.txt");
    std::fs::write(&dummy, b"hello").unwrap();
    assert!(pomelo_core::java::add_custom_java(&root, &dummy).is_err());

    // 若本机已安装 Java，验证真实添加、持久化与移除闭环
    if let Some(existing) = pomelo_core::java::scan_java().first().cloned() {
        let (added, list) = pomelo_core::java::add_custom_java(&root, &existing.path).unwrap();
        assert_eq!(added.major, existing.major);
        assert!(list.iter().any(|j| j.path == existing.path && j.custom));
        let saved = pomelo_core::java::load_custom_java_paths(&root);
        assert_eq!(saved.len(), 1);
        let after_rm = pomelo_core::java::remove_custom_java(&root, &existing.path).unwrap();
        assert!(pomelo_core::java::load_custom_java_paths(&root).is_empty());
        assert!(after_rm.iter().all(|j| !j.custom || j.path != existing.path));
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn migrate_legacy_layout_moves_files_and_rewrites_java_path() {
    let root = std::env::temp_dir().join(format!("pomelo-pmcl-migrate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("java").join("zulu-21").join("bin")).unwrap();
    std::fs::create_dir_all(root.join("rules").join("crash")).unwrap();
    std::fs::create_dir_all(root.join(".minecraft").join("versions").join("demo")).unwrap();

    let old_java_bin = root.join("java").join("zulu-21").join("bin").join("javaw.exe");
    std::fs::write(&old_java_bin, b"fake").unwrap();
    std::fs::write(root.join("accounts.json"), b"[]").unwrap();
    std::fs::write(root.join("rules").join("crash").join("default.toml"), b"").unwrap();
    let mut cfg = pomelo_core::config::AppConfig::default();
    cfg.java_path = old_java_bin.display().to_string();
    pomelo_core::config::save_config(&root, &cfg).unwrap();
    std::fs::write(
        root.join(".minecraft").join("versions").join("demo").join("pomelo.json"),
        serde_json::json!({ "id": "demo", "java_path": old_java_bin.display().to_string() }).to_string(),
    )
    .unwrap();

    let pmcl = pomelo_core::config::migrate_legacy_layout(&root);
    assert_eq!(pmcl, root.join("PMCL"));
    assert!(pmcl.join("config.json").is_file());
    assert!(pmcl.join("accounts.json").is_file());
    assert!(pmcl.join("rules").join("crash").join("default.toml").is_file());
    assert!(!root.join("config.json").exists());
    assert!(!root.join("accounts.json").exists());
    assert!(!root.join("java").exists());

    let expected_new_java = pmcl.join("java").join("zulu-21").join("bin").join("javaw.exe").display().to_string();
    let loaded_cfg = pomelo_core::config::load_config(&pmcl);
    assert_eq!(loaded_cfg.java_path, expected_new_java);
    let inst_raw = std::fs::read_to_string(
        root.join(".minecraft").join("versions").join("demo").join("pomelo.json"),
    )
    .unwrap();
    let inst_val: serde_json::Value = serde_json::from_str(&inst_raw).unwrap();
    assert_eq!(inst_val.get("java_path").and_then(|v| v.as_str()), Some(expected_new_java.as_str()));

    // 幂等性验证：二次调用不报错且保持数据完整
    let pmcl2 = pomelo_core::config::migrate_legacy_layout(&root);
    assert_eq!(pmcl2, pmcl);
    assert!(pmcl2.join("config.json").is_file());
    let _ = std::fs::remove_dir_all(&root);
}
