#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! SETTControl window: plain Win32 + GDI+ over the app logic in `sett_app`.

mod app;
mod chart;
mod gfx;
mod input;
mod modal;
mod paint;
mod tray;
mod ui;

use std::{
    cell::RefCell,
    ptr::{null, null_mut},
    sync::{Mutex, OnceLock},
};

use sett_app::{
    TICK, TITLE, chrome, diag, elevate,
    i18n::{self, Lang},
    process,
    settings::Settings,
    state::State,
};
use sett_hw::hardware::Hardware;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::{CreateSolidBrush, HDC, SetBkColor, SetTextColor, ValidateRect},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        HiDpi::{
            AdjustWindowRectExForDpi, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
            SetProcessDpiAwarenessContext,
        },
        WindowsAndMessaging::*,
    },
};

use crate::{app::App, gfx::wide, input::Action, ui::Ui};

const WM_REPORT: u32 = WM_APP + 2;
const MIN_W: f32 = 660.0;
const MIN_H: f32 = 460.0;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}
static REPORT: Mutex<Option<String>> = Mutex::new(None);
static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();

/// Runs `f` on the app unless it is already borrowed (a message sent re-entrantly by a call
/// made while handling another one), which is then skipped.
fn with<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

fn lang() -> Lang {
    with(|a| a.st.settings.lang).unwrap_or(Lang::En)
}

fn surface_brush() -> usize {
    static BRUSH: OnceLock<usize> = OnceLock::new();
    *BRUSH.get_or_init(|| unsafe { CreateSolidBrush(gfx::colorref(gfx::SURFACE)) } as usize)
}

fn show(hwnd: HWND) {
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }
    chrome::dark_title_bar(hwnd);
    with(|a| a.redraw());
}

fn quit(hwnd: HWND) {
    with(|a| a.st.hw.release_all());
    tray::remove(hwnd);
    unsafe { DestroyWindow(hwnd) };
}

fn perform(hwnd: HWND, action: Action) {
    match action {
        Action::None => {}
        Action::SensorMenu(items) => {
            if let Some(i) = tray::popup(hwnd, &items) {
                with(|a| a.set_sensor(i));
            }
        }
        Action::Report(extra, lang) => {
            let hwnd = hwnd as usize;
            std::thread::spawn(move || {
                let text = i18n::report_result(lang, diag::report(&extra));
                *REPORT.lock().unwrap_or_else(|e| e.into_inner()) = Some(text);
                unsafe { PostMessageW(hwnd as HWND, WM_REPORT, 0, 0) };
            });
        }
    }
}

fn tray_menu(hwnd: HWND) {
    let lang = lang();
    let items = [
        (
            ui::t(lang, "Open SETTControl", "Abrir SETTControl").to_owned(),
            false,
        ),
        (ui::t(lang, "Quit", "Sair").to_owned(), false),
    ];
    match tray::popup(hwnd, &items) {
        Some(0) => show(hwnd),
        Some(1) => quit(hwnd),
        _ => {}
    }
}

