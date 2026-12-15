//! TOML 崩溃规则引擎、肇事模组定位、日志脱敏与 `.zip` 求助包导出。

use crate::content::ModFile;
use crate::error::{PomeloError, Result};
use crate::instance::Instance;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

const BUILTIN_RULES_TOML: &str = include_str!("../../assets/crash-rules.toml");

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CrashRule {
    pub id: String,
    #[serde(default = "default_severity")]
    pub severity: String,
    pub title: String,
    pub patterns: Vec<String>,
    pub cause: String,
    pub suggestion: String,
}

fn default_severity() -> String {
    "major".into()
}

#[derive(Debug, Deserialize)]
struct RulesFile {
    #[serde(default)]
    rules: Vec<CrashRule>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Diagnosis {
    pub rule_id: String,
    pub severity: String,
    pub title: String,
    pub cause: String,
    pub suggestion: String,
    pub culprit_mod: Option<String>,
}

fn severity_rank(s: &str) -> u8 {
    match s {
        "fatal" => 3,
        "major" => 2,
        "minor" => 1,
        _ => 0,
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct CrashRulesStatus {
    pub count: usize,
    pub source: String,
    pub updated_at: Option<String>,
}

const REMOTE_RULES_URLS: &[&str] = &[
    "https://raw.githubusercontent.com/youziawa/PomeloLauncher/main/crates/pomelo-core/assets/crash-rules.toml",
    "https://cdn.jsdelivr.net/gh/youziawa/PomeloLauncher@main/crates/pomelo-core/assets/crash-rules.toml",
];

fn remote_rules_path(data_root: &Path) -> PathBuf {
    data_root.join("rules").join("crash").join("default.toml")
}

/// 校验崩溃规则 TOML 合法性：格式正确、至少 10 条规则、所有正则可编译。
pub fn validate_rules_toml(raw: &str) -> Result<Vec<CrashRule>> {
    let parsed: RulesFile = toml::from_str(raw)
        .map_err(|e| PomeloError::Verify(format!("崩溃规则 TOML 解析失败：{e}")))?;
    if parsed.rules.len() < 10 {
        return Err(PomeloError::Verify(format!(
            "规则数量异常偏少（仅 {} 条），已拒绝覆盖",
            parsed.rules.len()
        )));
    }
    for r in &parsed.rules {
        if r.id.trim().is_empty() || r.title.trim().is_empty() || r.patterns.is_empty() {
            return Err(PomeloError::Verify(format!(
                "规则 '{}' 缺少必要字段",
                r.id
            )));
        }
        for pat in &r.patterns {
            Regex::new(pat).map_err(|e| {
                PomeloError::Verify(format!("规则 '{}' 正则无效（{}）：{e}", r.id, pat))
            })?;
        }
    }
    Ok(parsed.rules)
}

pub fn load_rules(data_root: Option<&Path>) -> Vec<CrashRule> {
    let mut rules: Vec<CrashRule> = Vec::new();
    let mut by_id = std::collections::HashMap::<String, usize>::new();
    let mut merge = |incoming: Vec<CrashRule>| {
        for r in incoming {
            if let Some(&idx) = by_id.get(&r.id) {
                rules[idx] = r;
            } else {
                let idx = rules.len();
                by_id.insert(r.id.clone(), idx);
                rules.push(r);
            }
        }
    };

    if let Ok(parsed) = toml::from_str::<RulesFile>(BUILTIN_RULES_TOML) {
        merge(parsed.rules);
    }
    if let Some(root) = data_root {
        let dir = root.join("rules").join("crash");
        if let Ok(entries) = std::fs::read_dir(dir) {
            let mut paths: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|ext| ext == "toml"))
                .collect();
            paths.sort();
            for p in paths {
                if let Ok(text) = std::fs::read_to_string(&p) {
                    if let Ok(parsed) = toml::from_str::<RulesFile>(&text) {
                        merge(parsed.rules);
                    }
                }
            }
        }
    }
    rules
}

/// 返回当前崩溃规则库的条数、来源（内置/本地缓存）与最后更新时间。
pub fn rules_status(data_root: Option<&Path>) -> CrashRulesStatus {
    let count = load_rules(data_root).len();
    let cached = data_root.map(remote_rules_path).filter(|p| p.is_file());
    if let Some(path) = cached {
        let updated_at = std::fs::metadata(&path)
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs().to_string());
        CrashRulesStatus {
            count,
            source: "remote".into(),
            updated_at,
        }
    } else {
        CrashRulesStatus {
            count,
            source: "builtin".into(),
            updated_at: None,
        }
    }
}

