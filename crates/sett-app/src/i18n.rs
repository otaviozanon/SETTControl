//! English / Portuguese strings built from app data (fixed labels live in `win32::ui::t`).

use crate::simple::Response;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Pt,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Pt => "pt",
        }
    }

    /// Accepts `en`, `pt`, and region forms such as `pt-BR`.
    pub fn from_code(code: &str) -> Option<Self> {
        match code.trim().get(..2)?.to_ascii_lowercase().as_str() {
            "en" => Some(Lang::En),
            "pt" => Some(Lang::Pt),
            _ => None,
        }
    }

    pub fn index(self) -> i32 {
        match self {
            Lang::En => 0,
            Lang::Pt => 1,
        }
    }

    pub fn from_index(i: i32) -> Self {
        if i == 1 { Lang::Pt } else { Lang::En }
    }

    /// Windows UI language, defaulting to English.
    pub fn system() -> Self {
        #[cfg(windows)]
        {
            use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
            // Primary language id 0x16 = Portuguese.
            if unsafe { GetUserDefaultUILanguage() } & 0x3FF == 0x16 {
                return Lang::Pt;
            }
        }
        Lang::En
    }
}

fn pick(lang: Lang, en: &str, pt: &str) -> String {
    match lang {
        Lang::En => en.to_owned(),
        Lang::Pt => pt.to_owned(),
    }
}

/// Translates a sensor name from `sett_hw` ("Board 2" -> "Placa 2"); others are unchanged.
pub fn tr(lang: Lang, en: &str) -> String {
    match (lang, en.strip_prefix("Board ")) {
        (Lang::Pt, Some(n)) => format!("Placa {n}"),
        _ => en.to_owned(),
    }
}

/// One compact line for the motherboard sensors, e.g. "Board  72 · 35 °C"; empty when none.
pub fn board_temps(lang: Lang, temps: &[f32]) -> String {
    if temps.is_empty() {
        return String::new();
    }
    let values: Vec<String> = temps.iter().map(|t| format!("{t:.0}")).collect();
    let label = pick(lang, "Board", "Placa");
    format!("{label}  {} °C", values.join(" · "))
}

pub fn tray_status(lang: Lang, hottest: f32) -> String {
    match lang {
        Lang::En => format!("hottest {hottest:.0} °C"),
        Lang::Pt => format!("mais quente {hottest:.0} °C"),
    }
}

pub fn fan_subtitle(lang: Lang, controllable: bool, pwm: bool, sensor: &str) -> String {
    match (controllable, pwm, lang) {
        (true, _, Lang::En) => format!("Curve · {sensor}"),
        (true, _, Lang::Pt) => format!("Curva · {sensor}"),
        (false, true, _) => pick(lang, "No RPM · read only", "Sem RPM · só leitura"),
        (false, false, _) => pick(lang, "No PWM · read only", "Sem PWM · só leitura"),
    }
}

pub fn gpu_fan_subtitle(lang: Lang) -> String {
    pick(lang, "GPU · read only *", "GPU · só leitura *")
}

pub fn gpu_fan_info(lang: Lang) -> String {
    pick(
        lang,
        "* The card's driver didn't accept fan control (AMD: manual fan tuning, RX 5000 or \
         newer; NVIDIA: NVML, driver R520 or newer), so the driver keeps controlling it. \
         SETTControl only shows its speed.",
        "* O driver da placa não aceitou o controle do fan (AMD: ajuste manual do fan, RX 5000 \
         ou mais nova; NVIDIA: NVML, driver R520 ou mais novo), então o driver continua \
         controlando. O SETTControl só mostra a velocidade.",
    )
}

/// Footnote of the response picker, built from the real settings of each response.
pub fn response_note(lang: Lang) -> String {
    let (bu, bd, bh) = Response::Balanced.params();
    let (qu, qd, qh) = Response::Quiet.params();
    match lang {
        Lang::En => format!(
            "* Fast: follows the curve at once · Balanced: rises up to {bu:.0} %/s, falls \
             {bd:.0} %/s, and only slows down after the temperature drops {bh:.0} °C · Quiet: \
             {qu:.0} %/s up, {qd:.0} %/s down, after a {qh:.0} °C drop"
        ),
        Lang::Pt => format!(
            "* Rápida: segue a curva na hora · Equilibrada: sobe até {bu:.0} %/s, desce \
             {bd:.0} %/s e só reduz depois que a temperatura cai {bh:.0} °C · Silenciosa: sobe \
             {qu:.0} %/s, desce {qd:.0} %/s, após queda de {qh:.0} °C"
        ),
    }
}

pub fn rpm(lang: Lang, rpm: Option<f32>) -> String {
    match rpm {
        Some(r) => format!("{r:.0} RPM"),
        None => pick(lang, "no RPM", "sem RPM"),
    }
}