fn coords(lp: LPARAM) -> (i32, i32) {
    (
        (lp & 0xFFFF) as i16 as i32,
        ((lp >> 16) & 0xFFFF) as i16 as i32,
    )
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            if with(|a| a.paint()).is_none() {
                unsafe { ValidateRect(hwnd, null()) };
            }
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_SIZE => {
            with(|a| a.redraw());
            return 0;
        }
        WM_TIMER => {
            with(|a| a.tick());
            return 0;
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_MOUSEMOVE | WM_LBUTTONUP | WM_RBUTTONUP => {
            let (x, y) = coords(lp);
            let action = with(|a| a.mouse(msg, x, y)).unwrap_or(Action::None);
            perform(hwnd, action);
            return 0;
        }

        WM_SETCURSOR if (lp & 0xFFFF) as u32 == HTCLIENT => {
            let clickable = with(|a| {
                let mut pt = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
                unsafe {
                    GetCursorPos(&mut pt);
                    windows_sys::Win32::Graphics::Gdi::ScreenToClient(a.hwnd, &mut pt);
                }
                let s = a.ui.scale;
                a.ui.hit_at(pt.x as f32 / s, pt.y as f32 / s)
                    .is_some_and(|h| !matches!(h, ui::Hit::Block | ui::Hit::Backdrop))
            });
            if clickable == Some(true) {
                unsafe { SetCursor(LoadCursorW(null_mut(), IDC_HAND)) };
                return 1;
            }
        }
        WM_COMMAND if (wp >> 16) as u32 == EN_CHANGE => {
            with(|a| a.renamed());
            return 0;
        }
        WM_CTLCOLOREDIT => unsafe {
            let hdc = wp as HDC;
            SetTextColor(hdc, gfx::colorref(gfx::TEXT));
            SetBkColor(hdc, gfx::colorref(gfx::SURFACE));
            return surface_brush() as LRESULT;
        },
        WM_GETMINMAXINFO => {
            let s = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0;
            let info = unsafe { &mut *(lp as *mut MINMAXINFO) };
            info.ptMinTrackSize.x = (MIN_W * s) as i32;
            info.ptMinTrackSize.y = (MIN_H * s) as i32;
            return 0;
        }
        WM_DPICHANGED => {
            let r = unsafe { &*(lp as *const RECT) };
            unsafe {
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
            };
            with(|a| a.sync_scale());
            return 0;
        }
        WM_CLOSE => {
            unsafe { ShowWindow(hwnd, SW_HIDE) };
            return 0;
        }
        tray::MSG => {
            match (lp & 0xFFFF) as u32 {
                WM_LBUTTONUP => show(hwnd),
                WM_RBUTTONUP => tray_menu(hwnd),
                _ => {}
            }
            return 0;
        }
        WM_REPORT => {
            let text = REPORT.lock().unwrap_or_else(|e| e.into_inner()).take();
            with(|a| {
                a.ui.reporting = false;
                a.ui.report_status = text.unwrap_or_default();
                a.redraw();
            });
            return 0;
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            return 0;
        }
        m if Some(&m) == TASKBAR_CREATED.get() => {
            with(|a| tray::add(a.hwnd, a.ui.icon, "SETTControl"));
            return 0;
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

fn main() {
    if !elevate::is_elevated() && elevate::relaunch() {
        return;
    }
    if !process::single_instance() {
        return;
    }
    process::efficiency_mode();
    let minimized = std::env::args().any(|a| a == "--minimized");
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    gfx::startup();
    let icon = tray::make_icon(32);
    let class = wide("SETTControlWin32");
    let title = wide(TITLE);
    let hwnd = unsafe {
        let hinst = GetModuleHandleW(null());
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS | CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst,
            hIcon: icon,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: class.as_ptr(),
            hIconSm: icon,
            ..std::mem::zeroed()
        };
        RegisterClassExW(&wc);
        TASKBAR_CREATED.get_or_init(|| RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
        CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            800,
            560,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        )
    };
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
    let s = dpi as f32 / 96.0;
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: (780.0 * s) as i32,
        bottom: (520.0 * s) as i32,
    };
    unsafe {
        AdjustWindowRectExForDpi(&mut rc, WS_OVERLAPPEDWINDOW, 0, 0, dpi);
        SetWindowPos(
            hwnd,
            null_mut(),
            0,
            0,
            rc.right - rc.left,
            rc.bottom - rc.top,
            SWP_NOMOVE | SWP_NOZORDER,
        );
    }
    chrome::dark_title_bar(hwnd);
    let edit = unsafe {
        CreateWindowExW(
            0,
            wide("EDIT").as_ptr(),
            null(),
            WS_CHILD | ES_AUTOHSCROLL as u32,
            0,
            0,
            0,
            0,
            hwnd,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        )
    };

    let mut st = State::new(Hardware::open(), Settings::load());
    st.tick(!minimized);
    let mut ui = Ui::new(icon);
    // Offered once; afterwards the "Scan fans" button is the way to look for new fans.
    ui.scan_prompt =
        st.hw.pwm_count() > 0 && !minimized && !st.settings.scanned && st.saved.is_empty();
    APP.with(|a| *a.borrow_mut() = Some(App::new(hwnd, edit, ui, st)));
    tray::add(hwnd, icon, "SETTControl");
    unsafe { SetTimer(hwnd, 1, TICK.as_millis() as u32, None) };
    if !minimized {
        show(hwnd);
    }

    let mut msg: MSG = unsafe { std::mem::zeroed() };
    while unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0 {
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    // Dropping the state hands every fan back to the BIOS.
    APP.with(|a| a.borrow_mut().take());
}