/// 从远程仓库拉取最新 `crash-rules.toml`，校验通过后原子写入本地缓存目录。
pub async fn update_remote_rules(data_root: &Path) -> Result<CrashRulesStatus> {
    let client = crate::http_client(
        reqwest::Client::builder()
            .user_agent("PomeloLauncher/0.1 (+https://github.com/youziawa/PomeloLauncher)")
            .timeout(std::time::Duration::from_secs(15)),
    )
    .build()
    .map_err(PomeloError::Http)?;

    let mut last_err = String::from("无法连接远程规则库");
    for url in REMOTE_RULES_URLS {
        match client.get(*url).send().await {
            Ok(resp) if resp.status().is_success() => {
                match resp.text().await {
                    Ok(body) => {
                        if let Err(e) = validate_rules_toml(&body) {
                            last_err = format!("远程规则校验失败：{e}");
                            continue;
                        }
                        let dst = remote_rules_path(data_root);
                        if let Some(parent) = dst.parent() {
                            std::fs::create_dir_all(parent)?;
                        }
                        let tmp = dst.with_extension("toml.tmp");
                        std::fs::write(&tmp, body.as_bytes())?;
                        std::fs::rename(&tmp, &dst)?;
                        return Ok(rules_status(Some(data_root)));
                    }
                    Err(e) => last_err = format!("读取远程规则失败：{e}"),
                }
            }
            Ok(resp) => last_err = format!("远程规则源返回 HTTP {}", resp.status().as_u16()),
            Err(e) => {
                if e.is_timeout() {
                    last_err = "连接远程规则库超时，请检查网络或代理设置".into();
                } else {
                    last_err = "无法连接远程规则库，请检查网络或代理设置".into();
                }
            }
        }
    }
    Err(PomeloError::Verify(last_err))
}

/// 根据日志与已安装模组进行规则匹配与肇事模组定位。
pub fn diagnose(log: &str, mods: &[ModFile], data_root: Option<&Path>) -> Diagnosis {
    let rules = load_rules(data_root);
    let mut best: Option<&CrashRule> = None;

    for rule in &rules {
        let matched = rule.patterns.iter().any(|pat| {
            Regex::new(pat)
                .map(|re| re.is_match(log))
                .unwrap_or_else(|_| log.contains(pat))
        });
        if matched {
            let better = match best {
                None => true,
                Some(prev) => severity_rank(&rule.severity) > severity_rank(&prev.severity),
            };
            if better {
                best = Some(rule);
            }
        }
    }

    let culprit_mod = extract_culprit_mod(log, mods);

    match best {
        Some(rule) => Diagnosis {
            rule_id: rule.id.clone(),
            severity: rule.severity.clone(),
            title: rule.title.clone(),
            cause: rule.cause.clone(),
            suggestion: rule.suggestion.clone(),
            culprit_mod,
        },
        None => Diagnosis {
            rule_id: "unknown".into(),
            severity: "major".into(),
            title: "游戏异常退出".into(),
            cause: "游戏进程以非零退出码结束，当前规则库未命中明确特征。".into(),
            suggestion: "建议导出脱敏求助包（.zip）或复制 AI 诊断摘要到社区排查。".into(),
            culprit_mod,
        },
    }
}

/// 从 Mixin / Fabric / Forge 异常文本里提取疑似肇事 modid，并映射回真实 `.jar` 文件名。
pub fn extract_culprit_mod(log: &str, mods: &[ModFile]) -> Option<String> {
    let patterns = [
        r"(?i)Mixin apply for mod ([a-z0-9_.-]+)",
        r"(?i)from mod ([a-z0-9_.-]+)",
        r"(?i)Mod ID:\s*'([a-z0-9_.-]+)'",
        r"(?i)ModFileInfo.*?mods[\\/]([^\\/\s]+\.jar)",
        r"(?i)Errors were found in ([a-z0-9_.-]+)",
    ];
    let mut candidates: Vec<String> = Vec::new();
    for pat in patterns {
        if let Ok(re) = Regex::new(pat) {
            for cap in re.captures_iter(log) {
                if let Some(m) = cap.get(1) {
                    let s = m.as_str().trim().to_ascii_lowercase();
                    if !matches!(s.as_str(), "minecraft" | "fabricloader" | "fabric-api" | "forge" | "neoforge" | "java") {
                        candidates.push(s);
                    }
                }
            }
        }
    }
    for cand in candidates {
        let norm = cand.replace(['-', '_'], "");
        if let Some(found) = mods.iter().filter(|m| m.enabled).find(|m| {
            let lower = m.name.to_ascii_lowercase();
            let file_norm = lower.replace(['-', '_'], "");
            lower == cand || lower.contains(&cand) || file_norm.contains(&norm)
        }) {
            return Some(found.name.clone());
        }
    }
    None
}

