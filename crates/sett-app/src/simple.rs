//! The three user-facing fan settings, mapped onto the engine's `Tuning` and the curve's
//! hysteresis.

use sett_core::Tuning;

/// Extra percent above `minimum` used to spin a stopped fan back up.
const START_KICK: f32 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Response {
    Fast,
    Balanced,
    Quiet,
}

impl Response {
    /// `(step_up %/s, step_down %/s, hysteresis °C)`.
    pub(crate) fn params(self) -> (f32, f32, f32) {
        match self {
            Response::Fast => (f32::INFINITY, f32::INFINITY, 0.0),
            Response::Balanced => (20.0, 10.0, 2.0),
            Response::Quiet => (8.0, 4.0, 4.0),
        }
    }

    pub fn index(self) -> i32 {
        match self {
            Response::Fast => 0,
            Response::Balanced => 1,
            Response::Quiet => 2,
        }
    }

    pub fn from_index(i: i32) -> Self {
        match i {
            0 => Response::Fast,
            2 => Response::Quiet,
            _ => Response::Balanced,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Simple {
    /// Lowest running speed in percent.
    pub minimum: f32,
    /// Below `minimum` the fan turns off (0 RPM) instead of holding `minimum`.
    pub allow_stop: bool,
    pub response: Response,
}

/// Engine tuning plus the curve hysteresis for these settings.
pub fn to_tuning(s: &Simple) -> (Tuning, f32) {
    let (step_up, step_down, hysteresis) = s.response.params();
    let minimum = s.minimum.clamp(0.0, 100.0).round();
    let tuning = if s.allow_stop {
        Tuning {
            stop: minimum,
            start: (minimum + START_KICK).min(100.0),
            step_up,
            step_down,
            ..Tuning::default()
        }
    } else {
        Tuning {
            min: minimum,
            step_up,
            step_down,
            ..Tuning::default()
        }
    };
    (tuning, hysteresis)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimum_without_stop_is_a_floor() {
        let (t, _) = to_tuning(&Simple {
            minimum: 30.0,
            allow_stop: false,
            response: Response::Fast,
        });
        assert_eq!((t.min, t.stop, t.start), (30.0, 0.0, 0.0));
    }

    #[test]
    fn allow_stop_turns_fan_off_below_minimum_and_kicks_it_back() {
        let (t, _) = to_tuning(&Simple {
            minimum: 30.0,
            allow_stop: true,
            response: Response::Fast,
        });
        assert_eq!((t.min, t.stop, t.start), (0.0, 30.0, 40.0));
    }

    #[test]
    fn responses_map_to_rate_limits_and_hysteresis() {
        let s = |response| {
            to_tuning(&Simple {
                minimum: 0.0,
                allow_stop: false,
                response,
            })
        };
        let (fast, fast_h) = s(Response::Fast);
        assert!(fast.step_up.is_infinite() && fast.step_down.is_infinite());
        assert_eq!(fast_h, 0.0);
        let (quiet, quiet_h) = s(Response::Quiet);
        assert!(quiet.step_down < quiet.step_up);
        assert!(quiet_h > s(Response::Balanced).1);
    }

    #[test]
    fn response_index_roundtrips() {
        for r in [Response::Fast, Response::Balanced, Response::Quiet] {
            assert_eq!(Response::from_index(r.index()), r);
        }
        assert_eq!(Response::from_index(99), Response::Balanced);
    }
}
