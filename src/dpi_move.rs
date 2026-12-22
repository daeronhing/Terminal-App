//! Clean moves between monitors with different display scaling.
//!
//! When the window crosses onto a monitor with another scale (dragged, or moved with
//! Win+Shift+Arrow), Windows sends WM_DPICHANGED with the rectangle the window should take.
//! winit 0.30 works out its own rectangle instead, which can put most of the window back on the
//! old monitor. That changes the DPI again, so a dragged window sticks at the boundary and a
//! shortcut leaves it halfway across. We swap winit's rectangle for the one Windows suggested.

use std::cell::Cell;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SWP_NOMOVE, SWP_NOSIZE, WINDOWPOS, WM_DPICHANGED, WM_WINDOWPOSCHANGING,
};

thread_local! {
    /// The rectangle Windows suggested, while winit handles WM_DPICHANGED.
    static SUGGESTED: Cell<Option<RECT>> = const { Cell::new(None) };
}

/// Install the fix on the app's window. Call from the thread that owns the window.
pub fn install(window: &impl HasWindowHandle) {
    let Ok(handle) = window.window_handle() else { return };
    let RawWindowHandle::Win32(h) = handle.as_raw() else { return };
    // SAFETY: the window belongs to this thread, and `proc` is valid for the whole program.
    unsafe { SetWindowSubclass(h.hwnd.get() as HWND, Some(proc), 1, 0) };
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match msg {
        WM_DPICHANGED => {
            // SAFETY: for WM_DPICHANGED, lParam points to the suggested RECT.
            let previous = SUGGESTED.replace(Some(unsafe { *(lp as *const RECT) }));
            let result = unsafe { DefSubclassProc(hwnd, msg, wp, lp) };
            SUGGESTED.set(previous);
            return result;
        }
        WM_WINDOWPOSCHANGING => {
            if let Some(r) = SUGGESTED.get() {
                // SAFETY: for WM_WINDOWPOSCHANGING, lParam points to a WINDOWPOS we may change.
                let pos = unsafe { &mut *(lp as *mut WINDOWPOS) };
                if pos.flags & (SWP_NOMOVE | SWP_NOSIZE) == 0 {
                    (pos.x, pos.y) = (r.left, r.top);
                    (pos.cx, pos.cy) = (r.right - r.left, r.bottom - r.top);
                }
            }
        }
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}
