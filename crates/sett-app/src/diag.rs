//! "Report a board": builds `sett_hw::report`, saves it, puts it on the clipboard, opens it
//! in Notepad and opens a new "Board report" issue on GitHub to paste it into.

use std::path::PathBuf;

fn path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(|d| PathBuf::from(d).join("SETTControl").join("report.txt"))
}

/// Slow (PowerShell, register dump): call it off the UI thread. Returns where it was saved.
#[cfg(windows)]
pub fn report(extra: &str) -> Result<PathBuf, String> {
    let text = sett_hw::report::build(extra);
    let path = path().ok_or("LOCALAPPDATA isn't set")?;
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(&path, &text).map_err(|e| e.to_string())?;
    set_clipboard(&text);
    let _ = std::process::Command::new("notepad.exe").arg(&path).spawn();
    open_url(&sett_hw::report::issue_url(&sett_hw::report::board()));
    Ok(path)
}

#[cfg(not(windows))]
pub fn report(_extra: &str) -> Result<PathBuf, String> {
    let _ = path();
    Err("reports are only supported on Windows".into())
}

#[cfg(windows)]
fn open_url(url: &str) {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let (verb, url) = (wide("open"), wide(url));
    unsafe {
        ShellExecuteW(
            null_mut(),
            verb.as_ptr(),
            url.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
}

#[cfg(windows)]
fn set_clipboard(text: &str) -> bool {
    use windows_sys::Win32::{
        Foundation::GlobalFree,
        System::{
            DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        },
    };
    const CF_UNICODETEXT: u32 = 13;
    let units: Vec<u16> = text
        .replace('\n', "\r\n")
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return false;
        }
        let mut ok = false;
        let mem = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2);
        if !mem.is_null() {
            let dst = GlobalLock(mem).cast::<u16>();
            if !dst.is_null() {
                std::ptr::copy_nonoverlapping(units.as_ptr(), dst, units.len());
                GlobalUnlock(mem);
                EmptyClipboard();
                ok = !SetClipboardData(CF_UNICODETEXT, mem).is_null();
            }
            if !ok {
                // On success the clipboard owns the memory.
                GlobalFree(mem);
            }
        }
        CloseClipboard();
        ok
    }
}
