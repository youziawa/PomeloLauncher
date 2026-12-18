use super::*;
use std::path::PathBuf;

fn temp_store(label: &str) -> (InstanceStore, PathBuf) {
    let root = std::env::temp_dir().join(format!("pomelo-iso-{}-{}", label, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    (InstanceStore::new(&root), root)
}

#[test]
fn rejects_unsafe_instance_ids() {
    assert!(validate_instance_id("").is_err());
    assert!(validate_instance_id("..").is_err());
    assert!(validate_instance_id("../evil").is_err());
    assert!(validate_instance_id("a/b").is_err());
    assert!(validate_instance_id("C:drive").is_err());
    assert!(validate_instance_id("my-survival-1.21").is_ok());
}

#[test]
fn versions_are_shared_and_game_dirs_follow_isolation() {
    let (store, root) = temp_store("paths");
    let full = store.create("完全", "1.21.1", "fabric", "full").unwrap();
    let off = store.create("共用", "1.21.1", "vanilla", "off").unwrap();
    assert_eq!(store.versions_dir(), root.join(".minecraft").join("versions"));
    assert_eq!(store.game_dir(&full.id), root.join(".minecraft").join("versions").join(&full.id));
    assert!(store.versions_dir().join(&full.id).join("pomelo.json").is_file());
    assert_eq!(store.game_dir(&off.id), store.shared_dir());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn clone_and_rename_preserve_config_and_mods() {
    let (store, root) = temp_store("clone");
    let src = store.create("原版服", "1.21.4", "fabric", "full").unwrap();
    std::fs::create_dir_all(store.game_dir(&src.id).join("mods")).unwrap();
    std::fs::write(store.game_dir(&src.id).join("mods").join("sodium.jar"), b"jar").unwrap();
    let renamed = store.rename(&src.id, "生存服").unwrap();
    assert_eq!(renamed.name, "生存服");
    assert_eq!(renamed.id, "生存服");
    assert!(store.versions_dir().join("生存服").join("pomelo.json").is_file());
    assert!(store.versions_dir().join("生存服").join("hmclversion.cfg").is_file());
    let cloned = store.clone_instance(&renamed.id, "生存服副本", false).unwrap();
    assert_eq!(cloned.mc_version, "1.21.4");
    assert!(store.game_dir(&cloned.id).join("mods").join("sodium.jar").is_file());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn legacy_per_instance_minecraft_moves_into_shared_versions() {
    let (store, root) = temp_store("legacy");
    let inst = store.create("旧实例", "1.20.1", "vanilla", "full").unwrap();
    let old = store.legacy_instance_dir(&inst.id).join(".minecraft");
    let version = old.join("versions").join("1.20.1");
    std::fs::create_dir_all(&version).unwrap();
    std::fs::write(version.join("1.20.1.jar"), b"jar").unwrap();
    std::fs::create_dir_all(old.join("mods")).unwrap();
    std::fs::write(old.join("mods").join("demo.jar"), b"mod").unwrap();
    store.ensure_layout(&inst).unwrap();
    assert!(store.versions_dir().join("1.20.1").join("1.20.1.jar").is_file());
    assert!(store.game_dir(&inst.id).join("mods").join("demo.jar").is_file());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn saves_mode_links_mods_to_the_shared_folder() {
    let (store, root) = temp_store("saves");
    let inst = store.create("存档隔离", "1.21.4", "vanilla", "saves").unwrap();
    store.ensure_layout(&inst).unwrap();
    let mods = store.game_dir(&inst.id).join("mods");
    assert!(is_reparse(&mods), "mods 应该联到公共目录");
    std::fs::write(store.shared_dir().join("mods").join("shared.jar"), b"s").unwrap();
    assert!(mods.join("shared.jar").is_file());
    store.remove_instance(&inst.id).unwrap();
    assert!(store.shared_dir().join("mods").join("shared.jar").is_file());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn delete_version_removes_files_only_when_unused() {
    let (store, root) = temp_store("delver");
    let keep = store.create("留下", "1.20.1", "vanilla", "full").unwrap();
    let drop_one = store.create("删掉", "1.20.1", "vanilla", "full").unwrap();
    let ver = store.versions_dir().join("1.20.1");
    std::fs::create_dir_all(&ver).unwrap();
    std::fs::write(ver.join("1.20.1.json"), b"{}").unwrap();
    assert!(!store.delete_version(&drop_one.id).unwrap());
    assert!(ver.join("1.20.1.json").is_file());
    assert!(store.delete_version(&keep.id).unwrap());
    assert!(!ver.exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn modded_without_launch_version_is_not_installed_and_migration_copies_files() {
    let (src, root_src) = temp_store("mig-src");
    let (dst, root_dst) = temp_store("mig-dst");

    let mut fab = src.create("模组服", "1.21.1", "fabric", "full").unwrap();
    let vbase = src.versions_dir().join("1.21.1");
    std::fs::create_dir_all(&vbase).unwrap();
    std::fs::write(vbase.join("1.21.1.json"), b"{}").unwrap();
    std::fs::write(vbase.join("1.21.1.jar"), b"jar").unwrap();
    assert!(!is_installed(&src, &fab));

    let flv = src.versions_dir().join("fabric-loader-0.16.9-1.21.1");
    std::fs::create_dir_all(&flv).unwrap();
    std::fs::write(flv.join("fabric-loader-0.16.9-1.21.1.json"), b"{}").unwrap();
    fab.launch_version = Some("fabric-loader-0.16.9-1.21.1".into());
    src.save(&fab).unwrap();
    assert!(is_installed(&src, &fab));

    let mod_file = src.game_dir(&fab.id).join("mods").join("sodium.jar");
    std::fs::write(&mod_file, b"mod").unwrap();

    let migrated = migrate_instance(&src, &dst, &fab.id, false).unwrap();
    assert!(migrated.installed);
    assert!(dst.game_dir(&migrated.id).join("mods").join("sodium.jar").is_file());
    assert!(src.load(&fab.id).is_ok());
    assert!(migrate_instance(&src, &dst, &fab.id, true).is_err());

    let (dst2, root_dst2) = temp_store("mig-dst2");
    let moved = migrate_instance(&src, &dst2, &fab.id, true).unwrap();
    assert!(dst2.game_dir(&moved.id).join("mods").join("sodium.jar").is_file());
    assert!(src.load(&fab.id).is_err());

    let _ = std::fs::remove_dir_all(&root_src);
    let _ = std::fs::remove_dir_all(&root_dst);
    let _ = std::fs::remove_dir_all(&root_dst2);
}

#[test]
fn hmcl_cfg_bidirectional_sync_preserves_unknown_fields_and_global_isolation() {
    let (store, root) = temp_store("hmcl-sync");
    let mut inst = store.create("互通测试", "1.21.1", "fabric", "full").unwrap();
    assert!(inst.uses_global);

    let mut cfg = crate::config::AppConfig::default();
    cfg.isolation = "off".into();
    assert_eq!(store.game_dir_with_config(&inst, &cfg), store.shared_dir());
    cfg.isolation = "full".into();
    assert_eq!(store.game_dir_with_config(&inst, &cfg), store.versions_dir().join(&inst.id));
    let custom_dir = root.join("custom-mc");
    cfg.isolation = "custom".into();
    cfg.custom_game_dir = custom_dir.display().to_string();
    assert_eq!(store.game_dir_with_config(&inst, &cfg), custom_dir);

    let hmcl_path = store.versions_dir().join(&inst.id).join("hmclversion.cfg");
    let mut raw: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&hmcl_path).unwrap()).unwrap();
    raw.as_object_mut().unwrap().insert("wrapper".into(), serde_json::Value::String("mangohud".into()));
    std::fs::write(&hmcl_path, serde_json::to_vec_pretty(&raw).unwrap()).unwrap();

    inst.memory_mb = 6144;
    store.save(&inst).unwrap();
    let after: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&hmcl_path).unwrap()).unwrap();
    assert_eq!(after.get("wrapper").and_then(|v| v.as_str()), Some("mangohud"));
    assert_eq!(after.get("maxMemory").and_then(|v| v.as_u64()), Some(6144));

    std::thread::sleep(std::time::Duration::from_millis(50));
    let ext_custom = root.join("hmcl-custom");
    std::fs::write(
        &hmcl_path,
        serde_json::json!({
            "usesGlobal": false,
            "gameDirType": 2,
            "gameDir": ext_custom.display().to_string(),
            "maxMemory": 8192,
            "fullscreen": true,
            "wrapper": "mangohud"
        })
        .to_string(),
    )
    .unwrap();
    let reloaded = store.load(&inst.id).unwrap();
    assert!(!reloaded.uses_global);
    assert_eq!(reloaded.isolation, "custom");
    assert_eq!(reloaded.memory_mb, 8192);
    assert!(reloaded.fullscreen);
    assert_eq!(store.game_dir_with_config(&reloaded, &cfg), ext_custom);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn rename_updates_version_dir_json_jar_and_reconciles_external_rename() {
    let (store, root) = temp_store("hmcl-rename");
    let inst = store.create("OldVer", "1.21.1", "vanilla", "full").unwrap();
    let old_dir = store.versions_dir().join(&inst.id);
    std::fs::write(old_dir.join("OldVer.json"), r#"{"id":"OldVer","jar":"OldVer"}"#).unwrap();
    std::fs::write(old_dir.join("OldVer.jar"), b"fake-jar").unwrap();

    let renamed = store.rename(&inst.id, "NewVer").unwrap();
    assert_eq!(renamed.id, "NewVer");
    assert!(!old_dir.exists());
    let new_dir = store.versions_dir().join("NewVer");
    assert!(new_dir.join("NewVer.jar").is_file());
    let json_val: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(new_dir.join("NewVer.json")).unwrap()).unwrap();
    assert_eq!(json_val.get("id").and_then(|v| v.as_str()), Some("NewVer"));
    assert_eq!(json_val.get("jar").and_then(|v| v.as_str()), Some("NewVer"));

    let ext_dir = store.versions_dir().join("RenamedByHMCL");
    std::fs::rename(&new_dir, &ext_dir).unwrap();
    let listed = store.list();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, "RenamedByHMCL");
    assert_eq!(listed[0].name, "RenamedByHMCL");
    assert!(store.load("RenamedByHMCL").is_ok());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn duplicate_and_invalid_instance_names_are_rejected() {
    let (store, root) = temp_store("name-validation");
    let a = store.create("MyPack", "1.21.1", "fabric", "full").unwrap();
    assert_eq!(a.id, "MyPack");

    assert!(store.create("MyPack", "1.21.1", "vanilla", "full").is_err());
    assert!(store.create("mypack", "1.21.1", "fabric", "full").is_err());
    assert!(store.create("  MyPack  ", "1.21.4", "neoforge", "full").is_err());
    assert!(store.create("   ", "1.21.1", "vanilla", "full").is_err());
    assert!(store.create("a/b", "1.21.1", "vanilla", "full").is_err());
    assert!(store.create("pack:1", "1.21.1", "vanilla", "full").is_err());
    assert!(store.create("pack..", "1.21.1", "vanilla", "full").is_err());
    assert!(store.create("CON", "1.21.1", "vanilla", "full").is_err());
    assert!(store.create(&"a".repeat(61), "1.21.1", "vanilla", "full").is_err());

    assert!(store.clone_instance(&a.id, "mypack", false).is_err());
    let b = store.create("OtherPack", "1.21.1", "vanilla", "full").unwrap();
    assert!(store.rename(&b.id, "MyPack").is_err());
    assert!(store.rename(&b.id, "mypack").is_err());

    let base_dir = store.versions_dir().join("1.21.1");
    std::fs::create_dir_all(&base_dir).unwrap();
    std::fs::write(base_dir.join("1.21.1.json"), r#"{"id":"1.21.1"}"#).unwrap();
    assert!(store.create("1.21.1", "1.21.1", "fabric", "full").is_err());
    assert!(store.create("1.21.1", "1.21.1", "vanilla", "full").is_ok());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn modpack_delta_removes_only_obsolete_unprotected_files() {
    let (_store, root) = temp_store("modpack-delta");
    let game = root.join("game");
    std::fs::create_dir_all(game.join("mods")).unwrap();
    std::fs::create_dir_all(game.join("saves/world1")).unwrap();
    std::fs::write(game.join("mods/old-mod.jar"), b"old").unwrap();
    std::fs::write(game.join("mods/kept-mod.jar"), b"kept").unwrap();
    std::fs::write(game.join("mods/user-extra.jar"), b"user").unwrap();
    std::fs::write(game.join("saves/world1/level.dat"), b"save").unwrap();
    std::fs::write(game.join("options.txt"), b"opts").unwrap();

    let old_managed = vec![
        "mods/old-mod.jar".into(),
        "mods/kept-mod.jar".into(),
        "saves/world1/level.dat".into(),
        "options.txt".into(),
    ];
    let new_managed = vec!["mods/kept-mod.jar".into(), "mods/new-mod.jar".into()];
    let removed = compute_modpack_removed_files(&old_managed, &new_managed);
    assert_eq!(removed, vec!["mods/old-mod.jar".to_string()]);

    let count = remove_managed_files(&game, &removed);
    assert_eq!(count, 1);
    assert!(!game.join("mods/old-mod.jar").exists());
    assert!(game.join("mods/kept-mod.jar").is_file());
    assert!(game.join("mods/user-extra.jar").is_file());
    assert!(game.join("saves/world1/level.dat").is_file());
    assert!(game.join("options.txt").is_file());

    let _ = std::fs::remove_dir_all(&root);
}
