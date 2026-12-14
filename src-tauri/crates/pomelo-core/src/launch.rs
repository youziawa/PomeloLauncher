//! 启动流水线：classpath 组装、参数求值/替换、GC/窗口/自动进服参数、进程拉起与日志管道。

use crate::auth::OfflineAccount;
use crate::error::{PomeloError, Result};
use crate::instance::Instance;
use crate::meta::{
    classpath_libraries, library_path, rules_allow, Env, ResolvedVersion, Rule,
};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// 决定游戏会不会向会话服务器要皮肤。外置登录必须是 `mojang`，离线才是 `legacy`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionKind {
    Offline,
    Microsoft,
    Yggdrasil,
}

pub fn auth_user_type(kind: SessionKind) -> &'static str {
    match kind {
        SessionKind::Microsoft => "msa",
        SessionKind::Yggdrasil => "mojang",
        SessionKind::Offline => "legacy",
    }
}

/// 外置登录的规范要求 UUID 不带连字符，游戏才会拿它去会话服务器查材质。
pub fn auth_uuid(kind: SessionKind, uuid: &str) -> String {
    if kind == SessionKind::Yggdrasil {
        uuid.chars().filter(|c| *c != '-').collect()
    } else {
        uuid.to_string()
    }
}

#[derive(Debug, Clone)]
pub struct LaunchPaths {
    pub game_dir: PathBuf,
    pub libraries_dir: PathBuf,
    pub assets_dir: PathBuf,
    pub natives_dir: PathBuf,
    pub client_jar: PathBuf,
}

pub fn classpath_separator() -> char {
    if cfg!(windows) {
        ';'
    } else {
        ':'
    }
}

/// 组装 classpath：规则允许的库 + 客户端 jar（保持顺序并去重）
pub fn build_classpath(version: &ResolvedVersion, env: &Env, paths: &LaunchPaths) -> String {
    let mut entries: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for lib in classpath_libraries(version, env) {
        let rel = lib
            .downloads
            .as_ref()
            .and_then(|d| d.artifact.as_ref())
            .and_then(|a| a.path.clone())
            .or_else(|| library_path(&lib.name));
        if let Some(rel) = rel {
            let entry = paths
                .libraries_dir
                .join(rel)
                .to_string_lossy()
                .replace('\\', "/");
            if seen.insert(entry.clone()) {
                entries.push(entry);
            }
        }
    }
    let client = paths.client_jar.to_string_lossy().replace('\\', "/");
    if seen.insert(client.clone()) {
        entries.push(client);
    }
    entries.join(&classpath_separator().to_string())
}

fn eval_argument(value: &Value, env: &Env) -> Vec<String> {
    match value {
        Value::String(s) => vec![s.clone()],
        Value::Array(items) => items
            .iter()
            .filter_map(|v| v.as_str().map(String::from))
            .collect(),
        Value::Object(map) => {
            let rules: Vec<Rule> = map
                .get("rules")
                .and_then(|r| serde_json::from_value(r.clone()).ok())
                .unwrap_or_default();
            if !rules_allow(&rules, env) {
                return Vec::new();
            }
            match map.get("value") {
                Some(Value::String(s)) => vec![s.clone()],
                Some(Value::Array(items)) => items
                    .iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect(),
                _ => Vec::new(),
            }
        }
        _ => Vec::new(),
    }
}

fn substitute(template: &str, vars: &HashMap<&str, String>) -> String {
    let mut out = template.to_string();
    for (key, value) in vars {
        out = out.replace(&format!("${{{}}}", key), value);
    }
    out
}

fn gc_flags(gc: Option<&str>) -> &'static [&'static str] {
    match gc.map(str::trim).unwrap_or("default") {
        "g1" => &[
            "-XX:+UseG1GC",
            "-XX:+UnlockExperimentalVMOptions",
            "-XX:G1NewSizePercent=20",
            "-XX:G1ReservePercent=20",
            "-XX:MaxGCPauseMillis=50",
            "-XX:G1HeapRegionSize=32M",
        ],
        "zgc" => &["-XX:+UseZGC"],
        "shenandoah" => &["-XX:+UseShenandoahGC"],
        _ => &[],
    }
}