/// 对日志、路径、令牌、玩家名和 IP 进行脱敏处理。
pub fn redact_text(text: &str, extra_names: &[&str]) -> String {
    let mut out = text.to_string();
    for name in extra_names {
        let trimmed = name.trim();
        if trimmed.len() >= 2 {
            out = out.replace(trimmed, "<player>");
        }
    }
    let replacements: &[(&str, &str)] = &[
        (r"(?i)([A-Za-z]:\\Users\\)[^\\\r\n]+", "${1}<user>"),
        (r"(?i)(/Users/)[^/\r\n]+", "${1}<user>"),
        (r"(/home/)[^/\r\n]+", "${1}<user>"),
        (r"(?i)(--accessToken\s+)\S+", "${1}<redacted>"),
        (r"(?i)(access_?token[=:\s]+)\S+", "${1}<redacted>"),
        (r"(?i)(Session ID is\s+)token:[^\s\)]+", "${1}<redacted>"),
        (r"(?i)token:[A-Za-z0-9._:-]{12,}", "token:<redacted>"),
        (r"(?i)(x-api-key[=:\s]+)\S+", "${1}<redacted>"),
    ];
    for (pat, rep) in replacements {
        if let Ok(re) = Regex::new(pat) {
            out = re.replace_all(&out, *rep).into_owned();
        }
    }
    if let Ok(ip_re) = Regex::new(r"\b(?:\d{1,3}\.){3}\d{1,3}\b") {
        out = ip_re
            .replace_all(&out, |caps: &regex::Captures| {
                let ip = caps.get(0).map(|m| m.as_str()).unwrap_or("");
                if ip == "127.0.0.1" || ip == "0.0.0.0" {
                    ip.to_string()
                } else {
                    "<redacted-ip>".to_string()
                }
            })
            .into_owned();
    }
    out
}

