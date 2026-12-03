//! Process owner lookup.

use std::collections::HashMap;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, GetLastError};
use windows_sys::Win32::Security::{
    GetTokenInformation, LookupAccountSidW, SID_NAME_USE, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::System::Threading::{OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION};

/// Resolves owners, caching account names per SID (account lookups can involve an RPC).
#[derive(Default)]
pub struct UserResolver {
    by_sid: HashMap<Vec<u8>, String>,
}

impl UserResolver {
    /// Account name (without domain) of the process owner, or empty if unavailable.
    pub fn user_of(&mut self, pid: u32) -> String {
        // SAFETY: plain value arguments.
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if h.is_null() {
            return String::new();
        }
        // SAFETY: valid handle we own.
        let process = unsafe { OwnedHandle::from_raw_handle(h) };
        let mut token = std::ptr::null_mut();
        // SAFETY: valid process handle; valid out pointer.
        if unsafe { OpenProcessToken(process.as_raw_handle(), TOKEN_QUERY, &mut token) } == 0 {
            return String::new();
        }
        // SAFETY: valid token handle we own.
        let token = unsafe { OwnedHandle::from_raw_handle(token) };

        let mut size = 0u32;
        // SAFETY: size query with null buffer.
        let ok = unsafe { GetTokenInformation(token.as_raw_handle(), TokenUser, std::ptr::null_mut(), 0, &mut size) };
        // SAFETY: reading the thread's last error right after the call.
        if ok != 0 || size == 0 || unsafe { GetLastError() } != ERROR_INSUFFICIENT_BUFFER {
            return String::new();
        }
        let mut buf = vec![0u64; (size as usize).div_ceil(8)];
        // SAFETY: `buf` has at least `size` writable bytes, 8-aligned.
        if unsafe { GetTokenInformation(token.as_raw_handle(), TokenUser, buf.as_mut_ptr().cast(), size, &mut size) }
            == 0
        {
            return String::new();
        }
        // SAFETY: success: buffer starts with a TOKEN_USER whose SID points inside the buffer.
        let (sid_ptr, sid_bytes) = unsafe {
            let tu = &*(buf.as_ptr() as *const TOKEN_USER);
            let sid = tu.User.Sid;
            let base = buf.as_ptr() as usize;
            let off = (sid as usize).saturating_sub(base);
            let len = (size as usize).saturating_sub(off).min(68); // max SID size
            (sid, std::slice::from_raw_parts(sid as *const u8, len).to_vec())
        };
        if let Some(name) = self.by_sid.get(&sid_bytes) {
            return name.clone();
        }
        let name = lookup_sid(sid_ptr);
        self.by_sid.insert(sid_bytes, name.clone());
        name
    }
}

fn lookup_sid(sid: windows_sys::Win32::Security::PSID) -> String {
    let (mut user_len, mut domain_len) = (0u32, 0u32);
    let mut use_ = SID_NAME_USE::default();
    // SAFETY: size query with null buffers.
    unsafe {
        LookupAccountSidW(
            std::ptr::null(),
            sid,
            std::ptr::null_mut(),
            &mut user_len,
            std::ptr::null_mut(),
            &mut domain_len,
            &mut use_,
        )
    };
    if user_len == 0 || domain_len == 0 {
        return String::new();
    }
    let mut user = vec![0u16; user_len as usize];
    let mut domain = vec![0u16; domain_len as usize];
    // SAFETY: buffers sized as requested.
    let ok = unsafe {
        LookupAccountSidW(
            std::ptr::null(),
            sid,
            user.as_mut_ptr(),
            &mut user_len,
            domain.as_mut_ptr(),
            &mut domain_len,
            &mut use_,
        )
    };
    if ok == 0 {
        return String::new();
    }
    String::from_utf16_lossy(&user[..user_len as usize])
}
