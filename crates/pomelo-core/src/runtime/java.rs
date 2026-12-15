//! Java 运行时扫描与按 MC 版本匹配。

use crate::error::{PomeloError, Result};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// 不弹出控制台窗口。从 GUI 进程拉起 java.exe 时，Windows 默认会闪一个终端。
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

fn hidden(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct JavaRuntime {
    pub path: PathBuf,
    pub major: u32,
    pub full_version: String,
    pub custom: bool,
}

/// 解析 `java -version` 输出（stderr）中的版本号：`1.8.0_411` / `21.0.5` / `17.0.9`
pub fn parse_java_version(output: &str) -> Option<(u32, String)> {
    for line in output.lines() {
        let l = line.trim();
        let rest = if let Some(r) = l.strip_prefix("java version \"") {
            r
        } else if let Some(r) = l.strip_prefix("openjdk version \"") {
            r
        } else {
            continue;
        };
        let end = rest.find('"')?;
        let full = &rest[..end];
        let major = if let Some(v) = full.strip_prefix("1.") {
            v.split('.').next()?.parse::<u32>().ok()?
        } else {
            full.split('.').next()?.parse::<u32>().ok()?
        };
        return Some((major, full.to_string()));
    }
    None
}

/// 探测单个 java 可执行文件
pub fn probe_java(path: &Path) -> Option<JavaRuntime> {
    if !path.exists() {
        return None;
    }
    let probe_bin: PathBuf = if cfg!(windows)
        && path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("javaw.exe"))
    {
        let sibling = path.with_file_name("java.exe");
        if sibling.is_file() {
            sibling
        } else {
            path.to_path_buf()
        }
    } else {
        path.to_path_buf()
    };
    let error_file = if cfg!(windows) {
        "-XX:ErrorFile=NUL"
    } else {
        "-XX:ErrorFile=/dev/null"
    };
    // 小堆 + 串行 GC：只读版本号，避免每个 java 都预留约 512MB，连点时把内存打爆并写出 hs_err。
    let out = hidden(&probe_bin)
        .args([
            "-Xms8m",
            "-Xmx32m",
            "-XX:+UseSerialGC",
            error_file,
            "-XshowSettings:properties",
            "-version",
        ])
        .output()
        .ok()?;
    let mut text = String::from_utf8_lossy(&out.stdout).to_string();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    let (major, full) = parse_java_version(&text)?;
    Some(JavaRuntime { path: path.to_path_buf(), major, full_version: full, custom: false })
}

fn exe_name() -> &'static str {
    if cfg!(windows) {
        "java.exe"
    } else {
        "java"
    }
}

fn push_if_java(candidates: &mut Vec<PathBuf>, path: PathBuf) {
    let p = if path.is_dir() { path.join(exe_name()) } else { path };
    if p.is_file() {
        candidates.push(p);
    }
}

fn scan_common_dirs(candidates: &mut Vec<PathBuf>) {
    if cfg!(windows) {
        for base in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
            if let Ok(dir) = std::env::var(base) {
                let roots = [
                    format!("{}/Java", dir),
                    format!("{}/Eclipse Adoptium", dir),
                    format!("{}/Microsoft", dir),
                    format!("{}/Zulu", dir),
                    format!("{}/BellSoft", dir),
                    format!("{}/Amazon Corretto", dir),
                ];
                for r in roots {
                    let Ok(entries) = std::fs::read_dir(&r) else { continue };
                    for entry in entries.flatten() {
                        push_if_java(candidates, entry.path().join("bin").join(exe_name()));
                    }
                }
            }
        }
    } else {
        for root in ["/usr/lib/jvm", "/usr/local/opt/openjdk", "/Library/Java/JavaVirtualMachines"] {
            let Ok(entries) = std::fs::read_dir(root) else { continue };
            for entry in entries.flatten() {
                let p = entry.path();
                push_if_java(candidates, p.join("bin").join(exe_name()));
                push_if_java(candidates, p.join("Contents/Home/bin").join(exe_name()));
            }
        }
    }
}

static JAVA_CACHE: Mutex<Option<Vec<JavaRuntime>>> = Mutex::new(None);