/// 按 shell 规则切分用户自定义 JVM 参数（支持单/双引号包裹路径）。
pub fn split_args(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for ch in raw.chars() {
        match (quote, ch) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => cur.push(c),
            (None, '"') | (None, '\'') => quote = Some(ch),
            (None, c) if c.is_whitespace() => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            (None, c) => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn supports_quick_play(mc_version: &str) -> bool {
    let nums: Vec<u32> = mc_version
        .trim()
        .split('.')
        .filter_map(|p| p.split('-').next()?.parse::<u32>().ok())
        .collect();
    let major = nums.first().copied().unwrap_or(1);
    let minor = nums.get(1).copied().unwrap_or(0);
    major >= 2 || (major == 1 && minor >= 20)
}

/// 构建完整命令行参数（java 之后的部分），纯函数便于测试。
pub fn build_arguments(
    version: &ResolvedVersion,
    paths: &LaunchPaths,
    instance: &Instance,
    account: &OfflineAccount,
    memory_mb: u32,
    session: SessionKind,
    env: &Env,
) -> Result<Vec<String>> {
    build_arguments_with_server(version, paths, instance, account, memory_mb, session, env, None)
}

#[allow(clippy::too_many_arguments)]
pub fn build_arguments_with_server(
    version: &ResolvedVersion,
    paths: &LaunchPaths,
    instance: &Instance,
    account: &OfflineAccount,
    memory_mb: u32,
    session: SessionKind,
    env: &Env,
    server_override: Option<&str>,
) -> Result<Vec<String>> {
    let cp = build_classpath(version, env, paths);
    let client_jar_name = paths
        .client_jar
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("client.jar")
        .to_string();
    let mut vars: HashMap<&str, String> = HashMap::new();
    vars.insert("natives_directory", paths.natives_dir.to_string_lossy().replace('\\', "/"));
    vars.insert("launcher_name", "PomeloLauncher".into());
    vars.insert("launcher_version", env!("CARGO_PKG_VERSION").into());
    vars.insert("classpath", cp);
    vars.insert("classpath_separator", classpath_separator().to_string());
    vars.insert("primary_jar_name", client_jar_name.clone());
    vars.insert("library_directory", paths.libraries_dir.to_string_lossy().replace('\\', "/"));
    vars.insert("version_name", version.id.clone());
    vars.insert("game_directory", paths.game_dir.to_string_lossy().replace('\\', "/"));
    vars.insert("assets_root", paths.assets_dir.to_string_lossy().replace('\\', "/"));
    vars.insert("game_assets", paths.assets_dir.to_string_lossy().replace('\\', "/"));
    vars.insert("assets_index_name", version.assets.clone());
    vars.insert("auth_player_name", account.name.clone());
    vars.insert("auth_uuid", auth_uuid(session, &account.uuid));
    vars.insert("auth_access_token", account.access_token.clone());
    vars.insert("auth_session", account.access_token.clone());
    vars.insert("user_properties", "{}".into());
    vars.insert("clientid", String::new());
    vars.insert("auth_xuid", String::new());
    vars.insert("user_type", auth_user_type(session).into());
    vars.insert("version_type", "release".into());

    let mut args: Vec<String> = vec![
        format!("-Xmx{}M", memory_mb.max(512)),
        "-Dfile.encoding=UTF-8".to_string(),
    ];
    for flag in gc_flags(instance.gc.as_deref()) {
        args.push((*flag).to_string());
    }
    if let Some(extra) = instance.jvm_args.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        args.extend(split_args(extra));
    }

    let mut jvm: Vec<String> = version
        .arguments
        .jvm
        .iter()
        .flat_map(|v| eval_argument(v, env))
        .collect();
    if jvm.is_empty() {
        jvm = vec![
            "-Djava.library.path=${natives_directory}".into(),
            "-cp".into(),
            "${classpath}".into(),
        ];
    }
    let mut jvm_substituted: Vec<String> = jvm.iter().map(|s| substitute(s, &vars)).collect();
    if version.main_class.contains("BootstrapLauncher") {
        for arg in &mut jvm_substituted {
            if let Some(list) = arg.strip_prefix("-DignoreList=") {
                if !list.split(',').any(|item| item.trim() == client_jar_name) {
                    if list.is_empty() {
                        *arg = format!("-DignoreList={client_jar_name}");
                    } else {
                        *arg = format!("-DignoreList={list},{client_jar_name}");
                    }
                }
            }
        }
    }
    args.extend(jvm_substituted);

    args.push(version.main_class.clone());

    let game_raw: Vec<String> = if version.arguments.game.is_empty() {
        version
            .minecraft_arguments
            .as_deref()
            .unwrap_or("")
            .split_whitespace()
            .map(String::from)
            .collect()
    } else {
        version
            .arguments
            .game
            .iter()
            .flat_map(|v| eval_argument(v, env))
            .collect()
    };
    args.extend(game_raw.iter().map(|s| substitute(s, &vars)));

    if instance.fullscreen {
        args.push("--fullscreen".into());
    } else if let (Some(w), Some(h)) = (instance.window_width, instance.window_height) {
        if w >= 320 && h >= 240 {
            args.push("--width".into());
            args.push(w.to_string());
            args.push("--height".into());
            args.push(h.to_string());
        }
    }

    let server = server_override
        .or(instance.auto_server.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(addr) = server {
        if supports_quick_play(&instance.mc_version) {
            args.push("--quickPlayMultiplayer".into());
            args.push(addr.to_string());
        } else {
            let (host, port) = match addr.rsplit_once(':') {
                Some((h, p)) if p.parse::<u16>().is_ok() => (h, p),
                _ => (addr, "25565"),
            };
            args.push("--server".into());
            args.push(host.to_string());
            args.push("--port".into());
            args.push(port.to_string());
        }
    }

    Ok(args)
}

pub fn spawn(java: &Path, args: &[String], game_dir: &Path) -> Result<Child> {
    if !java.exists() {
        return Err(PomeloError::Launch(format!("Java 不存在：{}", java.display())));
    }
    std::fs::create_dir_all(game_dir)?;
    let mut cmd = Command::new(java);
    cmd.args(args)
        .current_dir(game_dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let child = cmd
        .spawn()
        .map_err(|e| PomeloError::Launch(format!("无法启动游戏进程：{}", e)))?;
    Ok(child)
}

/// 把子进程输出追加到日志文件（供 CLI/桌面端复用）
pub fn pipe_to_log(child: &mut Child, log_path: &Path) -> Result<()> {
    pipe_to_log_with_cb(child, log_path, |_| {})
}

/// 解码子进程单行字节流：优先 UTF-8；Windows 下回退到系统 ANSI 代码页（如中文环境 GBK/CP936），避免 JVM 报错被静默丢弃。
pub fn decode_process_line(raw: &[u8]) -> String {
    let trimmed = raw
        .strip_suffix(b"\n")
        .unwrap_or(raw);
    let trimmed = trimmed.strip_suffix(b"\r").unwrap_or(trimmed);
    if trimmed.is_empty() {
        return String::new();
    }
    if let Ok(s) = std::str::from_utf8(trimmed) {
        return s.to_string();
    }
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn MultiByteToWideChar(
                code_page: u32,
                flags: u32,
                mb_str: *const u8,
                cb_mb: i32,
                wc_str: *mut u16,
                cch_wc: i32,
            ) -> i32;
        }
        const CP_ACP: u32 = 0;
        if let Ok(len) = i32::try_from(trimmed.len()) {
            // SAFETY: trimmed 为有效只读切片，先查询所需 UTF-16 长度再写入对应容量缓冲区。
            unsafe {
                let needed = MultiByteToWideChar(CP_ACP, 0, trimmed.as_ptr(), len, std::ptr::null_mut(), 0);
                if needed > 0 {
                    let mut wide = vec![0u16; needed as usize];
                    let written = MultiByteToWideChar(CP_ACP, 0, trimmed.as_ptr(), len, wide.as_mut_ptr(), needed);
                    if written > 0 {
                        wide.truncate(written as usize);
                        return String::from_utf16_lossy(&wide);
                    }
                }
            }
        }
    }
    String::from_utf8_lossy(trimmed).into_owned()
}

/// 把子进程输出落盘并回调每一行（自动过滤包含 accessToken 的行）。
pub fn pipe_to_log_with_cb<F>(child: &mut Child, log_path: &Path, on_line: F) -> Result<()>
where
    F: Fn(&str) + Send + Sync + 'static,
{
    use std::io::{BufRead, BufReader, Write};
    use std::sync::Arc;
    if let Some(dir) = log_path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(log_path)?;
    let file = Arc::new(std::sync::Mutex::new(file));
    let cb = Arc::new(on_line);
    if let Some(stdout) = child.stdout.take() {
        let f = file.clone();
        let cb2 = cb.clone();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut buf = Vec::new();
            loop {
                buf.clear();
                match reader.read_until(b'\n', &mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let line = decode_process_line(&buf);
                        let safe = if line.contains("accessToken") { "<redacted>" } else { &line };
                        if let Ok(mut g) = f.lock() {
                            let _ = writeln!(g, "{safe}");
                            let _ = g.flush();
                        }
                        cb2(safe);
                    }
                }
            }
        });
    }
    if let Some(stderr) = child.stderr.take() {
        let f = file;
        let cb2 = cb;
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stderr);
            let mut buf = Vec::new();
            loop {
                buf.clear();
                match reader.read_until(b'\n', &mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let line = decode_process_line(&buf);
                        let safe = if line.contains("accessToken") { "<redacted>" } else { &line };
                        if let Ok(mut g) = f.lock() {
                            let _ = writeln!(g, "{safe}");
                            let _ = g.flush();
                        }
                        cb2(safe);
                    }
                }
            }
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yggdrasil_session_asks_for_textures() {
        assert_eq!(auth_user_type(SessionKind::Yggdrasil), "mojang");
        assert_eq!(auth_user_type(SessionKind::Offline), "legacy");
        assert_eq!(
            auth_uuid(SessionKind::Yggdrasil, "853c80ef-3c37-49fd-aa65-1916498c2eab"),
            "853c80ef3c3749fdaa651916498c2eab"
        );
    }

    #[test]
    fn splits_quoted_jvm_args_and_checks_quick_play() {
        assert_eq!(split_args(r#"-Dfoo="a b" -XX:+UseZGC"#), vec!["-Dfoo=a b", "-XX:+UseZGC"]);
        assert!(supports_quick_play("1.20.1"));
        assert!(supports_quick_play("26.3"));
        assert!(!supports_quick_play("1.19.4"));
    }

    #[test]
    fn substitutes_classpath_separator_and_bootstrap_ignore_list() {
        use crate::meta::{resolve_chain, Arguments, Library, VersionJson};
        let vanilla = VersionJson {
            id: "1.20.1".into(),
            main_class: Some("net.minecraft.client.main.Main".into()),
            assets: Some("5".into()),
            libraries: vec![Library { name: "com.mojang:brigadier:1.1.8".into(), ..Default::default() }],
            arguments: Some(Arguments {
                jvm: vec![Value::String("-cp".into()), Value::String("${classpath}".into())],
                game: vec![Value::String("--version".into()), Value::String("${version_name}".into())],
            }),
            ..Default::default()
        };
        let forge = VersionJson {
            id: "1.20.1-forge-47.3.0".into(),
            inherits_from: Some("1.20.1".into()),
            main_class: Some("cpw.mods.bootstraplauncher.BootstrapLauncher".into()),
            libraries: vec![Library { name: "cpw.mods:bootstraplauncher:1.1.2".into(), ..Default::default() }],
            arguments: Some(Arguments {
                jvm: vec![
                    Value::String("-DignoreList=bootstraplauncher,securejarhandler".into()),
                    Value::String("-p".into()),
                    Value::String("${library_directory}/a.jar${classpath_separator}${library_directory}/b.jar".into()),
                ],
                game: vec![Value::String("--fml.forgeVersion".into()), Value::String("47.3.0".into())],
            }),
            ..Default::default()
        };
        let resolved = resolve_chain(&[forge, vanilla]).unwrap();
        let inst = Instance {
            id: "forge-test".into(),
            name: "ForgeTest".into(),
            mc_version: "1.20.1".into(),
            loader: "forge".into(),
            loader_version: Some("47.3.0".into()),
            created_at: "2026-12-01 00:00".into(),
            memory_mb: 4096,
            java_path: None,
            installed: true,
            last_played: None,
            launch_version: Some("1.20.1-forge-47.3.0".into()),
            uses_global: false,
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
        let paths = LaunchPaths {
            game_dir: PathBuf::from("/tmp/game"),
            libraries_dir: PathBuf::from("/tmp/libs"),
            assets_dir: PathBuf::from("/tmp/assets"),
            natives_dir: PathBuf::from("/tmp/natives"),
            client_jar: PathBuf::from("/tmp/versions/1.20.1/1.20.1.jar"),
        };
        let args = build_arguments(
            &resolved,
            &paths,
            &inst,
            &OfflineAccount::new("Tester"),
            4096,
            SessionKind::Offline,
            &Env::current(),
        )
        .unwrap();
        let joined = args.join(" ");
        assert!(!joined.contains("${classpath_separator}"), "未替换 classpath_separator: {joined}");
        assert!(joined.contains("-DignoreList=bootstraplauncher,securejarhandler,1.20.1.jar"));
        assert!(joined.contains("cpw.mods.bootstraplauncher.BootstrapLauncher"));
        assert!(joined.contains("--fml.forgeVersion 47.3.0"));
    }

    #[test]
    fn fabric_and_legacy_forge_arguments_work() {
        use crate::meta::{resolve_chain, Arguments, Library, VersionJson};
        let vanilla_legacy = VersionJson {
            id: "1.12.2".into(),
            main_class: Some("net.minecraft.client.main.Main".into()),
            assets: Some("1.12".into()),
            minecraft_arguments: Some("--username ${auth_player_name} --gameDir ${game_directory}".into()),
            ..Default::default()
        };
        let forge_legacy = VersionJson {
            id: "1.12.2-forge-14.23.5.2860".into(),
            inherits_from: Some("1.12.2".into()),
            main_class: Some("net.minecraft.launchwrapper.Launch".into()),
            libraries: vec![Library { name: "net.minecraftforge:forge:1.12.2-14.23.5.2860".into(), ..Default::default() }],
            minecraft_arguments: Some(
                "--username ${auth_player_name} --gameDir ${game_directory} --tweakClass net.minecraftforge.fml.common.launcher.FMLTweaker".into(),
            ),
            ..Default::default()
        };
        let resolved = resolve_chain(&[forge_legacy, vanilla_legacy]).unwrap();
        let inst = Instance {
            id: "1.12.2-forge".into(),
            name: "LegacyForge".into(),
            mc_version: "1.12.2".into(),
            loader: "forge".into(),
            loader_version: Some("14.23.5.2860".into()),
            created_at: "2026-12-01 00:00".into(),
            memory_mb: 2048,
            java_path: None,
            installed: true,
            last_played: None,
            launch_version: Some("1.12.2-forge-14.23.5.2860".into()),
            uses_global: false,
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
        let paths = LaunchPaths {
            game_dir: PathBuf::from("/tmp/1.12.2"),
            libraries_dir: PathBuf::from("/tmp/libs"),
            assets_dir: PathBuf::from("/tmp/assets"),
            natives_dir: PathBuf::from("/tmp/natives"),
            client_jar: PathBuf::from("/tmp/versions/1.12.2/1.12.2.jar"),
        };
        let args = build_arguments(
            &resolved,
            &paths,
            &inst,
            &OfflineAccount::new("Steve"),
            2048,
            SessionKind::Offline,
            &Env::current(),
        )
        .unwrap();
        let joined = args.join(" ");
        assert!(joined.contains("net.minecraft.launchwrapper.Launch"));
        assert!(joined.contains("--tweakClass net.minecraftforge.fml.common.launcher.FMLTweaker"));
        assert!(!joined.contains("${"));

        // Fabric
        let vanilla_modern = VersionJson {
            id: "1.21.4".into(),
            main_class: Some("net.minecraft.client.main.Main".into()),
            assets: Some("19".into()),
            arguments: Some(Arguments {
                jvm: vec![Value::String("-cp".into()), Value::String("${classpath}".into())],
                game: vec![Value::String("--gameDir".into()), Value::String("${game_directory}".into())],
            }),
            ..Default::default()
        };
        let fabric = VersionJson {
            id: "fabric-loader-0.16.10-1.21.4".into(),
            inherits_from: Some("1.21.4".into()),
            main_class: Some("net.fabricmc.loader.impl.launch.knot.KnotClient".into()),
            libraries: vec![Library { name: "net.fabricmc:fabric-loader:0.16.10".into(), ..Default::default() }],
            ..Default::default()
        };
        let resolved_fab = resolve_chain(&[fabric, vanilla_modern]).unwrap();
        let mut fab_inst = inst.clone();
        fab_inst.loader = "fabric".into();
        fab_inst.launch_version = Some("fabric-loader-0.16.10-1.21.4".into());
        let fab_args = build_arguments(
            &resolved_fab,
            &paths,
            &fab_inst,
            &OfflineAccount::new("Steve"),
            4096,
            SessionKind::Offline,
            &Env::current(),
        )
        .unwrap();
        let fab_joined = fab_args.join(" ");
        assert!(fab_joined.contains("net.fabricmc.loader.impl.launch.knot.KnotClient"));
        assert!(fab_joined.contains("fabric-loader-0.16.10.jar"));
    }

    #[test]
    fn decodes_utf8_and_non_utf8_gbk_lines_without_dropping() {
        assert_eq!(decode_process_line(b"hello world\r\n"), "hello world");
        // "错误: 找不到主类\r\n" in GBK
        let gbk = b"\xb4\xed\xce\xf3: \xd5\xd2\xb2\xbb\xb5\xbd\xd6\xf7\xc0\xe0\r\n";
        let decoded = decode_process_line(gbk);
        assert!(!decoded.is_empty(), "non-UTF8 JVM line must not be dropped");
        assert!(decoded.contains(':'));
    }
}
