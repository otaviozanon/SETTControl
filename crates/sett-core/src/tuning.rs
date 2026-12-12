//! Per-fan post-processing of a curve's output. All values in percent.

#[derive(Debug, Clone, PartialEq)]
pub struct Tuning {
    pub offset: f32,
    /// Floor for any non-zero output.
    pub min: f32,
    /// Targets below this turn the fan off.
    pub stop: f32,
    /// Kick applied when spinning up a stopped fan.
    pub start: f32,
    /// Maximum increase per second; `f32::INFINITY` = instant.
    pub step_up: f32,
    /// Maximum decrease per second; `f32::INFINITY` = instant.
    pub step_down: f32,
    /// `(lo, hi)` ranges the fan must never settle in.
    pub avoid: Vec<(f32, f32)>,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            offset: 0.0,
            min: 0.0,
            stop: 0.0,
            start: 0.0,
            step_up: f32::INFINITY,
            step_down: f32::INFINITY,
            avoid: Vec::new(),
        }
    }
}

impl Tuning {
    /// Percent the fan should settle at for a given curve output.
    pub fn target(&self, curve: f32) -> f32 {
        let t = (curve + self.offset).clamp(0.0, 100.0);
        if t < self.stop {
            return 0.0;
        }
        self.escape_avoid(t.max(self.min), None)
    }

    /// Next output given the current output, the curve value and the seconds elapsed.
    pub fn next(&self, current: f32, curve: f32, dt: f32) -> f32 {
        let dt = dt.max(0.0);
        let target = self.target(curve);
        let out = if target == 0.0 {
            let v = ramp(current, 0.0, self.step_down * dt);
            if v < self.stop { 0.0 } else { v }
        } else if current <= 0.0 || current < self.stop {
            ramp(current, target, self.step_up * dt)
                .max(self.start)
                .max(self.stop)
        } else {
            let step = if target > current {
                self.step_up
            } else {
                self.step_down
            };
            ramp(current, target, step * dt)
        };
        let out = if out > 0.0 {
            self.escape_avoid(out, Some(target))
        } else {
            out
        };
        out.clamp(0.0, 100.0)
    }

    /// Moves `v` out of any avoid range: toward `toward` when given, else to the nearest edge.
    fn escape_avoid(&self, v: f32, toward: Option<f32>) -> f32 {
        for &(a, b) in &self.avoid {
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            if lo < v && v < hi {
                let up = match toward {
                    Some(t) => t > v,
                    None => hi - v <= v - lo,
                };
                return if up { hi } else { lo };
            }
        }
        v
    }
}

/// Moves `cur` toward `tgt` by at most `max_delta`. A NaN `max_delta` (∞ × 0) means instant.
fn ramp(cur: f32, tgt: f32, max_delta: f32) -> f32 {
    let diff = tgt - cur;
    if diff.abs() > max_delta {
        cur + max_delta.copysign(diff)
    } else {
        tgt
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::close;

    #[test]
    fn default_target_is_the_curve_value() {
        assert!(close(Tuning::default().target(42.0), 42.0));
    }

    #[test]
    fn offset_is_added_and_clamped() {
        let t = Tuning {
            offset: 10.0,
            ..Tuning::default()
        };
        assert!(close(t.target(50.0), 60.0));
        assert!(close(t.target(95.0), 100.0));
        let t = Tuning {
            offset: -10.0,
            ..Tuning::default()
        };
        assert!(close(t.target(5.0), 0.0));
    }

    #[test]
    fn below_stop_turns_the_fan_off() {
        let t = Tuning {
            stop: 20.0,
            ..Tuning::default()
        };
        assert!(close(t.target(15.0), 0.0));
        assert!(close(t.target(25.0), 25.0));
    }

    #[test]
    fn min_raises_low_targets() {
        let t = Tuning {
            min: 30.0,
            ..Tuning::default()
        };
        assert!(close(t.target(10.0), 30.0));
        assert!(close(t.target(50.0), 50.0));
    }

    #[test]
    fn target_inside_avoid_range_snaps_to_nearest_edge() {
        let t = Tuning {
            avoid: vec![(40.0, 50.0)],
            ..Tuning::default()
        };
        assert!(close(t.target(42.0), 40.0));
        assert!(close(t.target(48.0), 50.0));
        assert!(close(t.target(45.0), 50.0));
    }

    #[test]
    fn avoid_edges_are_allowed() {
        let t = Tuning {
            avoid: vec![(40.0, 50.0)],
            ..Tuning::default()
        };
        assert!(close(t.target(40.0), 40.0));
        assert!(close(t.target(50.0), 50.0));
    }

    #[test]
    fn reversed_avoid_range_works() {
        let t = Tuning {
            avoid: vec![(50.0, 40.0)],
            ..Tuning::default()
        };
        assert!(close(t.target(42.0), 40.0));
    }

    #[test]
    fn default_next_jumps_to_target() {
        assert!(close(Tuning::default().next(0.0, 70.0, 1.0), 70.0));
    }

    #[test]
    fn step_up_limits_rise_per_second() {
        let t = Tuning {
            step_up: 10.0,
            ..Tuning::default()
        };
        assert!(close(t.next(30.0, 70.0, 1.0), 40.0));
        assert!(close(t.next(30.0, 70.0, 0.5), 35.0));
    }

    #[test]
    fn step_down_limits_fall_per_second() {
        let t = Tuning {
            step_down: 5.0,
            ..Tuning::default()
        };
        assert!(close(t.next(70.0, 30.0, 2.0), 60.0));
    }

    #[test]
    fn stopped_fan_gets_start_kick_then_settles() {
        let t = Tuning {
            start: 40.0,
            stop: 20.0,
            ..Tuning::default()
        };
        assert!(close(t.next(0.0, 25.0, 1.0), 40.0));
        assert!(close(t.next(40.0, 25.0, 1.0), 25.0));
    }

    #[test]
    fn ramping_down_below_stop_turns_fan_off() {
        let t = Tuning {
            stop: 20.0,
            step_down: 10.0,
            ..Tuning::default()
        };
        assert!(close(t.next(25.0, 0.0, 1.0), 0.0));
    }

    #[test]
    fn ramp_jumps_across_avoid_range_toward_target() {
        let t = Tuning {
            step_up: 10.0,
            avoid: vec![(40.0, 60.0)],
            ..Tuning::default()
        };
        assert!(close(t.next(35.0, 80.0, 1.0), 60.0));
    }

    #[test]
    fn zero_dt_with_instant_steps_is_finite() {
        let out = Tuning::default().next(10.0, 50.0, 0.0);
        assert!(close(out, 50.0));
    }
}
