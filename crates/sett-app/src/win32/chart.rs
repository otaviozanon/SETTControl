//! Curve chart and the minimum / stop / response panel under it.

use sett_app::{state::State, view};

use crate::{
    gfx::*,
    ui::{Drag, Hit, RADIUS, Ui, t},
};

pub const SLIDER_MAX: f32 = 60.0;

impl Ui {
    pub(crate) fn chart(&mut self, c: &mut Canvas, points: &[(f32, f32)], temp: Option<f32>, r: R) {
        c.round(r, RADIUS, Some(SURFACE), Some(BORDER));
        let plot = R::new(r.x + 36.0, r.y + 12.0, r.w - 50.0, r.h - 36.0);
        self.plot = plot;
        self.push(plot, Hit::Plot);
        for i in 0..5 {
            let f = i as f32 / 4.0;
            let y = plot.y + plot.h * f;
            let x = plot.x + plot.w * f;
            c.fill(R::new(plot.x, y, plot.w, 1.0), GRID);
            c.fill(R::new(x, plot.y, 1.0, plot.h), GRID);
            let pct = format!("{}%", 100 - i * 25);
            c.text(
                R::new(plot.x - 34.0, y - 6.0, 28.0, 12.0),
                &pct,
                9.0,
                false,
                MUTED,
                Align::Right,
            );
            let deg = format!("{}°C", 20 + i * 20);
            c.text(
                R::new(x - 16.0, plot.bottom() + 5.0, 32.0, 12.0),
                &deg,
                9.0,
                false,
                MUTED,
                Align::Center,
            );
        }
        let (Some(&first), Some(&last)) = (points.first(), points.last()) else {
            return;
        };
        let px = |t: f32| plot.x + plot.w * view::temp_to_x(t);
        let py = |p: f32| plot.y + plot.h * (1.0 - p.clamp(0.0, 100.0) / 100.0);
        let mut curve = vec![(plot.x, py(first.1))];
        curve.extend(points.iter().map(|&(t, p)| (px(t), py(p))));
        curve.push((plot.right(), py(last.1)));
        let mut area = curve.clone();
        area.extend([(plot.right(), plot.bottom()), (plot.x, plot.bottom())]);
        c.polygon(&area, 0x3860_CDFF);
        c.lines(&curve, ACCENT, 2.0);

        let at = temp.unwrap_or(view::TEMP_MIN);
        let mx = px(at);
        c.fill(R::new(mx, plot.y, 1.0, plot.h), 0x24FF_FFFF);
        let my = py(view::value_at(points, at));
        c.circle(mx, my, 8.0, Some(0x1FFF_FFFF), None);
        c.circle(mx, my, 4.0, Some(0xFFFF_FFFF), None);

        for (i, &(t, p)) in points.iter().enumerate() {
            let (x, y) = (px(t), py(p));
            let dragged = self.drag == Some(Drag::Point(i));
            let fill = if dragged { ACCENT } else { SURFACE };
            c.circle(
                x,
                y,
                if dragged { 7.0 } else { 6.0 },
                Some(fill),
                Some(ACCENT),
            );
            self.push(R::new(x - 12.0, y - 12.0, 24.0, 24.0), Hit::Point(i));
            if dragged {
                let label = format!("{t:.0}°C  ·  {p:.0}%");
                let lw = c.measure(&label, 9.0, false, None) + 12.0;
                let ty = if p > 80.0 { y + 14.0 } else { y - 32.0 };
                let tip = R::new(x - lw / 2.0, ty, lw, 18.0);
                c.round(tip, 4.0, Some(0xCC00_0000), Some(BORDER));
                c.text(tip, &label, 9.0, false, TEXT, Align::Center);
            }
        }
    }

    pub(crate) fn fan_panel(&mut self, c: &mut Canvas, st: &State, r: R) {
        let lang = st.settings.lang;
        let Some(fan) = st.selected_fan() else { return };
        c.round(r, RADIUS, Some(SURFACE), Some(BORDER));
        let y = r.y + 10.0;

        let resp = R::new(r.right() - 10.0 - 200.0, y, 200.0, 36.0);
        c.text(
            R::new(resp.x, y, resp.w, 12.0),
            t(lang, "Response *", "Resposta *"),
            9.0,
            false,
            MUTED,
            Align::Left,
        );
        let options = [
            t(lang, "Fast", "Rápida"),
            t(lang, "Balanced", "Equilibrada"),
            t(lang, "Quiet", "Silenciosa"),
        ];
        let seg = R::new(resp.x, y + 15.0, resp.w, 22.0);
        self.segmented(c, seg, &options, fan.simple.response.index(), Hit::Response);

        let stop_label = t(lang, "Stop below minimum", "Parar abaixo do mínimo");
        let lw = c.measure(stop_label, 9.0, false, None);
        let sx = resp.x - 16.0 - lw;
        c.text(
            R::new(sx, y, lw, 12.0),
            stop_label,
            9.0,
            false,
            MUTED,
            Align::Left,
        );
        self.switch(
            c,
            R::new(sx, y + 17.0, 36.0, 18.0),
            fan.simple.allow_stop,
            Hit::Stop,
        );

        let mx = r.x + 10.0;
        let mw = sx - 16.0 - mx;
        let label = t(lang, "Minimum speed", "Velocidade mínima");
        c.text(
            R::new(mx, y, mw, 12.0),
            label,
            9.0,
            false,
            MUTED,
            Align::Left,
        );
        let value = format!("{:.0}%", fan.simple.minimum);
        c.text(
            R::new(mx, y, mw, 12.0),
            &value,
            9.0,
            true,
            TEXT,
            Align::Right,
        );
        let track = R::new(mx, y + 24.0, mw, 4.0);
        self.slider = track;
        let ratio = (fan.simple.minimum / SLIDER_MAX).clamp(0.0, 1.0);
        c.round(track, 2.0, Some(TRACK), None);
        c.round(
            R::new(track.x, track.y, track.w * ratio, track.h),
            2.0,
            Some(ACCENT),
            None,
        );
        let kx = track.x + track.w * ratio;
        c.circle(kx, track.y + 2.0, 9.0, Some(0xFF45_4545), None);
        c.circle(kx, track.y + 2.0, 5.0, Some(ACCENT), None);
        self.push(
            R::new(track.x - 9.0, track.y - 10.0, track.w + 18.0, 24.0),
            Hit::Slider,
        );
    }
}
