//! The fans found by the scanner plus the graphics card fans, in the user's order, with each
//! fan's name, curve and settings, persisted in `%APPDATA%\SETTControl\fans.ini`. Only the
//! saved list drives the hardware.

use std::{fs, path::PathBuf};

use sett_core::{Curve, Engine, FanControl, Found, Graph};

use crate::simple::{self, Response, Simple};

pub const DEFAULT_SENSOR: &str = "cpu";
pub const DEFAULT_POINTS: [(f32, f32); 4] =
    [(30.0, 25.0), (50.0, 40.0), (70.0, 70.0), (85.0, 100.0)];
const DEFAULT_SIMPLE: Simple = Simple {
    minimum: 20.0,
    allow_stop: false,
    response: Response::Balanced,
};

#[derive(Debug, Clone, PartialEq)]
pub struct FanConfig {
    /// `pwm2` for a controllable fan, `tach3` for a fan without PWM control, `gpufan1` for a
    /// graphics card fan.
    pub id: String,
    pub name: String,
    pub pwm: Option<usize>,
    pub tach: Option<usize>,
    /// Graphics card whose fan this is.
    pub gpu: Option<usize>,
    /// The graphics card fan can be driven (its driver accepted control); not persisted.
    pub gpu_control: bool,
    /// Kept out of the sidebar; still saved and rescanned.
    pub hidden: bool,
    pub min_rpm: f32,
    pub max_rpm: f32,
    pub sensor: String,
    pub points: Vec<(f32, f32)>,
    pub simple: Simple,
}

impl FanConfig {
    /// A PWM output only counts as a fan when a tachometer followed it: otherwise it may be an
    /// empty header and driving it does nothing, so it stays read-only.
    pub fn controllable(&self) -> bool {
        (self.pwm.is_some() && self.tach.is_some()) || self.gpu_control
    }

    fn blank(id: &str) -> Self {
        Self {
            id: id.to_owned(),
            name: id.to_owned(),
            pwm: None,
            tach: None,
            gpu: None,
            gpu_control: false,
            hidden: false,
            min_rpm: 0.0,
            max_rpm: 0.0,
            sensor: DEFAULT_SENSOR.into(),
            points: DEFAULT_POINTS.to_vec(),
            simple: DEFAULT_SIMPLE,
        }
    }
}

/// New fans are named "Fan 1", "Fan 2"... in scan order and go to the end; fans seen before
/// keep their name, curve, settings and place in the list. Graphics card fans are kept.
pub fn from_scan(found: &[Found], previous: &[FanConfig]) -> Vec<FanConfig> {
    let mut out: Vec<FanConfig> = found
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let id = match (f.pwm, f.tach) {
                (Some(p), _) => format!("pwm{}", p + 1),
                (None, t) => format!("tach{}", t.map_or(0, |t| t + 1)),
            };
            let mut fan = previous
                .iter()
                .find(|p| p.id == id)
                .cloned()
                .unwrap_or_else(|| FanConfig {
                    name: format!("Fan {}", i + 1),
                    ..FanConfig::blank(&id)
                });
            fan.pwm = f.pwm;
            fan.tach = f.tach;
            fan.min_rpm = f.min_rpm.round();
            fan.max_rpm = f.max_rpm.round();
            fan
        })
        .collect();
    out.extend(previous.iter().filter(|f| f.gpu.is_some()).cloned());
    out.sort_by_key(|f| {
        previous
            .iter()
            .position(|p| p.id == f.id)
            .unwrap_or(usize::MAX)
    });
    out
}

/// Adds a "Fan GPU" entry at the end, following that card's temperature, for every
/// `(graphics card, controllable)` in `gpus` that has none yet, updates `gpu_control` of the
/// existing ones, and drops entries of cards that are gone.
pub fn with_gpu_fans(mut fans: Vec<FanConfig>, gpus: &[(usize, bool)]) -> Vec<FanConfig> {
    fans.retain(|f| f.gpu.is_none_or(|g| gpus.iter().any(|&(i, _)| i == g)));
    for &(g, control) in gpus {
        let id = format!("gpufan{}", g + 1);
        match fans.iter_mut().find(|f| f.id == id) {
            Some(f) => f.gpu_control = control,
            None => {
                let name = if gpus.len() > 1 {
                    format!("Fan GPU {}", g + 1)
                } else {
                    "Fan GPU".into()
                };
                fans.push(FanConfig {
                    name,
                    gpu: Some(g),
                    gpu_control: control,
                    sensor: format!("gpu{}", g + 1),
                    ..FanConfig::blank(&id)
                });
            }
        }
    }
    fans
}

