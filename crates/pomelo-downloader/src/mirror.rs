//! 官方 URL 镜像重写与镜像节点熔断冷却。

use crate::net::mirror_base;
use std::sync::atomic::{AtomicU64, Ordering};

/// 官方 URL → 指定镜像基址（未知主机保持原样）
pub fn mirror_url_with_base(url: &str, base: &str) -> String {
    let base = base.trim_end_matches('/');
    const RULES: &[&str] = &[
        "https://piston-meta.mojang.com/",
        "https://launchermeta.mojang.com/",
        "https://piston-data.mojang.com/",
        "https://launcher.mojang.com/",
    ];
    for prefix in RULES {
        if let Some(rest) = url.strip_prefix(prefix) {
            return format!("{}/{}", base, rest);
        }
    }
    if let Some(rest) = url.strip_prefix("https://resources.download.minecraft.net/") {
        return format!("{}/assets/{}", base, rest);
    }
    if let Some(rest) = url.strip_prefix("https://libraries.minecraft.net/") {
        return format!("{}/maven/{}", base, rest);
    }
    if let Some(rest) = url.strip_prefix("https://maven.fabricmc.net/") {
        return format!("{}/maven/{}", base, rest);
    }
    if let Some(rest) = url.strip_prefix("https://maven.minecraftforge.net/") {
        return format!("{}/maven/{}", base, rest);
    }
    if let Some(rest) = url.strip_prefix("https://maven.neoforged.net/releases/") {
        return format!("{}/maven/{}", base, rest);
    }
    if let Some(rest) = url.strip_prefix("https://maven.quiltmc.org/repository/release/") {
        return format!("{}/maven/{}", base, rest);
    }
    if let Some(rest) = url.strip_prefix("https://files.minecraftforge.net/maven/") {
        return format!("{}/maven/{}", base, rest);
    }
    url.to_string()
}

/// 官方 URL → 当前配置的镜像 URL（默认 BMCLAPI）
pub fn mirror_url(url: &str) -> String {
    mirror_url_with_base(url, &mirror_base())
}

static MIRROR_FAIL_STREAK: AtomicU64 = AtomicU64::new(0);
static MIRROR_COOLDOWN_UNTIL: AtomicU64 = AtomicU64::new(0);

fn unix_secs_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(crate) fn mirror_in_cooldown() -> bool {
    unix_secs_now() < MIRROR_COOLDOWN_UNTIL.load(Ordering::Relaxed)
}

pub(crate) fn record_mirror_outcome(ok: bool) {
    if ok {
        MIRROR_FAIL_STREAK.store(0, Ordering::Relaxed);
    } else if MIRROR_FAIL_STREAK.fetch_add(1, Ordering::Relaxed) + 1 >= 6 {
        MIRROR_FAIL_STREAK.store(0, Ordering::Relaxed);
        MIRROR_COOLDOWN_UNTIL.store(unix_secs_now().saturating_add(45), Ordering::Relaxed);
    }
}
