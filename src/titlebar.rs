//! Colour the native Windows title bar to match the terminal palette.
//!
//! Sets the caption background and text colours (Windows 11) and dark mode for the
//! caption buttons (minimise / maximise / close), so they stay visible on a dark bar.

use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// Apply `bg` / `fg` to the title bar of the window behind `frame`.
pub fn apply(frame: &eframe::Frame, bg: [u8; 3], fg: [u8; 3]) {
    let Ok(handle) = frame.window_handle() else { return };
    let RawWindowHandle::Win32(h) = handle.as_raw() else { return };
    set_colors(h.hwnd.get() as *mut core::ffi::c_void, bg, fg);
}

/// Perceived brightness 0..=255.
fn luminance(c: [u8; 3]) -> u32 {
    (c[0] as u32 * 299 + c[1] as u32 * 587 + c[2] as u32 * 114) / 1000
}

#[cfg(windows)]
fn set_colors(hwnd: *mut core::ffi::c_void, bg: [u8; 3], fg: [u8; 3]) {
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
        DwmSetWindowAttribute,
    };
    // COLORREF is 0x00BBGGRR.
    let colorref = |c: [u8; 3]| c[0] as u32 | (c[1] as u32) << 8 | (c[2] as u32) << 16;
    let dark: u32 = (luminance(bg) < 128) as u32;
    let set = |attr: i32, value: u32| unsafe {
        DwmSetWindowAttribute(hwnd, attr as u32, &value as *const u32 as *const _, size_of::<u32>() as u32);
    };
    // Dark mode first: it decides the caption button glyph colours (and is the
    // whole effect on Windows 10, which ignores the colour attributes below).
    set(DWMWA_USE_IMMERSIVE_DARK_MODE, dark);
    set(DWMWA_CAPTION_COLOR, colorref(bg));
    set(DWMWA_BORDER_COLOR, colorref(bg));
    set(DWMWA_TEXT_COLOR, colorref(fg));
}

#[cfg(not(windows))]
fn set_colors(_hwnd: *mut core::ffi::c_void, _bg: [u8; 3], _fg: [u8; 3]) {}