/// 导出结构化脱敏 `.zip` 求助包（含双日志、最新 crash-report、实例元数据、模组列表与 diagnostic.md）。
pub fn export_help_zip(
    data_root: &Path,
    game_dir: &Path,
    inst: &Instance,
    mods: &[ModFile],
    diagnosis: &Diagnosis,
    extra_names: &[&str],
    redact: bool,
) -> Result<PathBuf> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let help_dir = data_root.join("help");
    std::fs::create_dir_all(&help_dir)?;
    let safe_id: String = inst
        .id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect();
    let zip_path = help_dir.join(format!("pomelo-help-{safe_id}-{stamp}.zip"));
    let file = std::fs::File::create(&zip_path)?;
    let mut zip = zip::ZipWriter::new(file);
    let opt = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    let maybe_redact = |raw: &str| -> String {
        if redact {
            redact_text(raw, extra_names)
        } else {
            raw.to_string()
        }
    };

    for (name, path) in [
        ("logs/latest.log", game_dir.join("logs").join("latest.log")),
        ("logs/launcher.log", game_dir.join("logs").join("launcher.log")),
    ] {
        if path.is_file() {
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            zip.start_file(name, opt).map_err(|e| PomeloError::Verify(e.to_string()))?;
            zip.write_all(maybe_redact(&text).as_bytes())?;
        }
    }

    if let Ok(entries) = std::fs::read_dir(game_dir.join("crash-reports")) {
        let mut reports: Vec<(std::time::SystemTime, PathBuf)> = entries
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                let m = e.metadata().ok()?;
                if m.is_file() {
                    Some((m.modified().unwrap_or(std::time::UNIX_EPOCH), p))
                } else {
                    None
                }
            })
            .collect();
        reports.sort_by(|a, b| b.0.cmp(&a.0));
        if let Some((_, latest)) = reports.first() {
            if let Ok(text) = std::fs::read_to_string(latest) {
                zip.start_file("crash-report.txt", opt)
                    .map_err(|e| PomeloError::Verify(e.to_string()))?;
                zip.write_all(maybe_redact(&text).as_bytes())?;
            }
        }
    }

    let mut meta = serde_json::to_value(inst)?;
    if let Some(obj) = meta.as_object_mut() {
        obj.remove("java_path");
        obj.remove("auto_server");
    }
    zip.start_file("instance.json", opt)
        .map_err(|e| PomeloError::Verify(e.to_string()))?;
    zip.write_all(maybe_redact(&serde_json::to_string_pretty(&meta)?).as_bytes())?;

    let mods_txt: String = mods
        .iter()
        .map(|m| format!("{} [{}]", m.name, if m.enabled { "enabled" } else { "disabled" }))
        .collect::<Vec<_>>()
        .join("\n");
    zip.start_file("mods.txt", opt)
        .map_err(|e| PomeloError::Verify(e.to_string()))?;
    zip.write_all(mods_txt.as_bytes())?;

    let md = format!(
        "# PomeloLauncher 崩溃诊断报告\n\n\
         - **Minecraft**: {} ({} {})\n\
         - **内存**: {} MB · **隔离**: {}\n\
         - **诊断结论**: [{}] {}\n\
         - **原因**: {}\n\
         - **建议**: {}\n\
         - **疑似肇事模组**: {}\n\
         - **系统**: {} / {}\n",
        inst.mc_version,
        inst.loader,
        inst.loader_version.as_deref().unwrap_or("-"),
        inst.memory_mb,
        inst.isolation,
        diagnosis.severity,
        diagnosis.title,
        diagnosis.cause,
        diagnosis.suggestion,
        diagnosis.culprit_mod.as_deref().unwrap_or("未定位"),
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    zip.start_file("diagnostic.md", opt)
        .map_err(|e| PomeloError::Verify(e.to_string()))?;
    zip.write_all(md.as_bytes())?;

    zip.finish().map_err(|e| PomeloError::Verify(e.to_string()))?;
    Ok(zip_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnoses_mixin_and_extracts_culprit_mod() {
        let log = "[FATAL]: Mixin apply for mod sodium failed\nCaused by: MixinApplyError";
        let mods = vec![
            ModFile { name: "fabric-api-0.100.0.jar".into(), enabled: true, bytes: 10, ..Default::default() },
            ModFile { name: "sodium-fabric-0.6.5.jar".into(), enabled: true, bytes: 10, ..Default::default() },
        ];
        let d = diagnose(log, &mods, None);
        assert_eq!(d.rule_id, "mixin-conflict");
        assert_eq!(d.severity, "fatal");
        assert_eq!(d.culprit_mod.as_deref(), Some("sodium-fabric-0.6.5.jar"));
    }

    #[test]
    fn redacts_paths_tokens_ips_and_names() {
        let raw = r"C:\Users\Alice\Desktop\mc --accessToken secret123 token:eyJhbGciOiJIUzI1NiJ9 192.168.1.50 127.0.0.1 AlicePlay";
        let cleaned = redact_text(raw, &["AlicePlay"]);
        assert!(!cleaned.contains("Alice"));
        assert!(!cleaned.contains("secret123"));
        assert!(!cleaned.contains("eyJhbGciOiJIUzI1NiJ9"));
        assert!(!cleaned.contains("192.168.1.50"));
        assert!(cleaned.contains("127.0.0.1"));
        assert!(cleaned.contains("<player>"));
    }

    #[test]
    fn builtin_crash_rules_has_50_plus_valid_unique_rules() {
        let rules = validate_rules_toml(BUILTIN_RULES_TOML).expect("builtin rules must be valid");
        assert!(rules.len() >= 50, "expected >= 50 rules, got {}", rules.len());
        let mut ids = std::collections::HashSet::new();
        for r in &rules {
            assert!(ids.insert(r.id.clone()), "duplicate rule id: {}", r.id);
        }
        assert!(validate_rules_toml("[[rules]]\nid = \"bad\"\ntitle = \"x\"\npatterns = [\"[\"]\ncause = \"c\"\nsuggestion = \"s\"\n").is_err());
    }
}