/// 扫描本机 Java（PATH、JAVA_HOME、常见安装目录），去重后探测版本。
/// 结果在进程内缓存：设置页每次打开都会调用，不能每次都再拉起一批 java.exe。
pub fn scan_java() -> Vec<JavaRuntime> {
    let mut guard = JAVA_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(cached) = guard.as_ref() {
        return cached.clone();
    }
    let found = scan_java_uncached(None);
    *guard = Some(found.clone());
    found
}

/// 扫描本机 Java + 数据目录 `<data_root>/java/` 下自动下载的运行时（带缓存）。
pub fn scan_java_with_root(data_root: &Path) -> Vec<JavaRuntime> {
    let mut guard = JAVA_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(cached) = guard.as_ref() {
        return cached.clone();
    }
    let found = scan_java_uncached(Some(data_root));
    *guard = Some(found.clone());
    found
}

/// 清空缓存并重新扫描本机与 `<data_root>/java/` 运行时。
pub fn rescan_java(data_root: Option<&Path>) -> Vec<JavaRuntime> {
    let found = scan_java_uncached(data_root);
    let mut guard = JAVA_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(found.clone());
    found
}

/// Java 版本兼容性评级："recommended" | "compatible" | "incompatible"
pub fn java_compat(java_major: u32, required: u32) -> &'static str {
    if java_major == required {
        "recommended"
    } else if java_major > required {
        "compatible"
    } else {
        "incompatible"
    }
}

fn custom_java_file(data_root: &Path) -> PathBuf {
    data_root.join("java-custom.json")
}

/// 读取手动添加的自定义 Java 路径列表。
pub fn load_custom_java_paths(data_root: &Path) -> Vec<PathBuf> {
    let file = custom_java_file(data_root);
    let Ok(raw) = std::fs::read_to_string(file) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<PathBuf>>(&raw).unwrap_or_default()
}

fn save_custom_java_paths(data_root: &Path, paths: &[PathBuf]) -> Result<()> {
    let file = custom_java_file(data_root);
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let body = serde_json::to_vec_pretty(paths)
        .map_err(|e| PomeloError::Verify(format!("序列化自定义 Java 列表失败：{e}")))?;
    let tmp = file.with_extension("json.tmp");
    std::fs::write(&tmp, body)?;
    std::fs::rename(&tmp, &file)?;
    Ok(())
}

/// 将用户选择的路径（可为 java/javaw 可执行文件、bin 目录或 JDK 根目录）解析为可执行文件。
fn resolve_java_input(raw: &Path) -> PathBuf {
    if raw.is_dir() {
        if let Some(bin) = crate::runtime::find_java(raw) {
            return bin;
        }
        let direct = raw.join(exe_name());
        if direct.is_file() {
            return direct;
        }
        if cfg!(windows) {
            let javaw = raw.join("javaw.exe");
            if javaw.is_file() {
                return javaw;
            }
        }
    }
    raw.to_path_buf()
}

/// 手动添加并探测验证自定义 Java 路径，持久化到 `<data_root>/java-custom.json`。
pub fn add_custom_java(data_root: &Path, raw_path: &Path) -> Result<(JavaRuntime, Vec<JavaRuntime>)> {
    let resolved = resolve_java_input(raw_path);
    if !resolved.is_file() {
        return Err(PomeloError::NotFound(format!(
            "未找到有效的 Java 可执行文件：{}",
            raw_path.display()
        )));
    }
    let mut rt = probe_java(&resolved).ok_or_else(|| {
        PomeloError::Verify(format!(
            "无法识别所选文件为有效的 Java 运行时：{}",
            resolved.display()
        ))
    })?;
    rt.custom = true;

    let mut list = load_custom_java_paths(data_root);
    let target_canon = std::fs::canonicalize(&resolved).unwrap_or_else(|_| resolved.clone());
    let exists = list
        .iter()
        .any(|p| std::fs::canonicalize(p).unwrap_or_else(|_| p.clone()) == target_canon);
    if !exists {
        list.push(resolved);
        save_custom_java_paths(data_root, &list)?;
    }

    let runtimes = rescan_java(Some(data_root));
    Ok((rt, runtimes))
}

