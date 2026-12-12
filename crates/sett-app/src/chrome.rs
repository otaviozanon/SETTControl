//! Native Windows 11 dark title bar: keeps snap, resize and the system menu, unlike a
//! frameless custom bar.

/// An invalid `hwnd` only makes DWM return an error.
#[cfg(windows)]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub fn dark_title_bar(hwnd: windows_sys::Win32::Foundation::HWND) {
    use std::ffi::c_void;
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
        DwmSetWindowAttribute,
    };

    // COLORREF is 0x00BBGGRR.
    const CAPTION: u32 = 0x001c_1c1c;
    const BORDER: u32 = 0x0034_3434;
    const TEXT: u32 = 0x00f3_f3f3;

    let set = |attr: i32, value: u32| unsafe {
        DwmSetWindowAttribute(hwnd, attr as u32, (&raw const value).cast::<c_void>(), 4);
    };
    set(DWMWA_USE_IMMERSIVE_DARK_MODE, 1);
    set(DWMWA_CAPTION_COLOR, CAPTION);
    set(DWMWA_BORDER_COLOR, BORDER);
    set(DWMWA_TEXT_COLOR, TEXT);
}
