//! The main view: header, CPU/GPU chips, board line, fan list, curve editor, save bar.

use sett_app::{fans, i18n, state::State};

use crate::{
    gfx::*,
    ui::{Hit, PAD, RADIUS, Ui, t},
};

const LIST_W: f32 = 210.0;
const CARD_H: f32 = 54.0;
/// Card height plus the gap to the next card.
pub const CARD_STEP: f32 = CARD_H + 6.0;

impl Ui {
    pub fn paint(&mut self, c: &mut Canvas, st: &State, w: f32, h: f32) {
        self.hits.clear();
        self.name_rect = None;
        c.fill(R::new(0.0, 0.0, w, h), BG);
        self.header(c, st, w);
        let top = self.sensors(c, st, w);
        let bar_y = h - PAD - 28.0;
        self.save_bar(c, st, w, bar_y);
        let bottom = bar_y - 10.0;
        self.fan_list(c, st, top, bottom);
        let editor = R::new(
            PAD + LIST_W + 12.0,
            top,
            w - 2.0 * PAD - LIST_W - 12.0,
            bottom - top,
        );
        self.editor(c, st, editor);
        self.modals(c, st, w, h);
        if self.modal_open(st.scan.is_some()) {
            self.name_rect = None;
        }
    }

    fn header(&mut self, c: &mut Canvas, st: &State, w: f32) {
        let lang = st.settings.lang;
        c.icon(self.icon, PAD, 15.0, 28.0);
        let gear = R::new(w - PAD - 30.0, 15.0, 30.0, 30.0);
        c.round(gear, RADIUS, Some(SURFACE), Some(BORDER));
        c.glyph(gear, "\u{E713}", 13.0, TEXT);
        self.push(gear, Hit::Settings);
        let label = t(lang, "Scan fans", "Escanear fans");
        let bw = Ui::button_width(c, label);
        let scan = R::new(gear.x - 8.0 - bw, 16.0, bw, 28.0);
        let can_scan = st.hw.pwm_count() > 0 && st.scan.is_none();
        self.button(c, scan, label, false, can_scan, Hit::Scan);
        let text_w = scan.x - 8.0 - 50.0;
        c.text(
            R::new(50.0, 13.0, text_w, 20.0),
            "SETTControl",
            15.0,
            true,
            TEXT,
            Align::Left,
        );
        c.text(
            R::new(50.0, 32.0, text_w, 13.0),
            &st.status_line(),
            9.0,
            false,
            MUTED,
            Align::Left,
        );
    }

    /// CPU/GPU chips and the board line; returns where the grid starts.
    fn sensors(&mut self, c: &mut Canvas, st: &State, w: f32) -> f32 {
        let lang = st.settings.lang;
        let chips: Vec<_> = st
            .sensors
            .iter()
            .filter(|s| !s.id.starts_with("board"))
            .collect();
        let y = 56.0;
        if !chips.is_empty() {
            let n = chips.len() as f32;
            let cw = (w - 2.0 * PAD - 8.0 * (n - 1.0)) / n;
            for (i, s) in chips.iter().enumerate() {
                let r = R::new(PAD + i as f32 * (cw + 8.0), y, cw, 40.0);
                c.round(r, RADIUS, Some(SURFACE), Some(BORDER));
                let temp = s.temp.unwrap_or(0.0);
                if let Some(hist) = st.history.get(&s.id).filter(|h| h.len() > 1) {
                    let lo = hist.iter().copied().fold(f32::MAX, f32::min) - 2.0;
                    let hi = hist.iter().copied().fold(f32::MIN, f32::max) + 2.0;
                    let area = R::new(r.x + r.w * 0.5, r.y + 8.0, r.w * 0.5 - 8.0, r.h - 16.0);
                    let step = area.w / (hist.len() - 1) as f32;
                    let pts: Vec<(f32, f32)> = hist
                        .iter()
                        .enumerate()
                        .map(|(i, &v)| {
                            let ratio = ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
                            (area.x + i as f32 * step, area.bottom() - ratio * area.h)
                        })
                        .collect();
                    c.lines(&pts, (temp_color(temp) & 0x00FF_FFFF) | 0x7300_0000, 1.0);
                }
                let half = r.w * 0.5 - 10.0;
                let name = i18n::tr(lang, &s.name);
                c.text(
                    R::new(r.x + 10.0, r.y + 5.0, half, 13.0),
                    &name,
                    9.0,
                    false,
                    MUTED,
                    Align::Left,
                );
                let value = s.temp.map_or("—".into(), |t| format!("{t:.1} °C"));
                let color = temp_color(temp);
                c.text(
                    R::new(r.x + 10.0, r.y + 17.0, half, 19.0),
                    &value,
                    13.0,
                    true,
                    color,
                    Align::Left,
                );
            }
        }
        let board: Vec<f32> = st
            .sensors
            .iter()
            .filter(|s| s.id.starts_with("board"))
            .filter_map(|s| s.temp)
            .collect();
        let line = i18n::board_temps(lang, &board);
        let mut top = y + 40.0 + 10.0;
        if !line.is_empty() {
            c.text(
                R::new(PAD, top, w - 2.0 * PAD, 12.0),
                &line,
                9.0,
                false,
                MUTED,
                Align::Left,
            );
            top += 18.0;
        }
        top
    }

