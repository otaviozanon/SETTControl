//! Window state that is not app state (modals, drag, hit regions) plus the small widgets the
//! layout is built from. Everything is in logical pixels.

use sett_app::i18n::Lang;
use windows_sys::Win32::UI::WindowsAndMessaging::HICON;

use crate::gfx::*;

pub const PAD: f32 = 14.0;
pub const RADIUS: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hit {
    /// Swallows clicks so they don't reach what is under a modal.
    Block,
    /// The dimmed area around the settings panel: closes it.
    Backdrop,
    Fan(usize),
    Scan,
    Settings,
    Save,
    Discard,
    Sensor,
    Plot,
    Point(usize),
    Slider,
    Stop,
    Response(i32),
    Yes,
    No,
    Close,
    ShowHidden,
    ToggleHidden,
    Autostart,
    Lang(i32),
    Report,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Drag {
    Point(usize),
    Slider,
    /// A fan card held in the list; it only starts moving after a few pixels so a plain
    /// click still just selects.
    Card {
        index: usize,
        y0: f32,
        moved: bool,
    },
}

pub struct Ui {
    pub fonts: Fonts,
    pub scale: f32,
    pub icon: HICON,
    pub hits: Vec<(R, Hit)>,
    pub scan_prompt: bool,
    pub settings_open: bool,
    pub show_hidden: bool,
    pub reporting: bool,
    pub report_status: String,
    pub settings_status: String,
    pub drag: Option<Drag>,
    /// Where the native name field goes; `None` hides it.
    pub name_rect: Option<R>,
    pub plot: R,
    pub slider: R,
    /// Top of the first fan card, for drag and drop.
    pub list_top: f32,
}

pub fn t(lang: Lang, en: &'static str, pt: &'static str) -> &'static str {
    match lang {
        Lang::En => en,
        Lang::Pt => pt,
    }
}

impl Ui {
    pub fn new(icon: HICON) -> Self {
        Self {
            fonts: Fonts::default(),
            scale: 1.0,
            icon,
            hits: Vec::new(),
            scan_prompt: false,
            settings_open: false,
            show_hidden: false,
            reporting: false,
            report_status: String::new(),
            settings_status: String::new(),
            drag: None,
            name_rect: None,
            plot: R::default(),
            slider: R::default(),
            list_top: 0.0,
        }
    }

    /// Topmost region under the point; modals register after the main view.
    pub fn hit_at(&self, x: f32, y: f32) -> Option<Hit> {
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| r.contains(x, y))
            .map(|&(_, h)| h)
    }

    pub fn modal_open(&self, scanning: bool) -> bool {
        self.scan_prompt || self.settings_open || scanning
    }

    pub fn push(&mut self, r: R, hit: Hit) {
        self.hits.push((r, hit));
    }

    /// Text button; registers `hit` only when enabled.
    pub fn button(&mut self, c: &mut Canvas, r: R, label: &str, primary: bool, on: bool, hit: Hit) {
        let (fill, stroke, color) = match (primary, on) {
            (true, true) => (ACCENT, None, ON_ACCENT),
            (true, false) => (ACCENT_SOFT, None, ON_ACCENT),
            (false, true) => (SURFACE, Some(BORDER), TEXT),
            (false, false) => (SURFACE, Some(BORDER), MUTED),
        };
        c.round(r, RADIUS, Some(fill), stroke);
        c.text(r, label, 10.0, true, color, Align::Center);
        if on {
            self.push(r, hit);
        }
    }

    pub fn button_width(c: &mut Canvas, label: &str) -> f32 {
        c.measure(label, 10.0, true, None) + 24.0
    }

    /// Pill group such as Fast / Balanced / Quiet.
    pub fn segmented(
        &mut self,
        c: &mut Canvas,
        r: R,
        options: &[&str],
        selected: i32,
        hit: impl Fn(i32) -> Hit,
    ) {
        let n = options.len() as f32;
        let w = (r.w - 2.0 * (n - 1.0)) / n;
        for (i, label) in options.iter().enumerate() {
            let seg = R::new(r.x + i as f32 * (w + 2.0), r.y, w, r.h);
            let on = i as i32 == selected;
            let (fill, stroke, color) = if on {
                (Some(ACCENT_TINT), ACCENT_SOFT, ACCENT)
            } else {
                (None, BORDER, MUTED)
            };
            c.round(seg, 4.0, fill, Some(stroke));
            c.text(seg, label, 9.0, false, color, Align::Center);
            self.push(seg, hit(i as i32));
        }
    }

    pub fn switch(&mut self, c: &mut Canvas, r: R, on: bool, hit: Hit) {
        let knob_x = if on { r.right() - 9.0 } else { r.x + 9.0 };
        if on {
            c.round(r, 9.0, Some(ACCENT), None);
            c.circle(knob_x, r.y + 9.0, 5.0, Some(ON_ACCENT), None);
        } else {
            c.round(r, 9.0, None, Some(MUTED));
            c.circle(knob_x, r.y + 9.0, 5.0, Some(MUTED), None);
        }
        self.push(r, hit);
    }
}