pub fn no_rpm_fan_info(lang: Lang) -> String {
    pick(
        lang,
        "This output has PWM but no tachometer reading, so SETTControl can't confirm a fan is \
         attached. It stays read-only and the BIOS keeps controlling this output.",
        "Esta saída tem PWM, mas nenhuma leitura de rotação (RPM), então o SETTControl não \
         consegue confirmar que há um fan conectado. Ela fica só leitura e a BIOS continua \
         controlando esta saída.",
    )
}

pub fn fixed_fan_info(lang: Lang, min_rpm: f32, max_rpm: f32) -> String {
    match lang {
        Lang::En => format!(
            "This fan has no PWM control: it runs at the speed set by the BIOS or the power \
             supply ({min_rpm:.0}–{max_rpm:.0} RPM seen). SETTControl only shows its speed."
        ),
        Lang::Pt => format!(
            "Este fan não tem controle PWM: gira na velocidade definida pela BIOS ou pela \
             fonte ({min_rpm:.0}–{max_rpm:.0} RPM vistos). O SETTControl só mostra a velocidade."
        ),
    }
}

pub fn save_status(lang: Lang, dirty: bool, has_saved: bool, autostart: bool) -> String {
    match (dirty, has_saved, autostart) {
        (true, ..) => pick(
            lang,
            "Unsaved changes · nothing is applied until you save",
            "Alterações não salvas · nada é aplicado até salvar",
        ),
        (false, true, true) => pick(
            lang,
            "Saved · applied at every Windows start",
            "Salvo · aplicado a cada início do Windows",
        ),
        (false, true, false) => pick(lang, "Saved", "Salvo"),
        (false, false, _) => pick(
            lang,
            "Fans are controlled by the BIOS until you save",
            "Os fans ficam com a BIOS até você salvar",
        ),
    }
}

pub fn scan_text(lang: Lang, output: usize, outputs: usize, seconds_left: f32) -> String {
    let s = seconds_left.ceil();
    match lang {
        Lang::En => format!("Output {output} of {outputs} · {s:.0} s left"),
        Lang::Pt => format!("Saída {output} de {outputs} · faltam {s:.0} s"),
    }
}

pub fn report_result(lang: Lang, result: Result<std::path::PathBuf, String>) -> String {
    match (result, lang) {
        (Ok(p), Lang::En) => format!(
            "Report copied and saved to {}. Paste it into the issue that opened in your browser.",
            p.display()
        ),
        (Ok(p), Lang::Pt) => format!(
            "Relatório copiado e salvo em {}. Cole na issue que abriu no navegador.",
            p.display()
        ),
        (Err(e), Lang::En) => format!("Report failed: {e}"),
        (Err(e), Lang::Pt) => format!("Falha ao gerar o relatório: {e}"),
    }
}

pub fn not_elevated(lang: Lang) -> String {
    pick(
        lang,
        "Not running as administrator: fans can't be controlled",
        "Sem permissão de administrador: os fans não podem ser controlados",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn board_sensors_are_translated_and_others_kept() {
        assert_eq!(tr(Lang::Pt, "Board 2"), "Placa 2");
        assert_eq!(tr(Lang::En, "Board 2"), "Board 2");
        assert_eq!(tr(Lang::Pt, "CPU"), "CPU");
    }

    #[test]
    fn formatted_strings_follow_language() {
        assert_eq!(tray_status(Lang::Pt, 71.6), "mais quente 72 °C");
        assert_eq!(board_temps(Lang::En, &[72.0, 35.4]), "Board  72 · 35 °C");
        assert_eq!(board_temps(Lang::Pt, &[35.0]), "Placa  35 °C");
        assert_eq!(board_temps(Lang::En, &[]), "");
        assert_eq!(fan_subtitle(Lang::Pt, true, true, "CPU"), "Curva · CPU");
        assert_eq!(
            fan_subtitle(Lang::En, false, true, "CPU"),
            "No RPM · read only"
        );
        assert_eq!(
            fan_subtitle(Lang::Pt, false, false, "CPU"),
            "Sem PWM · só leitura"
        );
        assert_eq!(rpm(Lang::En, Some(2096.3)), "2096 RPM");
        assert_eq!(rpm(Lang::Pt, None), "sem RPM");
        assert_eq!(scan_text(Lang::Pt, 2, 4, 7.2), "Saída 2 de 4 · faltam 8 s");
    }

    #[test]
    fn response_note_shows_the_real_settings() {
        assert_eq!(
            response_note(Lang::Pt),
            "* Rápida: segue a curva na hora · Equilibrada: sobe até 20 %/s, desce 10 %/s e só \
             reduz depois que a temperatura cai 2 °C · Silenciosa: sobe 8 %/s, desce 4 %/s, \
             após queda de 4 °C"
        );
        assert!(response_note(Lang::En).contains("Balanced: rises up to 20 %/s, falls 10 %/s"));
    }

    #[test]
    fn codes_roundtrip() {
        for lang in [Lang::En, Lang::Pt] {
            assert_eq!(Lang::from_code(lang.code()), Some(lang));
        }
        assert_eq!(Lang::from_code("pt-BR"), Some(Lang::Pt));
        assert_eq!(Lang::from_code("fr"), None);
    }
}