    fn save_bar(&mut self, c: &mut Canvas, st: &State, w: f32, y: f32) {
        let lang = st.settings.lang;
        let dirty = st.dirty();
        let save = t(lang, "Save", "Salvar");
        let sw = Ui::button_width(c, save);
        let save_r = R::new(w - PAD - sw, y, sw, 28.0);
        self.button(c, save_r, save, true, dirty, Hit::Save);
        let discard = t(lang, "Discard", "Descartar");
        let dw = Ui::button_width(c, discard);
        let discard_r = R::new(save_r.x - 8.0 - dw, y, dw, 28.0);
        self.button(c, discard_r, discard, false, dirty, Hit::Discard);
        let status = i18n::save_status(
            lang,
            dirty,
            !st.saved.is_empty(),
            st.settings.start_with_windows,
        );
        let color = if dirty { WARM } else { MUTED };
        let r = R::new(PAD, y, discard_r.x - 8.0 - PAD, 28.0);
        c.text(r, &status, 9.0, false, color, Align::Left);
    }
}

impl Ui {
    fn fan_list(&mut self, c: &mut Canvas, st: &State, top: f32, bottom: f32) {
        let lang = st.settings.lang;
        c.text(
            R::new(PAD, top, LIST_W, 12.0),
            "Fans",
            9.0,
            false,
            MUTED,
            Align::Left,
        );
        let hidden = st.draft.iter().filter(|f| f.hidden).count();
        if hidden > 0 {
            let label = format!("{} ({hidden})", t(lang, "Hidden", "Ocultos"));
            let w = c.measure(&label, 9.0, false, None) + 8.0;
            let r = R::new(PAD + LIST_W - w, top - 2.0, w, 14.0);
            let color = if self.show_hidden { ACCENT } else { MUTED };
            c.text(r, &label, 9.0, false, color, Align::Right);
            self.push(r, Hit::ShowHidden);
        }
        let indices = fans::visible_indices(&st.draft, self.show_hidden);
        if indices.is_empty() {
            let text = if st.draft.is_empty() {
                t(
                    lang,
                    "No fans yet. Click \"Scan fans\" to find them. Board not supported? Settings → Diagnostics.",
                    "Nenhum fan ainda. Clique em \"Escanear fans\" para encontrá-los. Placa não suportada? Configurações → Diagnóstico.",
                )
            } else {
                t(
                    lang,
                    "All fans are hidden. Click \"Hidden\" to show them.",
                    "Todos os fans estão ocultos. Clique em \"Ocultos\" para mostrá-los.",
                )
            };
            c.wrap(
                R::new(PAD, top + 18.0, LIST_W, 90.0),
                text,
                9.0,
                MUTED,
                false,
            );
            return;
        }
        self.list_top = top + 18.0;
        for (pos, &i) in indices.iter().enumerate() {
            let f = &st.draft[i];
            let r = R::new(PAD, self.list_top + pos as f32 * CARD_STEP, LIST_W, CARD_H);
            if r.bottom() > bottom {
                break;
            }
            let selected = i == st.selected;
            let (fill, stroke) = if selected {
                (ACCENT_TINT, ACCENT_SOFT)
            } else {
                (SURFACE, BORDER)
            };
            c.round(r, RADIUS, Some(fill), Some(stroke));
            if selected {
                c.round(
                    R::new(r.x, r.y + 10.0, 3.0, r.h - 20.0),
                    1.5,
                    Some(ACCENT),
                    None,
                );
            }
            let output = st.output(&f.id);
            let (value, color, size) = match output {
                Some(p) => (format!("{p:.0}%"), ACCENT, 12.0),
                None if f.controllable() && f.gpu.is_some() => ("Driver".into(), MUTED, 10.0),
                None if f.controllable() => ("BIOS".into(), MUTED, 10.0),
                None => ("—".into(), MUTED, 10.0),
            };
            let inner = R::new(r.x + 12.0, r.y, r.w - 22.0, r.h);
            c.text(
                R::new(inner.x, r.y + 6.0, inner.w - 46.0, 18.0),
                &f.name,
                11.0,
                true,
                TEXT,
                Align::Left,
            );
            c.text(
                R::new(inner.right() - 46.0, r.y + 6.0, 46.0, 18.0),
                &value,
                size,
                true,
                color,
                Align::Right,
            );
            let rpm = st.fan_rpm(f);
            let sub = if f.gpu.is_some() && !f.controllable() {
                i18n::gpu_fan_subtitle(lang)
            } else {
                i18n::fan_subtitle(
                    lang,
                    f.controllable(),
                    f.pwm.is_some(),
                    &st.sensor_name(&f.sensor),
                )
            };
            let row = R::new(inner.x, r.y + 25.0, inner.w, 13.0);
            c.text(row, &sub, 9.0, false, MUTED, Align::Left);
            c.text(row, &i18n::rpm(lang, rpm), 9.0, false, MUTED, Align::Right);
            let bar = R::new(inner.x, r.y + 43.0, inner.w, 3.0);
            c.round(bar, 1.5, Some(TRACK), None);
            if let Some(p) = output {
                let filled = R::new(bar.x, bar.y, bar.w * (p / 100.0).clamp(0.0, 1.0), bar.h);
                c.round(filled, 1.5, Some(ACCENT), None);
            }
            self.push(r, Hit::Fan(i));
        }
    }

