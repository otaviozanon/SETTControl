//! Mouse handling on the hit regions of the last paint. Anything that runs a modal loop
//! (menus) or a thread is returned as an `Action` so it runs without the app borrowed.

use sett_app::{autostart, fans, i18n::Lang, simple::Response, view};
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, SetFocus},
    WindowsAndMessaging::{
        WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONUP,
    },
};

use crate::{
    app::App,
    chart::SLIDER_MAX,
    paint::CARD_STEP,
    ui::{Drag, Hit},
};

pub enum Action {
    None,
    /// Sensor picker: `(name, current)` per choice.
    SensorMenu(Vec<(String, bool)>),
    /// Hardware report with the app's own findings, built off the UI thread.
    Report(String, Lang),
}

impl App {
    /// `(x, y)` in device pixels.
    pub fn mouse(&mut self, msg: u32, x: i32, y: i32) -> Action {
        let s = self.ui.scale;
        let (x, y) = (x as f32 / s, y as f32 / s);
        let hit = self.ui.hit_at(x, y);
        let action = match msg {
            WM_LBUTTONDBLCLK if hit == Some(Hit::Plot) => {
                let (rx, ry) = self.plot_ratio(x, y);
                self.edit_fan(|f| f.points = view::add_point(&f.points, rx, 1.0 - ry));
                Action::None
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                unsafe { SetFocus(self.hwnd) };
                hit.map_or(Action::None, |h| self.click(h, x, y))
            }
            WM_MOUSEMOVE => {
                match self.ui.drag {
                    Some(Drag::Point(i)) => {
                        let (rx, ry) = self.plot_ratio(x, y);
                        self.edit_fan(|f| f.points = view::move_point(&f.points, i, rx, 1.0 - ry));
                    }
                    Some(Drag::Slider) => self.slide(x),
                    Some(Drag::Card { index, y0, moved }) => {
                        if !moved && (y - y0).abs() < 4.0 {
                            return Action::None;
                        }
                        let show_hidden = self.ui.show_hidden;
                        let visible = fans::visible_indices(&self.st.draft, show_hidden);
                        if visible.is_empty() {
                            return Action::None;
                        }
                        let last = (visible.len() - 1) as f32;
                        let to_pos = ((y - self.ui.list_top) / CARD_STEP)
                            .floor()
                            .clamp(0.0, last) as usize;
                        let to = fans::move_visible(&mut self.st.draft, index, to_pos, show_hidden);
                        self.st.selected = to;
                        let index = to;
                        self.ui.drag = Some(Drag::Card {
                            index,
                            y0,
                            moved: true,
                        });
                    }
                    None => return Action::None,
                }
                Action::None
            }
            WM_LBUTTONUP => {
                if self.ui.drag.take().is_some() {
                    unsafe { ReleaseCapture() };
                }
                Action::None
            }
            WM_RBUTTONUP => {
                if let Some(Hit::Point(i)) = hit {
                    self.edit_fan(|f| f.points = view::remove_point(&f.points, i));
                }
                Action::None
            }
            _ => Action::None,
        };
        self.redraw();
        action
    }

    fn click(&mut self, hit: Hit, x: f32, y: f32) -> Action {
        let ui = &mut self.ui;
        match hit {
            Hit::Fan(i) => {
                self.st.selected = i.min(self.st.draft.len().saturating_sub(1));
                self.load_editor();
                self.grab(Drag::Card {
                    index: self.st.selected,
                    y0: y,
                    moved: false,
                });
            }
            Hit::Scan => ui.scan_prompt = true,
            Hit::Settings => ui.settings_open = !ui.settings_open,
            Hit::Close | Hit::Backdrop => ui.settings_open = false,
            Hit::ShowHidden => ui.show_hidden = !ui.show_hidden,
            Hit::ToggleHidden => self.edit_fan(|f| f.hidden = !f.hidden),
            Hit::Save => ui.settings_status = self.st.commit().err().unwrap_or_default(),
            Hit::Discard => {
                self.st.discard();
                self.load_editor();
            }
            Hit::Sensor => {
                let current = self.st.selected_fan().map(|f| f.sensor.clone());
                let items = self
                    .st
                    .sensor_choices()
                    .into_iter()
                    .map(|(id, name)| (name, current.as_deref() == Some(id.as_str())))
                    .collect();
                return Action::SensorMenu(items);
            }
            Hit::Point(i) => self.grab(Drag::Point(i)),
            Hit::Slider => {
                self.grab(Drag::Slider);
                self.slide(x);
            }
            Hit::Stop => self.edit_fan(|f| f.simple.allow_stop = !f.simple.allow_stop),
            Hit::Response(i) => self.edit_fan(|f| f.simple.response = Response::from_index(i)),
            Hit::Yes => {
                ui.scan_prompt = false;
                self.st.start_scan();
            }
            Hit::No => ui.scan_prompt = false,
            Hit::Autostart => {
                let on = !self.st.settings.start_with_windows;
                ui.settings_status = match autostart::set(on) {
                    Ok(()) => {
                        self.st.settings.start_with_windows = on;
                        self.st
                            .settings
                            .save()
                            .err()
                            .map(|e| e.to_string())
                            .unwrap_or_default()
                    }
                    Err(e) => e,
                };
            }
            Hit::Lang(i) => {
                self.st.settings.lang = Lang::from_index(i);
                let saved = self.st.settings.save();
                ui.settings_status = saved.err().map(|e| e.to_string()).unwrap_or_default();
            }
            Hit::Report => {
                ui.reporting = true;
                ui.report_status.clear();
                return Action::Report(self.st.report_extra(), self.st.settings.lang);
            }
            Hit::Plot | Hit::Block => {}
        }
        Action::None
    }

    fn grab(&mut self, drag: Drag) {
        self.ui.drag = Some(drag);
        unsafe { SetCapture(self.hwnd) };
    }

    fn plot_ratio(&self, x: f32, y: f32) -> (f32, f32) {
        let p = self.ui.plot;
        ((x - p.x) / p.w, (y - p.y) / p.h)
    }

    fn slide(&mut self, x: f32) {
        let t = self.ui.slider;
        let value = ((x - t.x) / t.w).clamp(0.0, 1.0) * SLIDER_MAX;
        self.edit_fan(|f| f.simple.minimum = value.round());
    }

    fn edit_fan(&mut self, f: impl FnOnce(&mut sett_app::fans::FanConfig)) {
        if let Some(fan) = self.st.selected_fan_mut() {
            f(fan);
        }
    }

    pub fn set_sensor(&mut self, index: usize) {
        if let Some((id, _)) = self.st.sensor_choices().into_iter().nth(index) {
            self.edit_fan(|f| f.sensor = id);
            self.redraw();
        }
    }
}
