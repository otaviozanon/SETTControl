//! User settings persisted as `key=value` lines in `%APPDATA%\SETTControl\settings.ini`.

use std::{fs, path::PathBuf};

use crate::i18n::Lang;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    pub start_with_windows: bool,
    pub lang: Lang,
    /// A fan scan ran at least once, so the app stops offering it at startup.
    pub scanned: bool,
}

impl Settings {
    /// Missing or invalid values fall back to `false` and `default_lang`.
    pub fn parse(text: &str, default_lang: Lang) -> Self {
        let mut s = Settings {
            start_with_windows: false,
            lang: default_lang,
            scanned: false,
        };
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match (key.trim(), value.trim()) {
                ("language", v) => s.lang = Lang::from_code(v).unwrap_or(s.lang),
                ("start_with_windows", "true") => s.start_with_windows = true,
                ("start_with_windows", "false") => s.start_with_windows = false,
                ("scanned", v) => s.scanned = v == "true",
                _ => {}
            }
        }
        s
    }

    pub fn serialize(&self) -> String {
        format!(
            "language={}\nstart_with_windows={}\nscanned={}\n",
            self.lang.code(),
            self.start_with_windows,
            self.scanned
        )
    }

    fn path() -> Option<PathBuf> {
        let base = std::env::var_os("APPDATA")?;
        Some(PathBuf::from(base).join("SETTControl").join("settings.ini"))
    }

    pub fn load() -> Self {
        let text = Self::path()
            .and_then(|p| fs::read_to_string(p).ok())
            .unwrap_or_default();
        Self::parse(&text, Lang::system())
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::path().ok_or_else(|| std::io::Error::other("APPDATA not set"))?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(path, self.serialize())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serialize_then_parse_roundtrips() {
        let s = Settings {
            start_with_windows: true,
            lang: Lang::Pt,
            scanned: true,
        };
        assert_eq!(Settings::parse(&s.serialize(), Lang::En), s);
    }

    #[test]
    fn empty_or_garbage_falls_back_to_defaults() {
        let d = Settings {
            start_with_windows: false,
            lang: Lang::Pt,
            scanned: false,
        };
        assert_eq!(Settings::parse("", Lang::Pt), d);
        assert_eq!(
            Settings::parse("nonsense\nlanguage=xx\nstart_with_windows=maybe", Lang::Pt),
            d
        );
    }

    #[test]
    fn unknown_keys_and_spaces_are_tolerated() {
        let s = Settings::parse(
            " language = en \nfoo=bar\nstart_with_windows=true",
            Lang::Pt,
        );
        assert_eq!(
            s,
            Settings {
                start_with_windows: true,
                lang: Lang::En,
                scanned: false,
            }
        );
    }
}
