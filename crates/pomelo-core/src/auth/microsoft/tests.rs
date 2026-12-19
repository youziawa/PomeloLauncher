use super::oauth::{parse_query, pkce_challenge};
use super::skin::build_skin_multipart_body;
use super::texture_cache::texture_cache_key;
use super::*;

#[test]
fn pkce_matches_rfc7636_vector() {
    let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
    assert_eq!(pkce_challenge(verifier), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
}

#[test]
fn msa_redirect_extracts_code() {
    let url = "https://login.live.com/oauth20_desktop.srf?code=M.C1_abc&lc=2052";
    assert_eq!(msa_code_from_redirect(url).unwrap(), "M.C1_abc");
}

#[test]
fn authorize_url_is_not_a_callback() {
    let auth = msa_authorize_url();
    assert!(msa_callback_url(&auth).is_none());
    assert!(msa_callback_url("https://login.live.com/oauth20_desktop.srf?code=abc").is_some());
}

#[test]
fn query_keeps_code_and_state() {
    let q = parse_query("code=abc%2F1&state=s1&error_description=a+b");
    assert_eq!(q.get("code").map(String::as_str), Some("abc/1"));
    assert_eq!(q.get("state").map(String::as_str), Some("s1"));
    assert_eq!(q.get("error_description").map(String::as_str), Some("a b"));
}

#[test]
fn validates_skin_png_and_builds_multipart_and_classifies_errors() {
    let mut png = Vec::new();
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    png.extend_from_slice(&13u32.to_be_bytes());
    png.extend_from_slice(b"IHDR");
    png.extend_from_slice(&64u32.to_be_bytes());
    png.extend_from_slice(&64u32.to_be_bytes());
    assert_eq!(validate_skin_png(&png).unwrap(), (64, 64));

    let mut bad_dim = png.clone();
    bad_dim[16..20].copy_from_slice(&128u32.to_be_bytes());
    assert!(validate_skin_png(&bad_dim).is_err());
    assert!(validate_skin_png(b"not-a-png").is_err());

    let body = build_skin_multipart_body("BOUND", "slim", &png);
    let text = String::from_utf8_lossy(&body);
    assert!(text.contains("name=\"variant\"\r\n\r\nslim\r\n"));
    assert!(text.contains("filename=\"skin.png\""));

    assert_eq!(classify_auth_error("该微软账户尚未购买 Minecraft Java 版"), "not_owned");
    assert_eq!(classify_auth_error("Xbox XSTS 授权失败"), "xbox_profile");
    assert_eq!(classify_auth_error("error sending request: connection timed out"), "network");
}

#[test]
fn has_verified_msa_account_requires_microsoft_kind_with_uuid() {
    let offline = StoredAccount {
        name: "Steve".into(),
        uuid: offline_uuid("Steve"),
        kind: "offline".into(),
        access_token: "0".repeat(32),
        refresh_token: None,
        skin: Some("steve".into()),
        yggdrasil: None,
    };
    let ygg = StoredAccount {
        name: "Alex".into(),
        uuid: "1234567890abcdef".into(),
        kind: "authlib".into(),
        access_token: "tok".into(),
        refresh_token: None,
        skin: None,
        yggdrasil: Some("https://skin.example.com/api/yggdrasil".into()),
    };
    assert!(!has_verified_msa_account(&[]));
    assert!(!has_verified_msa_account(&[offline.clone(), ygg.clone()]));

    let msa_empty_uuid = StoredAccount {
        name: "Bad".into(),
        uuid: "   ".into(),
        kind: "microsoft".into(),
        access_token: "tok".into(),
        refresh_token: None,
        skin: None,
        yggdrasil: None,
    };
    assert!(!has_verified_msa_account(&[msa_empty_uuid]));

    let msa = StoredAccount {
        name: "ValidPlayer".into(),
        uuid: "00000000-0000-0000-0000-000000000001".into(),
        kind: "microsoft".into(),
        access_token: "tok".into(),
        refresh_token: None,
        skin: None,
        yggdrasil: None,
    };
    assert!(has_verified_msa_account(&[offline, msa]));
}

#[tokio::test]
async fn png_texture_cache_hits_disk_without_network() {
    let dir = std::env::temp_dir().join(format!("pomelo-tex-cache-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let url = "https://textures.minecraft.net/texture/unit-test-fake-hash";
    let key = texture_cache_key(url);
    let tex_dir = dir.join("cache").join("textures");
    std::fs::create_dir_all(&tex_dir).unwrap();
    let raw = b"\x89PNG\r\n\x1a\nfake";
    std::fs::write(tex_dir.join(format!("{key}.png")), raw).unwrap();

    let got = fetch_png_data_url_cached(&dir, url).await.unwrap();
    assert!(got.starts_with("data:image/png;base64,"));
    let decoded = base64::Engine::decode(
        &base64::engine::general_purpose::STANDARD,
        got.trim_start_matches("data:image/png;base64,"),
    )
    .unwrap();
    assert_eq!(decoded, raw);
    let _ = std::fs::remove_dir_all(&dir);
}
