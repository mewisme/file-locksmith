//! Tiny HKCU registry layer (the installer only ever writes under the current user).

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegDeleteTreeW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};

fn w(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: handle returned by RegCreateKeyExW/RegOpenKeyExW.
        unsafe { RegCloseKey(self.0) };
    }
}

fn create(path: &str) -> std::io::Result<Key> {
    let mut h: HKEY = std::ptr::null_mut();
    let p = w(path);
    // SAFETY: NUL-terminated path, valid out pointer.
    let r = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            p.as_ptr(),
            0,
            std::ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_READ | KEY_WRITE,
            std::ptr::null(),
            &mut h,
            std::ptr::null_mut(),
        )
    };
    if r == ERROR_SUCCESS { Ok(Key(h)) } else { Err(std::io::Error::from_raw_os_error(r as i32)) }
}

fn open(path: &str) -> Option<Key> {
    let mut h: HKEY = std::ptr::null_mut();
    let p = w(path);
    // SAFETY: NUL-terminated path, valid out pointer.
    (unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, p.as_ptr(), 0, KEY_READ, &mut h) } == ERROR_SUCCESS).then_some(Key(h))
}

/// Sets a string value (`name == ""` is the key's default value).
pub fn set_string(path: &str, name: &str, value: &str) -> std::io::Result<()> {
    let k = create(path)?;
    let n = w(name);
    let v = w(value);
    // SAFETY: valid key, NUL-terminated name and value; byte length includes the terminator.
    let r = unsafe { RegSetValueExW(k.0, n.as_ptr(), 0, REG_SZ, v.as_ptr().cast(), (v.len() * 2) as u32) };
    if r == ERROR_SUCCESS { Ok(()) } else { Err(std::io::Error::from_raw_os_error(r as i32)) }
}

pub fn set_dword(path: &str, name: &str, value: u32) -> std::io::Result<()> {
    let k = create(path)?;
    let n = w(name);
    // SAFETY: valid key and name; 4-byte value.
    let r = unsafe { RegSetValueExW(k.0, n.as_ptr(), 0, REG_DWORD, (&value as *const u32).cast(), 4) };
    if r == ERROR_SUCCESS { Ok(()) } else { Err(std::io::Error::from_raw_os_error(r as i32)) }
}

pub fn get_string(path: &str, name: &str) -> Option<String> {
    let k = open(path)?;
    let n = w(name);
    let mut size = 0u32;
    // SAFETY: size query.
    if unsafe {
        RegQueryValueExW(k.0, n.as_ptr(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), &mut size)
    } != ERROR_SUCCESS
        || size == 0
    {
        return None;
    }
    let mut buf = vec![0u16; (size as usize).div_ceil(2)];
    // SAFETY: buffer of `size` bytes.
    if unsafe {
        RegQueryValueExW(k.0, n.as_ptr(), std::ptr::null(), std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut size)
    } != ERROR_SUCCESS
    {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

pub fn get_dword(path: &str, name: &str) -> Option<u32> {
    let k = open(path)?;
    let n = w(name);
    let mut v = 0u32;
    let mut size = 4u32;
    // SAFETY: 4-byte buffer.
    (unsafe {
        RegQueryValueExW(
            k.0,
            n.as_ptr(),
            std::ptr::null(),
            std::ptr::null_mut(),
            (&mut v as *mut u32).cast(),
            &mut size,
        )
    } == ERROR_SUCCESS)
        .then_some(v)
}

/// Deletes a key and everything below it. Missing keys are fine.
pub fn delete_tree(path: &str) {
    let p = w(path);
    // SAFETY: NUL-terminated path.
    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, p.as_ptr()) };
}

#[cfg(test)]
pub fn exists_for_tests(path: &str) -> bool {
    open(path).is_some()
}
