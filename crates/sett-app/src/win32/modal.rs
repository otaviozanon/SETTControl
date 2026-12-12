//! Scan prompt, scan progress and the settings panel, drawn over the main view.

use sett_app::{i18n, state::State};

use crate::{
    gfx::*,
    ui::{Hit, PAD, Ui, t},
};

const CARD_W: f32 = 340.0;
const PANEL_W: f32 = 260.0;

impl Ui {
    pub(crate) fn modals(&mut self, c: &mut Canvas, st: &State, w: f32, h: f32) {
        let lang = st.settings.lang;
        if let Some(scan) = &st.scan {
            let text = i18n::scan_text(
                lang,
                scan.channel().map_or(0, |c| c + 1),
                st.hw.pwm_count(),
                scan.seconds_left(),
            );
            let title = t(lang, "Scanning fans…", "Escaneando fans…");
            let card = self.card(c, w, h, title, &text, 16.0);
            let bar = R::new(
                card.x + 18.0,
                card.bottom() - 18.0 - 4.0,
                card.w - 36.0,
                4.0,
            );
            c.round(bar, 2.0, Some(TRACK), None);
            let filled = R::new(bar.x, bar.y, bar.w * scan.progress().clamp(0.0, 1.0), bar.h);
            c.round(filled, 2.0, Some(ACCENT), None);
        } else if self.scan_prompt {
            let body = t(
                lang,
                "Do you want to start the scanner to see all available fans? Each fan output is taken from minimum to maximum for 10 s; the BIOS controls the others meanwhile.",
                "Deseja iniciar o scanner para ver todas as fans disponíveis? Cada saída de fan vai do mínimo ao máximo em 10 s; enquanto isso a BIOS controla as outras.",
            );
            let card = self.card(c, w, h, t(lang, "Scan fans?", "Escanear fans?"), body, 40.0);
            let y = card.bottom() - 18.0 - 28.0;
            let yes = t(lang, "Yes", "Sim");
            let yw = Ui::button_width(c, yes);
            let yes_r = R::new(card.right() - 18.0 - yw, y, yw, 28.0);
            self.button(c, yes_r, yes, true, true, Hit::Yes);
            let no = t(lang, "No", "Não");
            let nw = Ui::button_width(c, no);
            self.button(
                c,
                R::new(yes_r.x - 8.0 - nw, y, nw, 28.0),
                no,
                false,
                true,
                Hit::No,
            );
        } else if self.settings_open {
            self.settings_panel(c, st, w, h);
        }
    }

    /// Dimmed backdrop plus a centered card with a title and wrapped text; `extra` is the
    /// height reserved under the text for buttons or a progress bar.
    fn card(&mut self, c: &mut Canvas, w: f32, h: f32, title: &str, body: &str, extra: f32) -> R {
        c.fill(R::new(0.0, 0.0, w, h), 0x9900_0000);
        self.push(R::new(0.0, 0.0, w, h), Hit::Block);
        let inner = CARD_W - 36.0;
        let body_h = c.measure(body, 10.0, false, Some(inner));
        // padding + title + gap, body, extra, padding
        let ch = 48.0 + body_h + extra + 18.0;
        let card = R::new((w - CARD_W) / 2.0, (h - ch) / 2.0, CARD_W, ch);
        c.round(card, 8.0, Some(SURFACE), Some(BORDER));
        c.text(
            R::new(card.x + 18.0, card.y + 18.0, inner, 18.0),
            title,
            13.0,
            true,
            TEXT,
            Align::Left,
        );
        let br = R::new(card.x + 18.0, card.y + 48.0, inner, body_h + 4.0);
        c.wrap(br, body, 10.0, MUTED, false);
        card
    }

