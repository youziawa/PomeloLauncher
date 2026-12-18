//! 微软正版登录 4 节点连通性自诊断与错误分类。

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MsaProbeItem {
    pub name: String,
    pub host: String,
    pub ok: bool,
    pub latency_ms: Option<u64>,
    pub status: Option<u16>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MsaNetworkDiagnosis {
    pub ok: bool,
    pub summary: String,
    pub suggestion: String,
    pub probes: Vec<MsaProbeItem>,
}

/// 并发探测微软正版登录链路的 4 个关键服务端点连通性与延迟。
pub async fn diagnose_msa_network() -> MsaNetworkDiagnosis {
    let client = crate::shared_http_client().ok();

    async fn probe_one(
        client: Option<&reqwest::Client>,
        name: &str,
        host: &str,
        url: &str,
    ) -> MsaProbeItem {
        let Some(cli) = client else {
            return MsaProbeItem {
                name: name.into(),
                host: host.into(),
                ok: false,
                latency_ms: None,
                status: None,
                error: Some("无法初始化网络客户端（请检查代理 URL 格式）".into()),
            };
        };
        let started = std::time::Instant::now();
        match cli.head(url).timeout(std::time::Duration::from_secs(8)).send().await {
            Ok(resp) => MsaProbeItem {
                name: name.into(),
                host: host.into(),
                ok: true,
                latency_ms: Some(started.elapsed().as_millis() as u64),
                status: Some(resp.status().as_u16()),
                error: None,
            },
            Err(e) => MsaProbeItem {
                name: name.into(),
                host: host.into(),
                ok: false,
                latency_ms: None,
                status: None,
                error: Some(e.to_string()),
            },
        }
    }

    let c = client.as_ref();
    let f1 = probe_one(c, "Microsoft Live", "login.live.com", "https://login.live.com/oauth20_desktop.srf");
    let f2 = probe_one(c, "Microsoft OAuth", "login.microsoftonline.com", "https://login.microsoftonline.com/consumers/v2.0/.well-known/openid-configuration");
    let f3 = probe_one(c, "Xbox Live", "user.auth.xboxlive.com", "https://user.auth.xboxlive.com/user/authenticate");
    let f4 = probe_one(c, "Minecraft Services", "api.minecraftservices.com", "https://api.minecraftservices.com/minecraft/profile");
    let (p1, p2, p3, p4) = futures::join!(f1, f2, f3, f4);
    let probes = vec![p1, p2, p3, p4];

    let ok_count = probes.iter().filter(|p| p.ok).count();
    let all_ok = ok_count == probes.len();
    let (summary, suggestion) = if all_ok {
        (
            "所有微软与 Minecraft 正版认证服务均可正常访问。".into(),
            "若登录仍失败，请检查账号是否已购买 Minecraft Java 版、是否已在 xbox.com 创建玩家代号，或尝试重新点击登录。".into(),
        )
    } else if ok_count == 0 {
        (
            "无法连接到任何微软正版认证服务器。".into(),
            "请检查本机网络连接，或前往「设置 → 网络与下载」切换为「系统代理」或配置 HTTP/SOCKS5 代理后重试。".into(),
        )
    } else {
        let failed: Vec<&str> = probes.iter().filter(|p| !p.ok).map(|p| p.host.as_str()).collect();
        (
            format!("部分认证节点不可达：{}", failed.join("、")),
            "当前网络访问微软或 Xbox 节点不稳定，建议在「设置 → 网络与下载」中启用代理或更换 DNS 后重试。".into(),
        )
    };

    MsaNetworkDiagnosis {
        ok: all_ok,
        summary,
        suggestion,
        probes,
    }
}

/// 分类正版登录错误，便于前端展示精准的排查指引。
pub fn classify_auth_error(err: &str) -> &'static str {
    let lower = err.to_ascii_lowercase();
    if lower.contains("取消") || lower.contains("cancel") {
        "cancelled"
    } else if lower.contains("尚未购买") || lower.contains("not_found") || lower.contains("404") {
        "not_owned"
    } else if lower.contains("xbox")
        || lower.contains("xsts")
        || lower.contains("未成年")
        || lower.contains("成人验证")
    {
        "xbox_profile"
    } else if lower.contains("过期") || lower.contains("unauthorized") || lower.contains("401") {
        "token_expired"
    } else if lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("dns")
        || lower.contains("connect")
        || lower.contains("network")
        || lower.contains("proxy")
        || lower.contains("tls")
        || lower.contains("reset")
    {
        "network"
    } else {
        "unknown"
    }
}
