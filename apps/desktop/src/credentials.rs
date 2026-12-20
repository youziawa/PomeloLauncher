//! 微软令牌放进 Windows 凭据管理器。写失败时账户文件仍保留原文，读失败时继续用文件里的值。

use pomelo_core::auth::StoredAccount;

pub fn stash(account: &mut StoredAccount) {
    if account.kind != "microsoft" {
        return;
    }
    if !account.access_token.is_empty() && account.access_token != "keyring" {
        if write_secret(&format!("PomeloLauncher:{}", account.uuid), &account.access_token) {
            account.access_token = "keyring".into();
        }
    }
    if let Some(refresh) = account.refresh_token.clone() {
        if !refresh.is_empty() && refresh != "keyring" && write_secret(&format!("PomeloLauncher:{}:refresh", account.uuid), &refresh) {
            account.refresh_token = Some("keyring".into());
        }
    }
}

pub fn hydrate(account: &mut StoredAccount) {
    if account.kind != "microsoft" {
        return;
    }
    if account.access_token == "keyring" {
        if let Some(token) = read_secret(&format!("PomeloLauncher:{}", account.uuid)) {
            account.access_token = token;
        }
    }
    if account.refresh_token.as_deref() == Some("keyring") {
        if let Some(token) = read_secret(&format!("PomeloLauncher:{}:refresh", account.uuid)) {
            account.refresh_token = Some(token);
        }
    }
}

pub fn remove(uuid: &str) {
    delete_secret(&format!("PomeloLauncher:{uuid}"));
    delete_secret(&format!("PomeloLauncher:{uuid}:refresh"));
}

#[cfg(windows)]
fn write_secret(target: &str, secret: &str) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Security::Credentials::{
        CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
    };
    let mut name: Vec<u16> = std::ffi::OsStr::new(target).encode_wide().chain(std::iter::once(0)).collect();
    let mut blob = secret.as_bytes().to_vec();
    if blob.is_empty() {
        return false;
    }
    // SAFETY: CREDENTIALW 为纯 POD 结构体，零初始化后填充有效指针与长度并在调用期内保持存活。
    let mut cred: CREDENTIALW = unsafe { std::mem::zeroed() };
    cred.Type = CRED_TYPE_GENERIC;
    cred.TargetName = name.as_mut_ptr();
    cred.CredentialBlobSize = blob.len() as u32;
    cred.CredentialBlob = blob.as_mut_ptr();
    cred.Persist = CRED_PERSIST_LOCAL_MACHINE;
    unsafe { CredWriteW(&cred, 0) != 0 }
}

#[cfg(windows)]
fn read_secret(target: &str) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Security::Credentials::{
        CredFree, CredReadW, CREDENTIALW, CRED_TYPE_GENERIC,
    };
    let name: Vec<u16> = std::ffi::OsStr::new(target).encode_wide().chain(std::iter::once(0)).collect();
    let mut out: *mut CREDENTIALW = std::ptr::null_mut();
    let ok = unsafe { CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut out) != 0 };
    if !ok || out.is_null() {
        return None;
    }
    let cred = unsafe { &*out };
    if cred.CredentialBlob.is_null() || cred.CredentialBlobSize == 0 {
        unsafe { CredFree(out.cast()) };
        return None;
    }
    let slice = unsafe { std::slice::from_raw_parts(cred.CredentialBlob, cred.CredentialBlobSize as usize) };
    let text = String::from_utf8(slice.to_vec()).ok();
    unsafe { CredFree(out.cast()) };
    text.filter(|s| !s.is_empty())
}

#[cfg(windows)]
fn delete_secret(target: &str) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Security::Credentials::{CredDeleteW, CRED_TYPE_GENERIC};
    let name: Vec<u16> = std::ffi::OsStr::new(target).encode_wide().chain(std::iter::once(0)).collect();
    unsafe {
        let _ = CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0);
    }
}

#[cfg(not(windows))]
fn write_secret(_target: &str, _secret: &str) -> bool { false }

#[cfg(not(windows))]
fn read_secret(_target: &str) -> Option<String> { None }

#[cfg(not(windows))]
fn delete_secret(_target: &str) {}
