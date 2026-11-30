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
    let cred = CREDENTIALW {
        Flags: 0,
        Type: CRED_TYPE_GENERIC,
        TargetName: name.as_mut_ptr(),
        Comment: std::ptr::null_mut(),
        LastWritten: windows_sys::Win32::Foundation::FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 },
        CredentialBlobSize: blob.len() as u32,
        CredentialBlob: blob.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        AttributeCount: 0,
        Attributes: std::ptr::null_mut(),
        TargetAlias: std::ptr::null_mut(),
        UserName: std::ptr::null_mut(),
    };
    unsafe { CredWriteW(&cred, 0) != 0 }
}

#[cfg(windows)]
fn read_secret(target: &str) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Security::Credentials::{CredFree, CredReadW, CREDENTIALW, CRED_TYPE_GENERIC};
    let name: Vec<u16> = std::ffi::OsStr::new(target).encode_wide().chain(std::iter::once(0)).collect();
    let mut out: *mut CREDENTIALW = std::ptr::null_mut();
    let ok = unsafe { CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut out) != 0 };
    if !ok || out.is_null() {
        return None;
    }
    let cred = unsafe { &*out };
    let slice = unsafe { std::slice::from_raw_parts(cred.CredentialBlob, cred.CredentialBlobSize as usize) };
    let text = String::from_utf8(slice.to_vec()).ok();
    unsafe { CredFree(out as *const std::ffi::c_void) };
    text.filter(|s| !s.is_empty())
}

#[cfg(not(windows))]
fn write_secret(_target: &str, _secret: &str) -> bool { false }

#[cfg(not(windows))]
fn read_secret(_target: &str) -> Option<String> { None }