    fn settings_panel(&mut self, c: &mut Canvas, st: &State, w: f32, h: f32) {
        let lang = st.settings.lang;
        c.fill(R::new(0.0, 0.0, w, h), 0x6600_0000);
        self.push(R::new(0.0, 0.0, w, h), Hit::Backdrop);
        let inner = PANEL_W - 28.0;
        let desc = t(
            lang,
            "Board or fan not detected, or an error? Create a hardware report and open an issue on GitHub so support can be added.",
            "Placa ou fan não detectado, ou algum erro? Gere um relatório de hardware e abra uma issue no GitHub para o suporte ser adicionado.",
        );
        let desc_h = c.measure(desc, 9.0, false, Some(inner));
        let wrapped = |c: &mut Canvas, s: &str| {
            if s.is_empty() {
                0.0
            } else {
                c.measure(s, 9.0, false, Some(inner)) + 6.0
            }
        };
        let report_h = wrapped(c, &self.report_status);
        let status_h = wrapped(c, &self.settings_status);
        let ph = 14.0
            + 22.0
            + 12.0
            + 30.0
            + 12.0
            + 40.0
            + 12.0
            + (14.0 + 4.0 + desc_h + 6.0 + 28.0)
            + report_h
            + status_h
            + 14.0;
        let p = R::new(w - PAD - PANEL_W, 50.0, PANEL_W, ph);
        c.round(p, 8.0, Some(SURFACE), Some(BORDER));
        self.push(p, Hit::Block);
        let x = p.x + 14.0;
        let mut y = p.y + 14.0;

        let title = t(lang, "Settings", "Configurações");
        c.text(
            R::new(x, y, inner, 22.0),
            title,
            12.0,
            true,
            TEXT,
            Align::Left,
        );
        let close = R::new(p.right() - 14.0 - 22.0, y, 22.0, 22.0);
        c.round(close, 6.0, Some(SURFACE), Some(BORDER));
        c.glyph(close, "\u{E711}", 10.0, TEXT);
        self.push(close, Hit::Close);
        y += 22.0 + 12.0;

        let start = t(lang, "Start with Windows", "Iniciar com o Windows");
        c.text(
            R::new(x, y, inner - 44.0, 15.0),
            start,
            10.0,
            false,
            TEXT,
            Align::Left,
        );
        let sub = t(
            lang,
            "Starts minimized to the tray",
            "Inicia minimizado na bandeja",
        );
        c.text(
            R::new(x, y + 15.0, inner - 44.0, 13.0),
            sub,
            9.0,
            false,
            MUTED,
            Align::Left,
        );
        let sw = R::new(p.right() - 14.0 - 36.0, y + 6.0, 36.0, 18.0);
        self.switch(c, sw, st.settings.start_with_windows, Hit::Autostart);
        y += 30.0 + 12.0;

        c.text(
            R::new(x, y, inner, 14.0),
            t(lang, "Language", "Idioma"),
            10.0,
            false,
            TEXT,
            Align::Left,
        );
        let seg = R::new(x, y + 18.0, inner, 22.0);
        self.segmented(c, seg, &["English", "Português"], lang.index(), Hit::Lang);
        y += 40.0 + 12.0;

        let diag = t(lang, "Diagnostics", "Diagnóstico");
        c.text(
            R::new(x, y, inner, 14.0),
            diag,
            10.0,
            false,
            TEXT,
            Align::Left,
        );
        y += 18.0;
        c.wrap(R::new(x, y, inner, desc_h + 4.0), desc, 9.0, MUTED, false);
        y += desc_h + 6.0;
        let label = if self.reporting {
            t(lang, "Creating report…", "Gerando relatório…")
        } else {
            t(
                lang,
                "Create report and open issue",
                "Gerar relatório e abrir issue",
            )
        };
        let bw = Ui::button_width(c, label).min(inner);
        let reporting = self.reporting;
        self.button(
            c,
            R::new(x, y, bw, 28.0),
            label,
            false,
            !reporting,
            Hit::Report,
        );
        y += 28.0;
        if report_h > 0.0 {
            let text = self.report_status.clone();
            c.wrap(
                R::new(x, y + 6.0, inner, report_h),
                &text,
                9.0,
                MUTED,
                false,
            );
            y += report_h;
        }
        if status_h > 0.0 {
            let text = self.settings_status.clone();
            c.wrap(R::new(x, y + 6.0, inner, status_h), &text, 9.0, WARM, false);
        }
    }
}