/// One engine control per controllable fan, keyed by fan id.
pub fn engine(fans: &[FanConfig]) -> Engine {
    Engine::new(
        fans.iter()
            .filter(|f| f.controllable())
            .filter_map(|f| {
                let graph = Graph::new(f.sensor.as_str(), f.points.clone()).ok()?;
                let (tuning, hysteresis) = simple::to_tuning(&f.simple);
                Some(FanControl::new(
                    f.id.as_str(),
                    Curve::Graph(graph.with_hysteresis(hysteresis)),
                    tuning,
                ))
            })
            .collect(),
    )
}

/// Indices of the fans shown in the sidebar, in their saved order.
pub fn visible_indices(fans: &[FanConfig], show_hidden: bool) -> Vec<usize> {
    fans.iter()
        .enumerate()
        .filter(|(_, f)| show_hidden || !f.hidden)
        .map(|(i, _)| i)
        .collect()
}

/// Moves `from` to visible position `to_pos`, keeping hidden fans in place relative to the
/// visible ones. Returns the fan's new index.
pub fn move_visible(
    fans: &mut Vec<FanConfig>,
    from: usize,
    to_pos: usize,
    show_hidden: bool,
) -> usize {
    let mut rest = visible_indices(fans, show_hidden);
    let Some(from_pos) = rest.iter().position(|&i| i == from) else {
        return from;
    };
    rest.remove(from_pos);
    let target = rest.get(to_pos).copied();
    let fan = fans.remove(from);
    let at = target.map_or(fans.len(), |t| t - usize::from(from < t));
    fans.insert(at, fan);
    at
}

fn index(v: &str) -> Option<usize> {
    v.parse::<usize>().ok()?.checked_sub(1)
}

pub fn parse(text: &str) -> Vec<FanConfig> {
    let mut out: Vec<FanConfig> = Vec::new();
    for line in text.lines().map(str::trim) {
        if line == "[fan]" {
            out.push(FanConfig::blank(""));
            continue;
        }
        let (Some(fan), Some((key, v))) = (out.last_mut(), line.split_once('=')) else {
            continue;
        };
        let v = v.trim();
        match key.trim() {
            "id" => fan.id = v.to_owned(),
            "name" => fan.name = v.to_owned(),
            "pwm" => fan.pwm = index(v),
            "tach" => fan.tach = index(v),
            "gpu" => fan.gpu = index(v),
            "hidden" => fan.hidden = v == "true",
            "rpm" => {
                let (lo, hi) = v.split_once('-').unwrap_or(("0", "0"));
                fan.min_rpm = lo.parse().unwrap_or(0.0);
                fan.max_rpm = hi.parse().unwrap_or(0.0);
            }
            "sensor" => fan.sensor = v.to_owned(),
            "points" => {
                fan.points = v
                    .split(',')
                    .filter_map(|p| {
                        let (t, pct) = p.split_once(':')?;
                        Some((t.trim().parse().ok()?, pct.trim().parse().ok()?))
                    })
                    .collect();
            }
            "minimum" => fan.simple.minimum = v.parse().unwrap_or(DEFAULT_SIMPLE.minimum),
            "allow_stop" => fan.simple.allow_stop = v == "true",
            "response" => fan.simple.response = Response::from_index(v.parse().unwrap_or(1)),
            _ => {}
        }
    }
    out.retain(|f| !f.id.is_empty());
    out
}

pub fn serialize(fans: &[FanConfig]) -> String {
    let n = |i: Option<usize>| i.map_or(String::new(), |i| (i + 1).to_string());
    fans.iter()
        .map(|f| {
            let points: Vec<String> = f.points.iter().map(|(t, p)| format!("{t}:{p}")).collect();
            format!(
                "[fan]\nid={}\nname={}\npwm={}\ntach={}\ngpu={}\nhidden={}\nrpm={}-{}\nsensor={}\n\
                 points={}\nminimum={}\nallow_stop={}\nresponse={}\n\n",
                f.id,
                f.name,
                n(f.pwm),
                n(f.tach),
                n(f.gpu),
                f.hidden,
                f.min_rpm,
                f.max_rpm,
                f.sensor,
                points.join(","),
                f.simple.minimum,
                f.simple.allow_stop,
                f.simple.response.index()
            )
        })
        .collect()
}

fn path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(base).join("SETTControl").join("fans.ini"))
}

pub fn load() -> Vec<FanConfig> {
    path()
        .and_then(|p| fs::read_to_string(p).ok())
        .map(|t| parse(&t))
        .unwrap_or_default()
}