    fn editor(&mut self, c: &mut Canvas, st: &State, r: R) {
        let lang = st.settings.lang;
        let Some(fan) = st.selected_fan() else { return };
        let mut name_w = r.w;
        if fan.controllable() {
            let sensor = R::new(r.right() - 150.0, r.y, 150.0, 28.0);
            c.round(sensor, RADIUS, Some(SURFACE), Some(BORDER));
            let name = st.sensor_name(&fan.sensor);
            c.text(
                R::new(sensor.x + 10.0, sensor.y, sensor.w - 32.0, 28.0),
                &name,
                10.0,
                false,
                TEXT,
                Align::Left,
            );
            c.glyph(
                R::new(sensor.right() - 26.0, sensor.y, 20.0, 28.0),
                "\u{E70D}",
                9.0,
                MUTED,
            );
            self.push(sensor, Hit::Sensor);
            let label = t(lang, "Follows", "Segue");
            let lw = c.measure(label, 9.0, false, None);
            c.text(
                R::new(sensor.x - 8.0 - lw, r.y, lw, 28.0),
                label,
                9.0,
                false,
                MUTED,
                Align::Left,
            );
            name_w = sensor.x - 16.0 - lw - r.x;
        }
        let name = R::new(r.x, r.y, name_w, 28.0);
        c.round(name, RADIUS, Some(SURFACE), Some(BORDER));
        self.name_rect = Some(R::new(name.x + 8.0, name.y + 6.0, name.w - 16.0, 16.0));

        if !fan.controllable() {
            let info = R::new(r.x, r.y + 36.0, r.w, r.h - 36.0);
            c.round(info, RADIUS, Some(SURFACE), Some(BORDER));
            let text = if fan.gpu.is_some() {
                i18n::gpu_fan_info(lang)
            } else if fan.pwm.is_some() {
                i18n::no_rpm_fan_info(lang)
            } else {
                i18n::fixed_fan_info(lang, fan.min_rpm, fan.max_rpm)
            };
            let label = if fan.hidden {
                t(lang, "Show in list", "Mostrar na lista")
            } else {
                t(lang, "Hide from list", "Ocultar da lista")
            };
            let bw = Ui::button_width(c, label);
            let btn = R::new(
                info.right() - 18.0 - bw,
                info.bottom() - 18.0 - 28.0,
                bw,
                28.0,
            );
            self.button(c, btn, label, false, true, Hit::ToggleHidden);
            let tr = R::new(
                info.x + 20.0,
                info.y + 20.0,
                info.w - 40.0,
                (btn.y - 10.0 - (info.y + 20.0)).max(20.0),
            );
            c.wrap(tr, &text, 10.0, MUTED, true);
            return;
        }
        let temp = st.temp(&fan.sensor);
        let sensor = st.sensor_name(&fan.sensor);
        let input = temp.map_or(format!("{sensor} · —"), |t| {
            format!("{sensor} · {t:.1} °C")
        });
        c.text(
            R::new(r.x, r.y + 34.0, r.w, 14.0),
            &input,
            9.0,
            false,
            MUTED,
            Align::Right,
        );
        let note = i18n::response_note(lang);
        let note_h = c.measure(&note, 8.0, false, Some(r.w)) + 2.0;
        c.wrap(
            R::new(r.x, r.bottom() - note_h, r.w, note_h),
            &note,
            8.0,
            MUTED,
            false,
        );
        let panel = R::new(r.x, r.bottom() - note_h - 6.0 - 56.0, r.w, 56.0);
        let hint_y = panel.y - 6.0 - 12.0;
        let hint = t(
            lang,
            "Drag to move · double-click to add · right-click a point to remove",
            "Arraste para mover · duplo clique adiciona · botão direito no ponto remove",
        );
        c.text(
            R::new(r.x, hint_y, r.w, 12.0),
            hint,
            8.0,
            false,
            MUTED,
            Align::Center,
        );
        let chart = R::new(r.x, r.y + 52.0, r.w, hint_y - 6.0 - (r.y + 52.0));
        self.chart(c, &fan.points, temp, chart);
        self.fan_panel(c, st, panel);
    }
}
