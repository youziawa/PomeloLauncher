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
#[repr(C)]
struct CredentialW {
    flags: u32,
    kind: u32,
    target_name: *mut u16,
    comment: *mut u16,
    last_low: u32,
    last_high: u32,
    blob_size: u32,
    blob: *mut u8,
    persist: u32,
    attribute_count: u32,
    attributes: *mut std::ffi::c_void,
    target_alias: *mut u16,
    user_name: *mut u16,
}

#[cfg(windows)]
const CRED_TYPE_GENERIC: u32 = 1;
#[cfg(windows)]
const CRED_PERSIST_LOCAL_MACHINE: u32 = 2;

#[cfg(windows)]
#[link(name = "advapi32")]
extern "system" {
    fn CredWriteW(credential: *const CredentialW, flags: u32) -> i32;
    fn CredReadW(target: *const u16, kind: u32, flags: u32, credential: *mut *mut CredentialW) -> i32;
    fn CredDeleteW(target: *const u16, kind: u32, flags: u32) -> i32;
    fn CredFree(buffer: *mut std::ffi::c_void);
}

#[cfg(windows)]
fn write_secret(target: &str, secret: &str) -> bool {
    use std::os::windows::ffi::OsStrExt;
    let mut name: Vec<u16> = std::ffi::OsStr::new(target).encode_wide().chain(std::iter::once(0)).collect();
    let mut blob = secret.as_bytes().to_vec();
    if blob.is_empty() {
        return false;
    }
    let cred = CredentialW {
        flags: 0,
        kind: CRED_TYPE_GENERIC,
        target_name: name.as_mut_ptr(),
        comment: std::ptr::null_mut(),
        last_low: 0,
        last_high: 0,
        blob_size: blob.len() as u32,
        blob: blob.as_mut_ptr(),
        persist: CRED_PERSIST_LOCAL_MACHINE,
        attribute_count: 0,
        attributes: std::ptr::null_mut(),
        target_alias: std::ptr::null_mut(),
        user_name: std::ptr::null_mut(),
    };
    unsafe { CredWriteW(&cred, 0) != 0 }
}

#[cfg(windows)]
fn read_secret(target: &str) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    let name: Vec<u16> = std::ffi::OsStr::new(target).encode_wide().chain(std::iter::once(0)).collect();
    let mut out: *mut CredentialW = std::ptr::null_mut();
    let ok = unsafe { CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut out) != 0 };
    if !ok || out.is_null() {
        return None;
    }
    let cred = unsafe { &*out };
    if cred.blob.is_null() || cred.blob_size == 0 {
        unsafe { CredFree(out.cast()) };
        return None;
    }
    let slice = unsafe { std::slice::from_raw_parts(cred.blob, cred.blob_size as usize) };
    let text = String::from_utf8(slice.to_vec()).ok();
    unsafe { CredFree(out.cast()) };
    text.filter(|s| !s.is_empty())
}

#[cfg(windows)]
fn delete_secret(target: &str) {
    use std::os::windows::ffi::OsStrExt;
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
