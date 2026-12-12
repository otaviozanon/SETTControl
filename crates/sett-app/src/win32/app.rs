//! The window's app object: state plus UI, painting, the 1 s tick and the native name field.

use std::ptr::null_mut;

use sett_app::{i18n, state::State};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::{
        Gdi::*,
        GdiPlus::{
            GdipCreateFromHDC, GdipDeleteGraphics, GdipSetPixelOffsetMode, GdipSetSmoothingMode,
            PixelOffsetModeHalf, SmoothingModeAntiAlias,
        },
    },
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};

use crate::{
    gfx::{Canvas, R, wide},
    tray,
    ui::Ui,
};

pub struct App {
    pub hwnd: HWND,
    pub edit: HWND,
    pub ui: Ui,
    pub st: State,
    known_sensors: usize,
    edit_at: Option<R>,
    tip: String,
}

impl App {
    pub fn new(hwnd: HWND, edit: HWND, ui: Ui, st: State) -> Self {
        let known_sensors = st.sensors.len();
        let mut app = Self {
            hwnd,
            edit,
            ui,
            st,
            known_sensors,
            edit_at: None,
            tip: String::new(),
        };
        app.sync_scale();
        app.load_editor();
        app
    }

    pub fn redraw(&self) {
        unsafe { InvalidateRect(self.hwnd, std::ptr::null(), 0) };
    }

    pub fn visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd) != 0 && IsIconic(self.hwnd) == 0 }
    }

    pub fn sync_scale(&mut self) {
        self.ui.scale = unsafe { GetDpiForWindow(self.hwnd) }.max(96) as f32 / 96.0;
        self.ui.fonts.set_scale(self.ui.scale);
        let font = self.ui.fonts.get(10.0, false, false);
        unsafe { SendMessageW(self.edit, WM_SETFONT, font as usize, 1) };
        self.edit_at = None;
        self.redraw();
    }

    /// Puts the selected fan's name in the native field; only on selection changes, so typing
    /// is never overwritten. The resulting EN_CHANGE is ignored while the app is borrowed.
    pub fn load_editor(&mut self) {
        let name = self.st.selected_fan().map_or("", |f| f.name.as_str());
        unsafe { SetWindowTextW(self.edit, wide(name).as_ptr()) };
    }

    pub fn renamed(&mut self) {
        let mut buf = [0u16; 128];
        let n = unsafe { GetWindowTextW(self.edit, buf.as_mut_ptr(), buf.len() as i32) };
        let text = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
        if let Some(f) = self.st.selected_fan_mut()
            && f.name != text
        {
            f.name = text;
            self.redraw();
        }
    }

    pub fn tick(&mut self) {
        let visible = self.visible();
        let finished = self.st.tick(visible);
        if finished || self.st.sensors.len() != self.known_sensors {
            self.known_sensors = self.st.sensors.len();
            self.load_editor();
        }
        if visible {
            self.redraw();
        }
        let hottest = self
            .st
            .sensors
            .iter()
            .filter_map(|s| s.temp)
            .fold(0.0, f32::max);
        let tip = format!(
            "SETTControl · {}",
            i18n::tray_status(self.st.settings.lang, hottest)
        );
        if tip != self.tip {
            tray::set_tip(self.hwnd, &tip);
            self.tip = tip;
        }
    }

    /// Double-buffered: everything is drawn on a memory bitmap, then copied in one blit.
    pub fn paint(&mut self) {
        let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
        let hdc = unsafe { BeginPaint(self.hwnd, &mut ps) };
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe { GetClientRect(self.hwnd, &mut rc) };
        let (w, h) = (rc.right.max(1), rc.bottom.max(1));
        unsafe {
            let mem = CreateCompatibleDC(hdc);
            let bmp = CreateCompatibleBitmap(hdc, w, h);
            let old = SelectObject(mem, bmp);
            let mut g = null_mut();
            GdipCreateFromHDC(mem, &mut g);
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
            let mut fonts = std::mem::take(&mut self.ui.fonts);
            let s = self.ui.scale;
            let mut canvas = Canvas {
                g,
                s,
                fonts: &mut fonts,
            };
            self.ui
                .paint(&mut canvas, &self.st, w as f32 / s, h as f32 / s);
            self.ui.fonts = fonts;
            GdipDeleteGraphics(g);
            BitBlt(hdc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
            SelectObject(mem, old);
            DeleteObject(bmp);
            DeleteDC(mem);
            EndPaint(self.hwnd, &ps);
        }
        self.place_edit();
    }

    /// Moves or hides the native name field to match the last paint.
    fn place_edit(&mut self) {
        if self.ui.name_rect == self.edit_at {
            return;
        }
        self.edit_at = self.ui.name_rect;
        let s = self.ui.scale;
        unsafe {
            match self.edit_at {
                Some(r) => {
                    MoveWindow(
                        self.edit,
                        (r.x * s).round() as i32,
                        (r.y * s).round() as i32,
                        (r.w * s).round() as i32,
                        (r.h * s).round() as i32,
                        1,
                    );
                    ShowWindow(self.edit, SW_SHOW);
                }
                None => {
                    ShowWindow(self.edit, SW_HIDE);
                }
            }
        }
    }
}
