//! Drawing on a GDI+ graphics in logical pixels: anti-aliased shapes through GDI+, ClearType
//! text through GDI on the same DC.

use std::{collections::HashMap, ptr::null_mut};

use windows_sys::Win32::{
    Foundation::RECT,
    Graphics::{Gdi::*, GdiPlus::*},
    UI::WindowsAndMessaging::{DI_NORMAL, DrawIconEx, HICON},
};

pub const BG: u32 = 0xFF1C_1C1C;
pub const SURFACE: u32 = 0xFF26_2626;
pub const BORDER: u32 = 0xFF34_3434;
pub const TEXT: u32 = 0xFFF3_F3F3;
pub const MUTED: u32 = 0xFF9A_9A9A;
pub const ACCENT: u32 = 0xFF60_CDFF;
pub const ACCENT_SOFT: u32 = 0x6660_CDFF;
pub const ACCENT_TINT: u32 = 0x1460_CDFF;
pub const ON_ACCENT: u32 = 0xFF0B_1A22;
pub const WARM: u32 = 0xFFFF_B74D;
pub const HOT: u32 = 0xFFFF_6B6B;
pub const GRID: u32 = 0x10FF_FFFF;
pub const TRACK: u32 = 0x14FF_FFFF;

pub fn temp_color(t: f32) -> u32 {
    if t >= 80.0 {
        HOT
    } else if t >= 60.0 {
        WARM
    } else {
        TEXT
    }
}

