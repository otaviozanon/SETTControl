//! Administrator rights: PawnIO (fan control, CPU temperature) refuses standard users.

#[cfg(windows)]
pub fn is_elevated() -> bool {
    unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
}

/// Starts this exe again through the UAC prompt with the same arguments. `false` when the
/// user declined or the launch failed.
#[cfg(windows)]
pub fn relaunch() -> bool {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (verb, file, params) = (
        wide("runas"),
        wide(&exe.to_string_lossy()),
        wide(&args.join(" ")),
    );
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            params.as_ptr(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    result as isize > 32
}

#[cfg(not(windows))]
pub fn is_elevated() -> bool {
    true
}

#[cfg(not(windows))]
pub fn relaunch() -> bool {
    false
}