/// 移除手动添加的自定义 Java 记录（不删除磁盘文件）。
pub fn remove_custom_java(data_root: &Path, target_path: &Path) -> Result<Vec<JavaRuntime>> {
    let target_canon = std::fs::canonicalize(target_path).unwrap_or_else(|_| target_path.to_path_buf());
    let mut list = load_custom_java_paths(data_root);
    let before = list.len();
    list.retain(|p| {
        let p_canon = std::fs::canonicalize(p).unwrap_or_else(|_| p.clone());
        p != target_path && p_canon != target_canon
    });
    if list.len() != before {
        save_custom_java_paths(data_root, &list)?;
    }
    Ok(rescan_java(Some(data_root)))
}

fn scan_java_uncached(data_root: Option<&Path>) -> Vec<JavaRuntime> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    let mut custom_keys: HashSet<PathBuf> = HashSet::new();
    if let Some(root) = data_root {
        for p in load_custom_java_paths(root) {
            let key = std::fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
            custom_keys.insert(key);
            candidates.push(p);
        }
        let java_dir = root.join("java");
        if let Ok(entries) = std::fs::read_dir(java_dir) {
            for entry in entries.flatten() {
                if let Some(bin) = crate::runtime::find_java(&entry.path()) {
                    candidates.push(bin);
                }
            }
        }
    }
    if let Ok(java_home) = std::env::var("JAVA_HOME") {
        push_if_java(&mut candidates, PathBuf::from(java_home).join("bin").join(exe_name()));
    }
    if let Ok(path) = std::env::var("PATH") {
        let sep = if cfg!(windows) { ';' } else { ':' };
        for dir in path.split(sep) {
            let p = PathBuf::from(dir).join(exe_name());
            if p.is_file() {
                candidates.push(p);
            }
        }
    }
    scan_common_dirs(&mut candidates);

    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for cand in candidates {
        let key = std::fs::canonicalize(&cand).unwrap_or_else(|_| cand.clone());
        if !seen.insert(key.clone()) {
            continue;
        }
        if let Some(mut rt) = probe_java(&cand) {
            rt.custom = custom_keys.contains(&key);
            out.push(rt);
        }
    }
    out.sort_by(|a, b| b.major.cmp(&a.major));
    out
}

/// MC 版本 → 所需 Java 大版本（按 Mojang 官方要求；26.x 起需要 Java 25）
pub fn required_java_major(mc_version: &str) -> u32 {
    let v = mc_version.trim();
    // 远古版（b1.7.3 / a1.2.6）需要 Java 8
    if v.starts_with('b') || v.starts_with('a') {
        return 8;
    }
    let nums: Vec<u32> = v
        .split('.')
        .filter_map(|p| p.split('-').next()?.parse::<u32>().ok())
        .collect();
    let (major, minor, patch) = (nums.first().copied().unwrap_or(1), nums.get(1).copied().unwrap_or(0), nums.get(2).copied().unwrap_or(0));
    if major >= 26 {
        return 25;
    }
    if major > 1 {
        return 21;
    }
    match minor {
        0..=16 => 8,
        17 => 16,
        18..=20 => {
            if minor == 20 && patch >= 5 {
                21
            } else {
                17
            }
        }
        _ => 21,
    }
}

/// 按指定 Java 大版本选择：精确匹配 → 最低满足 → 最高可用
pub fn select_java_major(runtimes: &[JavaRuntime], required: u32) -> Result<&JavaRuntime> {
    if let Some(exact) = runtimes.iter().find(|r| r.major == required) {
        return Ok(exact);
    }
    if let Some(at_least) = runtimes
        .iter()
        .filter(|r| r.major >= required)
        .min_by_key(|r| r.major)
    {
        return Ok(at_least);
    }
    runtimes
        .iter()
        .max_by_key(|r| r.major)
        .ok_or_else(|| PomeloError::NotFound("未找到 Java 运行时，请安装 Java 21 或在其设置中指定路径".into()))
}

/// 选择 Java：优先精确匹配所需大版本，否则取“最低的满足要求版本”，最后回退最高版本。
pub fn select_java<'a>(runtimes: &'a [JavaRuntime], mc_version: &str) -> Result<&'a JavaRuntime> {
    select_java_major(runtimes, required_java_major(mc_version))
}