pub fn save(fans: &[FanConfig]) -> std::io::Result<()> {
    let path = path().ok_or_else(|| std::io::Error::other("APPDATA not set"))?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, serialize(fans))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(pwm: Option<usize>, tach: Option<usize>) -> Found {
        Found {
            pwm,
            tach,
            min_rpm: 480.4,
            max_rpm: 2096.3,
        }
    }

    fn scanned() -> Vec<FanConfig> {
        from_scan(
            &[
                found(Some(1), Some(1)),
                found(Some(0), None),
                found(None, Some(2)),
            ],
            &[],
        )
    }

    #[test]
    fn scan_names_fans_in_order_and_marks_fixed_and_empty_outputs_read_only() {
        let fans = scanned();
        let summary: Vec<_> = fans
            .iter()
            .map(|f| (f.id.as_str(), f.name.as_str(), f.controllable()))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("pwm2", "Fan 1", true),
                ("pwm1", "Fan 2", false),
                ("tach3", "Fan 3", false),
            ]
        );
        assert_eq!((fans[0].min_rpm, fans[0].max_rpm), (480.0, 2096.0));
    }

    #[test]
    fn rescan_keeps_names_and_curves_of_known_fans() {
        let mut previous = scanned();
        previous[0].name = "CPU cooler".into();
        previous[0].points = vec![(40.0, 30.0), (80.0, 100.0)];
        let again = from_scan(&[found(Some(1), Some(1))], &previous);
        assert_eq!(again, vec![previous[0].clone()]);
    }

    #[test]
    fn rescan_keeps_the_user_order_and_gpu_fans() {
        let mut previous = with_gpu_fans(scanned(), &[(0, false)]);
        previous.swap(0, 3);
        let ids = |fans: &[FanConfig]| fans.iter().map(|f| f.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&previous), ["gpufan1", "pwm1", "tach3", "pwm2"]);
        let again = from_scan(
            &[
                found(Some(1), Some(1)),
                found(Some(3), Some(4)),
                found(Some(0), None),
            ],
            &previous,
        );
        assert_eq!(ids(&again), ["gpufan1", "pwm1", "pwm2", "pwm4"]);
    }

    #[test]
    fn gpu_fans_are_added_once_and_dropped_with_their_card() {
        let fans = with_gpu_fans(scanned(), &[(1, false)]);
        let gpu = fans.last().unwrap();
        assert_eq!(
            (
                gpu.id.as_str(),
                gpu.name.as_str(),
                gpu.gpu,
                gpu.sensor.as_str()
            ),
            ("gpufan2", "Fan GPU", Some(1), "gpu2")
        );
        assert!(!gpu.controllable());
        assert_eq!(with_gpu_fans(fans.clone(), &[(1, false)]), fans);
        assert_eq!(with_gpu_fans(fans, &[]), scanned());
    }

    #[test]
    fn controllable_gpu_fan_joins_the_engine_and_control_is_not_saved() {
        let fans = with_gpu_fans(scanned(), &[(0, true)]);
        assert!(fans[3].controllable());
        let ids: Vec<_> = engine(&fans)
            .controls()
            .iter()
            .map(|c| c.fan.0.clone())
            .collect();
        assert_eq!(ids, ["pwm2", "gpufan1"]);
        let loaded = parse(&serialize(&fans));
        assert!(!loaded[3].gpu_control);
        assert_eq!(with_gpu_fans(loaded, &[(0, true)]), fans);
    }

    #[test]
    fn save_format_roundtrips() {
        let mut fans = with_gpu_fans(scanned(), &[(0, false)]);
        fans[1].name = "Front = intake".into();
        fans[1].simple = Simple {
            minimum: 35.0,
            allow_stop: true,
            response: Response::Quiet,
        };
        fans[1].hidden = true;
        assert_eq!(parse(&serialize(&fans)), fans);
    }

    #[test]
    fn old_files_and_hidden_fans_parse() {
        assert!(!parse("[fan]\nid=pwm1\npwm=1\ntach=1\n")[0].hidden);
        assert!(parse("[fan]\nid=pwm1\nhidden=true\n")[0].hidden);
    }

    #[test]
    fn hidden_fans_leave_the_visible_list_and_can_be_moved_back() {
        let mut fans = scanned();
        fans[1].hidden = true;
        assert_eq!(visible_indices(&fans, false), [0, 2]);
        assert_eq!(visible_indices(&fans, true), [0, 1, 2]);
        assert_eq!(move_visible(&mut fans, 2, 0, false), 0);
        let ids: Vec<_> = fans.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids, ["tach3", "pwm2", "pwm1"]);
        assert!(fans[2].hidden);
    }

    #[test]
    fn engine_controls_only_fans_with_rpm_and_valid_curves() {
        let mut fans = scanned();
        fans[0].points.clear();
        let engine = engine(&fans);
        assert!(engine.controls().is_empty());
    }

    #[test]
    fn garbage_is_ignored() {
        assert!(parse("name=x\n[fan]\nname=no id\n").is_empty());
    }
}