/// Opaque GDI COLORREF (0x00BBGGRR) of an ARGB color.
pub fn colorref(c: u32) -> u32 {
    ((c >> 16) & 0xFF) | (c & 0xFF00) | ((c & 0xFF) << 16)
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn startup() {
    let mut token = 0usize;
    let mut input: GdiplusStartupInput = unsafe { std::mem::zeroed() };
    input.GdiplusVersion = 1;
    unsafe { GdiplusStartup(&mut token, &input, null_mut()) };
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl R {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// GDI fonts by (logical size × 10, bold, icon font) at the current DPI scale.
#[derive(Default)]
pub struct Fonts {
    scale: f32,
    cache: HashMap<(i32, bool, bool), HFONT>,
}

impl Fonts {
    pub fn set_scale(&mut self, scale: f32) {
        if scale != self.scale {
            for (_, f) in self.cache.drain() {
                unsafe { DeleteObject(f) };
            }
            self.scale = scale;
        }
    }

    pub fn get(&mut self, size: f32, bold: bool, icon: bool) -> HFONT {
        let scale = self.scale;
        *self
            .cache
            .entry(((size * 10.0) as i32, bold, icon))
            .or_insert_with(|| {
                let face = wide(if icon {
                    "Segoe MDL2 Assets"
                } else {
                    "Segoe UI"
                });
                unsafe {
                    CreateFontW(
                        -(size * scale).round() as i32,
                        0,
                        0,
                        0,
                        if bold { 600 } else { 400 },
                        0,
                        0,
                        0,
                        1 as _,
                        0 as _,
                        0 as _,
                        5 as _,
                        0 as _,
                        face.as_ptr(),
                    )
                }
            })
    }
}

pub struct Canvas<'a> {
    pub g: *mut GpGraphics,
    pub s: f32,
    pub fonts: &'a mut Fonts,
}

fn pt(s: f32, (x, y): (f32, f32)) -> PointF {
    PointF { X: x * s, Y: y * s }
}

impl Canvas<'_> {
    fn with_brush(&self, c: u32, f: impl FnOnce(*mut GpBrush)) {
        let mut b = null_mut();
        unsafe { GdipCreateSolidFill(c, &mut b) };
        f(b.cast());
        unsafe { GdipDeleteBrush(b.cast()) };
    }

    fn with_pen(&self, c: u32, width: f32, f: impl FnOnce(*mut GpPen)) {
        let mut p = null_mut();
        unsafe { GdipCreatePen1(c, width * self.s, UnitPixel, &mut p) };
        f(p);
        unsafe { GdipDeletePen(p) };
    }

    pub fn fill(&mut self, r: R, c: u32) {
        let s = self.s;
        self.with_brush(c, |b| unsafe {
            GdipFillRectangle(self.g, b, r.x * s, r.y * s, r.w * s, r.h * s);
        });
    }

    /// Rounded rectangle, filled and/or outlined with a 1 px border.
    pub fn round(&mut self, r: R, radius: f32, fill: Option<u32>, stroke: Option<u32>) {
        let s = self.s;
        let (x, y, w, h) = (r.x * s, r.y * s, r.w * s, r.h * s);
        let d = (radius * 2.0 * s).min(w).min(h).max(0.1);
        let mut path = null_mut();
        unsafe {
            GdipCreatePath(FillModeAlternate, &mut path);
            GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
            GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
            GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
            GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
            GdipClosePathFigure(path);
        }
        if let Some(c) = fill {
            self.with_brush(c, |b| unsafe {
                GdipFillPath(self.g, b, path);
            });
        }
        if let Some(c) = stroke {
            self.with_pen(c, 1.0, |p| unsafe {
                GdipDrawPath(self.g, p, path);
            });
        }
        unsafe { GdipDeletePath(path) };
    }

    pub fn lines(&mut self, points: &[(f32, f32)], c: u32, width: f32) {
        let pts: Vec<PointF> = points.iter().map(|&p| pt(self.s, p)).collect();
        self.with_pen(c, width, |p| unsafe {
            GdipDrawLines(self.g, p, pts.as_ptr(), pts.len() as i32);
        });
    }

    pub fn polygon(&mut self, points: &[(f32, f32)], c: u32) {
        let pts: Vec<PointF> = points.iter().map(|&p| pt(self.s, p)).collect();
        self.with_brush(c, |b| unsafe {
            GdipFillPolygon(self.g, b, pts.as_ptr(), pts.len() as i32, FillModeAlternate);
        });
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, fill: Option<u32>, stroke: Option<u32>) {
        let s = self.s;
        let (x, y, d) = ((cx - r) * s, (cy - r) * s, 2.0 * r * s);
        if let Some(c) = fill {
            self.with_brush(c, |b| unsafe {
                GdipFillEllipse(self.g, b, x, y, d, d);
            });
        }
        if let Some(c) = stroke {
            self.with_pen(c, 2.0, |p| unsafe {
                GdipDrawEllipse(self.g, p, x, y, d, d);
            });
        }
    }

    /// Runs GDI code on the graphics' DC (the sanctioned way to mix GDI with GDI+).
    fn with_dc<T>(&mut self, f: impl FnOnce(HDC, &mut Fonts, f32) -> T) -> T {
        let mut hdc = null_mut();
        unsafe { GdipGetDC(self.g, &mut hdc) };
        let out = f(hdc, self.fonts, self.s);
        unsafe { GdipReleaseDC(self.g, hdc) };
        out
    }

    fn rect(s: f32, r: R) -> RECT {
        RECT {
            left: (r.x * s).round() as i32,
            top: (r.y * s).round() as i32,
            right: (r.right() * s).round() as i32,
            bottom: (r.bottom() * s).round() as i32,
        }
    }

    fn draw_text(&mut self, r: R, text: &str, font: (f32, bool, bool), c: u32, flags: u32) {
        let mut w = wide(text);
        self.with_dc(|hdc, fonts, s| unsafe {
            let old = SelectObject(hdc, fonts.get(font.0, font.1, font.2));
            SetBkMode(hdc, TRANSPARENT as _);
            SetTextColor(hdc, colorref(c));
            let mut rc = Self::rect(s, r);
            DrawTextW(hdc, w.as_mut_ptr(), -1, &mut rc, flags);
            SelectObject(hdc, old);
        });
    }

    /// One line, vertically centered in `r`, cut with "…" when too long.
    pub fn text(&mut self, r: R, text: &str, size: f32, bold: bool, c: u32, align: Align) {
        let h = match align {
            Align::Left => DT_LEFT,
            Align::Center => DT_CENTER,
            Align::Right => DT_RIGHT,
        };
        let flags = h | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX;
        self.draw_text(r, text, (size, bold, false), c, flags);
    }

    pub fn glyph(&mut self, r: R, glyph: &str, size: f32, c: u32) {
        let flags = DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX;
        self.draw_text(r, glyph, (size, false, true), c, flags);
    }

    /// Word-wrapped text from the top of `r`.
    pub fn wrap(&mut self, r: R, text: &str, size: f32, c: u32, center: bool) {
        let h = if center { DT_CENTER } else { DT_LEFT };
        self.draw_text(
            r,
            text,
            (size, false, false),
            c,
            h | DT_WORDBREAK | DT_NOPREFIX,
        );
    }

    /// Logical width of one line, or height of `text` wrapped at `wrap_width`.
    pub fn measure(&mut self, text: &str, size: f32, bold: bool, wrap_width: Option<f32>) -> f32 {
        let mut w = wide(text);
        self.with_dc(|hdc, fonts, s| unsafe {
            let old = SelectObject(hdc, fonts.get(size, bold, false));
            let mut rc = Self::rect(s, R::new(0.0, 0.0, wrap_width.unwrap_or(10_000.0), 0.0));
            let flags = match wrap_width {
                Some(_) => DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX,
                None => DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX,
            };
            DrawTextW(hdc, w.as_mut_ptr(), -1, &mut rc, flags);
            SelectObject(hdc, old);
            let px = if wrap_width.is_some() {
                rc.bottom - rc.top
            } else {
                rc.right - rc.left
            };
            px as f32 / s
        })
    }

    pub fn icon(&mut self, icon: HICON, x: f32, y: f32, size: f32) {
        self.with_dc(|hdc, _, s| unsafe {
            let px = (size * s).round() as i32;
            let (x, y) = ((x * s).round() as i32, (y * s).round() as i32);
            DrawIconEx(hdc, x, y, icon, px, px, 0, null_mut(), DI_NORMAL);
        });
    }
}
