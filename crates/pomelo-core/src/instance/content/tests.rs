use super::*;
use std::fs;
use std::path::Path;

#[test]
fn reads_level_name_inside_data_compound() {
    let world = "柚子小镇".as_bytes();
    let mut nbt = vec![10, 0, 0];
    nbt.push(10);
    nbt.extend_from_slice(&4u16.to_be_bytes());
    nbt.extend_from_slice(b"Data");
    nbt.push(8);
    nbt.extend_from_slice(&9u16.to_be_bytes());
    nbt.extend_from_slice(b"LevelName");
    nbt.extend_from_slice(&(world.len() as u16).to_be_bytes());
    nbt.extend_from_slice(world);
    nbt.push(0);
    nbt.push(0);
    assert_eq!(level_name_from_nbt(&nbt).as_deref(), Some("柚子小镇"));
}

#[test]
fn deletes_named_jar_and_rejects_path_escape() {
    let dir = std::env::temp_dir().join(format!("pomelo-mod-del-{}", std::process::id()));
    let mods = dir.join("mods");
    fs::create_dir_all(&mods).unwrap();
    fs::write(mods.join("keep.jar"), b"a").unwrap();
    fs::write(mods.join("gone.jar.disabled"), b"b").unwrap();
    delete_mod(&dir, "gone.jar").unwrap();
    assert!(!mods.join("gone.jar").exists());
    assert!(!mods.join("gone.jar.disabled").exists());
    assert!(mods.join("keep.jar").is_file());
    assert!(delete_mod(&dir, "../keep.jar").is_err());
    assert!(safe_file_name("C:evil.jar").is_none());
    assert!(mods.join("keep.jar").is_file());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn resourcepack_and_shader_roundtrip() {
    let dir = std::env::temp_dir().join(format!("pomelo-rp-sh-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("resourcepacks")).unwrap();
    fs::create_dir_all(dir.join("shaderpacks")).unwrap();
    fs::write(dir.join("resourcepacks").join("a.zip"), b"a").unwrap();
    fs::write(dir.join("resourcepacks").join("b.zip"), b"b").unwrap();
    fs::write(dir.join("options.txt"), "fov:70.0\n").unwrap();

    write_enabled_resourcepacks(&dir, &["b.zip".into(), "a.zip".into()]).unwrap();
    let list = list_resourcepacks(&dir);
    assert_eq!(list[0], ResourcePackInfo { name: "b.zip".into(), enabled: true });
    assert_eq!(list[1], ResourcePackInfo { name: "a.zip".into(), enabled: true });
    assert!(fs::read_to_string(dir.join("options.txt")).unwrap().contains("fov:70.0"));

    fs::write(dir.join("shaderpacks").join("bsl.zip"), b"s").unwrap();
    set_active_shader(&dir, Some("bsl.zip")).unwrap();
    assert_eq!(read_active_shader(&dir).as_deref(), Some("bsl.zip"));
    set_active_shader(&dir, None).unwrap();
    assert_eq!(read_active_shader(&dir), None);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn servers_dat_roundtrip() {
    let raw = servers_to_nbt(&[
        ServerEntry { name: "柚子".into(), ip: "mc.example:25565".into() },
        ServerEntry { name: "本地".into(), ip: "127.0.0.1".into() },
    ]);
    let list = servers_from_nbt(&raw).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].name, "柚子");
    assert_eq!(list[1].ip, "127.0.0.1");
}

#[test]
fn servers_dat_reads_both_plain_and_legacy_gzip() {
    use std::io::Write;
    let dir = std::env::temp_dir().join(format!("pomelo-servers-nbt-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let entries = vec![ServerEntry {
        name: "柚子服".into(),
        ip: "play.example.com".into(),
    }];
    save_servers(&dir, &entries).unwrap();
    let plain_bytes = fs::read(dir.join("servers.dat")).unwrap();
    assert!(!(plain_bytes.len() >= 2 && plain_bytes[0] == 0x1f && plain_bytes[1] == 0x8b));
    assert_eq!(list_servers(&dir), entries);

    // 兼容旧版 Gzip 压缩的 servers.dat
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(&plain_bytes).unwrap();
    fs::write(dir.join("servers.dat"), enc.finish().unwrap()).unwrap();
    assert_eq!(list_servers(&dir), entries);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn inspects_fabric_and_forge_mod_jars() {
    use std::io::Write;
    let dir = std::env::temp_dir().join(format!("pomelo-mod-meta-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let mods = dir.join("mods");
    fs::create_dir_all(&mods).unwrap();

    let write_jar = |fname: &str, entry: &str, body: &str| {
        let f = fs::File::create(mods.join(fname)).unwrap();
        let mut zip = zip::ZipWriter::new(f);
        zip.start_file(entry, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
        zip.finish().unwrap();
    };

    write_jar(
        "sodium.jar",
        "fabric.mod.json",
        r#"{"id":"sodium","name":"Sodium","version":"0.6.13","description":"Fast renderer"}"#,
    );
    write_jar(
        "jei.jar",
        "META-INF/mods.toml",
        "[[mods]]\nmodId=\"jei\"\ndisplayName=\"Just Enough Items\"\nversion=\"15.2.0\"",
    );
    write_jar(
        "neo.jar.disabled",
        "META-INF/neoforge.mods.toml",
        "[[mods]]\nmodId=\"mekanism\"\ndisplayName=\"Mekanism\"\nversion=\"10.7.0\"",
    );

    let listed = list_mods(&dir);
    assert_eq!(listed.len(), 3);
    let jei = listed.iter().find(|m| m.name == "jei.jar").unwrap();
    assert_eq!(jei.display_name.as_deref(), Some("Just Enough Items"));
    assert_eq!(jei.loaders, vec!["forge"]);

    let neo = listed.iter().find(|m| m.name == "neo.jar").unwrap();
    assert!(!neo.enabled);
    assert_eq!(neo.mod_id.as_deref(), Some("mekanism"));
    assert_eq!(neo.loaders, vec!["neoforge"]);

    let sod = listed.iter().find(|m| m.name == "sodium.jar").unwrap();
    assert_eq!(sod.version.as_deref(), Some("0.6.13"));
    assert_eq!(sod.loaders, vec!["fabric"]);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn detects_installed_and_disabled_dependency_mods() {
    let mods = vec![
        ModFile {
            name: "fabric-api-0.105.0+1.21.1.jar".into(),
            enabled: true,
            bytes: 100,
            mod_id: Some("fabric-api".into()),
            provides: vec!["fabric".into()],
            display_name: Some("Fabric API".into()),
            version: Some("0.105.0".into()),
            description: None,
            loaders: vec!["fabric".into()],
        },
        ModFile {
            name: "architectury-13.0.8-fabric.jar".into(),
            enabled: true,
            bytes: 100,
            mod_id: Some("architectury".into()),
            provides: vec![],
            display_name: Some("Architectury".into()),
            version: Some("13.0.8".into()),
            description: None,
            loaders: vec!["fabric".into()],
        },
        ModFile {
            name: "yet_another_config_lib_v3-3.6.1.jar".into(),
            enabled: false,
            bytes: 100,
            mod_id: Some("yet_another_config_lib_v3".into()),
            provides: vec![],
            display_name: Some("YetAnotherConfigLib".into()),
            version: Some("3.6.1".into()),
            description: None,
            loaders: vec!["fabric".into()],
        },
    ];

    assert_eq!(
        find_local_mod_match(&mods, "fabric-api", Some("Fabric API")),
        Some(LocalModMatch::Enabled("fabric-api-0.105.0+1.21.1.jar".into()))
    );
    assert_eq!(
        find_local_mod_match(&mods, "architectury-api", Some("Architectury API")),
        Some(LocalModMatch::Enabled("architectury-13.0.8-fabric.jar".into()))
    );
    assert_eq!(
        find_local_mod_match(&mods, "yacl", Some("YetAnotherConfigLib")),
        Some(LocalModMatch::Disabled("yet_another_config_lib_v3-3.6.1.jar".into()))
    );
    assert_eq!(
        find_local_mod_match(&mods, "cloth-config", Some("Cloth Config API")),
        None
    );
}

#[test]
fn detects_missing_and_disabled_mod_deps_and_respects_nested_jars() {
    use std::io::Write;
    let root = std::env::temp_dir().join(format!("pomelo-preflight-{}", std::process::id()));
    let mods = root.join("mods");
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&mods).unwrap();

    let make_jar = |path: &Path, entries: &[(&str, &[u8])]| {
        let file = fs::File::create(path).unwrap();
        let mut z = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default();
        for (name, data) in entries {
            z.start_file(*name, opts).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap();
    };

    let mut nested_buf = std::io::Cursor::new(Vec::new());
    {
        let mut nz = zip::ZipWriter::new(&mut nested_buf);
        nz.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default()).unwrap();
        nz.write_all(br#"{"id":"embedded-lib","version":"1.0.0"}"#).unwrap();
        nz.finish().unwrap();
    }
    make_jar(
        &mods.join("cool-mod.jar"),
        &[
            (
                "fabric.mod.json",
                br#"{"id":"cool-mod","name":"Cool Mod","depends":{"minecraft":">=1.21","fabricloader":">=0.16","cloth-config":"*","architectury":"*","embedded-lib":"*"}}"#,
            ),
            ("META-INF/jars/embedded-lib.jar", nested_buf.get_ref()),
        ],
    );
    make_jar(
        &mods.join("cloth-config-15.0.jar.disabled"),
        &[("fabric.mod.json", br#"{"id":"cloth-config","version":"15.0"}"#)],
    );

    let missing = check_missing_mod_deps(&root, "fabric");
    assert_eq!(missing.len(), 2);
    let arch = missing.iter().find(|m| m.dep_id == "architectury").unwrap();
    assert_eq!(arch.disabled_file, None);
    assert_eq!(arch.required_by, vec!["Cool Mod".to_string()]);

    let cloth = missing.iter().find(|m| m.dep_id == "cloth-config").unwrap();
    assert_eq!(cloth.disabled_file.as_deref(), Some("cloth-config-15.0.jar.disabled"));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn prune_save_backups_keeps_newest_and_ignores_other_worlds() {
    let root = std::env::temp_dir().join(format!("pomelo-prune-saves-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let backups = root.join("backups");
    fs::create_dir_all(&backups).unwrap();

    for dir in [
        "world-100",
        "world-200",
        "world-200-2",
        "world-200-3",
        "world-2-1735200000",
        "other-1735200000",
    ] {
        fs::create_dir_all(backups.join(dir)).unwrap();
    }

    let removed = prune_save_backups(&root, "world", 2).unwrap();
    assert_eq!(removed, 2);
    assert!(backups.join("world-200-3").is_dir());
    assert!(backups.join("world-200-2").is_dir());
    assert!(!backups.join("world-200").exists());
    assert!(!backups.join("world-100").exists());
    assert!(backups.join("world-2-1735200000").is_dir());
    assert!(backups.join("other-1735200000").is_dir());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn backup_all_saves_with_retention_skips_empty_and_rotates_same_second() {
    let root = std::env::temp_dir().join(format!("pomelo-rotate-saves-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let inst_dir = root.join("inst");
    let game_dir = root.join("game");
    fs::create_dir_all(&inst_dir).unwrap();
    fs::create_dir_all(&game_dir).unwrap();

    // 空 saves/ 不报错且不创建 backups/ 目录
    let empty_res = backup_all_saves_with_retention(&inst_dir, &game_dir, 5).unwrap();
    assert!(empty_res.is_empty());
    assert!(!inst_dir.join("backups").exists());

    // 存在存档时同秒连续调用 4 次不覆盖，且按 retention=2 仅保留最新 2 份
    let save_dir = game_dir.join("saves").join("survival");
    fs::create_dir_all(&save_dir).unwrap();

    let mut created = Vec::new();
    for i in 0..4 {
        fs::write(save_dir.join("level.dat"), format!("test-world-{i}")).unwrap();
        let res = backup_all_saves_with_retention(&inst_dir, &game_dir, 2).unwrap();
        assert_eq!(res.len(), 1);
        created.push(res[0].clone());
    }
    let unique: std::collections::HashSet<_> = created.iter().collect();
    assert_eq!(unique.len(), 4);

    let kept: Vec<_> = fs::read_dir(inst_dir.join("backups"))
        .unwrap()
        .flatten()
        .filter(|e| e.path().is_dir())
        .collect();
    assert_eq!(kept.len(), 2);
    assert!(created[2].is_dir());
    assert!(created[3].is_dir());
    assert_eq!(fs::read_to_string(created[3].join("level.dat")).unwrap(), "test-world-3");

    let _ = fs::remove_dir_all(&root);
}
