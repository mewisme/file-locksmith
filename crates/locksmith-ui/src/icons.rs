//! Process icons: `ExtractAssociatedIconW` (as the original) -> PNG bytes for the UI.
//!
//! The icon is composited once over black and once over white; the difference yields exact
//! per-pixel alpha for both 32-bit and mask based icons, and the colors are un-premultiplied.

use std::collections::HashMap;
use std::ffi::c_void;

use windows_sys::Win32::Foundation::HINSTANCE;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
    SelectObject,
};
use windows_sys::Win32::UI::Shell::ExtractAssociatedIconW;
use windows_sys::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx, HICON};

const SIZE: i32 = 32;

fn render(hicon: HICON, background: u8) -> Option<Vec<u8>> {
    // SAFETY: standard GDI sequence; every created object is released below.
    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        if dc.is_null() {
            return None;
        }
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SIZE,
            biHeight: -SIZE, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if bmp.is_null() || bits.is_null() {
            DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, bmp);
        let n = (SIZE * SIZE * 4) as usize;
        std::ptr::write_bytes(bits as *mut u8, background, n);
        DrawIconEx(dc, 0, 0, hicon, SIZE, SIZE, 0, std::ptr::null_mut(), DI_NORMAL);
        let out = std::slice::from_raw_parts(bits as *const u8, n).to_vec();
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        Some(out)
    }
}

fn icon_to_png(hicon: HICON) -> Option<Vec<u8>> {
    let on_black = render(hicon, 0)?;
    let on_white = render(hicon, 255)?;
    let mut rgba = Vec::with_capacity(on_black.len());
    for (b, w) in on_black.as_chunks::<4>().0.iter().zip(on_white.as_chunks::<4>().0) {
        // Per channel: white - black = 255 * (1 - alpha).
        let diff = |i: usize| (w[i] as i32 - b[i] as i32).clamp(0, 255);
        let a = (255 - (diff(0) + diff(1) + diff(2)) / 3).clamp(0, 255) as u32;
        if a == 0 {
            rgba.extend_from_slice(&[0, 0, 0, 0]);
        } else {
            let un = |c: u8| ((c as u32 * 255 + a / 2) / a).min(255) as u8;
            rgba.extend_from_slice(&[un(b[2]), un(b[1]), un(b[0]), a as u8]);
        }
    }
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, SIZE as u32, SIZE as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().ok()?.write_image_data(&rgba).ok()?;
    Some(out)
}

/// PNG of the icon associated with `path`, or `None` if it has none / cannot be read.
pub fn extract_png(path: &str) -> Option<Vec<u8>> {
    let mut buf = [0u16; 1024];
    let units: Vec<u16> = path.encode_utf16().collect();
    if units.is_empty() || units.len() >= buf.len() {
        return None;
    }
    buf[..units.len()].copy_from_slice(&units);
    let mut index: u16 = 0;
    // SAFETY: `buf` is a writable NUL-terminated buffer of 1024 units, as the API requires.
    let hicon =
        unsafe { ExtractAssociatedIconW(std::ptr::null_mut::<c_void>() as HINSTANCE, buf.as_mut_ptr(), &mut index) };
    if hicon.is_null() {
        return None;
    }
    let png = icon_to_png(hicon);
    // SAFETY: icon returned by ExtractAssociatedIconW, destroyed exactly once.
    unsafe { DestroyIcon(hicon) };
    png
}

/// Per-scan cache: many processes share one image path (e.g. a browser's helpers).
#[derive(Default)]
pub struct IconCache {
    by_path: HashMap<String, Option<std::sync::Arc<[u8]>>>,
}

impl IconCache {
    pub fn get(&mut self, path: &str) -> Option<std::sync::Arc<[u8]>> {
        self.by_path.entry(path.to_string()).or_insert_with(|| extract_png(path).map(Into::into)).clone()
    }
}
