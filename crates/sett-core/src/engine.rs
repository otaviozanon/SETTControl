//! Drives every fan control one tick at a time.

use crate::{curve::Curve, sensor::Readings, tuning::Tuning};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FanId(pub String);

impl From<&str> for FanId {
    fn from(s: &str) -> Self {
        FanId(s.to_owned())
    }
}

#[derive(Debug, Clone)]
pub struct FanControl {
    pub fan: FanId,
    pub curve: Curve,
    pub tuning: Tuning,
    output: f32,
}

impl FanControl {
    pub fn new(fan: impl Into<FanId>, curve: Curve, tuning: Tuning) -> Self {
        Self {
            fan: fan.into(),
            curve,
            tuning,
            output: 0.0,
        }
    }

    pub fn output(&self) -> f32 {
        self.output
    }

    /// Seeds the ramp, e.g. with the fan's real speed at startup.
    pub fn set_output(&mut self, pct: f32) {
        self.output = pct.clamp(0.0, 100.0);
    }
}

#[derive(Debug, Clone)]
pub struct Engine {
    controls: Vec<FanControl>,
    failsafe: f32,
}

impl Engine {
    pub const DEFAULT_FAILSAFE: f32 = 100.0;

    pub fn new(controls: Vec<FanControl>) -> Self {
        Self {
            controls,
            failsafe: Self::DEFAULT_FAILSAFE,
        }
    }

    pub fn with_failsafe(mut self, pct: f32) -> Self {
        self.failsafe = pct.clamp(0.0, 100.0);
        self
    }

    pub fn controls(&self) -> &[FanControl] {
        &self.controls
    }

    pub fn controls_mut(&mut self) -> &mut [FanControl] {
        &mut self.controls
    }

    /// Advances every control by `dt` seconds and returns the percent to write to each fan.
    /// A control whose curve can't be evaluated jumps straight to the failsafe value.
    pub fn tick(&mut self, readings: &Readings, dt: f32) -> Vec<(FanId, f32)> {
        let failsafe = self.failsafe;
        self.controls
            .iter_mut()
            .map(|c| {
                c.output = match c.curve.eval(readings).filter(|v| v.is_finite()) {
                    Some(v) => c.tuning.next(c.output, v, dt),
                    None => failsafe,
                };
                (c.fan.clone(), c.output)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::close;
    use crate::curve::Graph;

    fn flat(fan: &str, pct: f32) -> FanControl {
        FanControl::new(fan, Curve::Flat(pct), Tuning::default())
    }

    /// Constant 40 % while the "cpu" sensor exists.
    fn cpu_curve() -> Curve {
        Curve::Graph(Graph::new("cpu", vec![(0.0, 40.0), (100.0, 40.0)]).unwrap())
    }

    #[test]
    fn tick_returns_one_output_per_fan() {
        let mut e = Engine::new(vec![flat("a", 30.0), flat("b", 60.0)]);
        let out = e.tick(&Readings::new(), 1.0);
        assert_eq!(
            out,
            vec![(FanId::from("a"), 30.0), (FanId::from("b"), 60.0)]
        );
    }

    #[test]
    fn missing_sensor_drives_fan_to_failsafe() {
        let mut e = Engine::new(vec![FanControl::new("a", cpu_curve(), Tuning::default())]);
        assert_eq!(e.tick(&Readings::new(), 1.0)[0].1, 100.0);
    }

    #[test]
    fn failsafe_value_is_configurable() {
        let mut e = Engine::new(vec![FanControl::new("a", cpu_curve(), Tuning::default())])
            .with_failsafe(80.0);
        assert_eq!(e.tick(&Readings::new(), 1.0)[0].1, 80.0);
    }

    #[test]
    fn non_finite_curve_output_drives_fan_to_failsafe() {
        let mut e = Engine::new(vec![flat("a", f32::NAN)]);
        assert_eq!(e.tick(&Readings::new(), 1.0)[0].1, 100.0);
    }

    #[test]
    fn output_ramps_down_from_failsafe_after_sensor_recovers() {
        let tuning = Tuning {
            step_down: 10.0,
            ..Tuning::default()
        };
        let mut e = Engine::new(vec![FanControl::new("a", cpu_curve(), tuning)]);
        e.tick(&Readings::new(), 1.0);
        let mut r = Readings::new();
        r.set("cpu", 50.0);
        assert!(close(e.tick(&r, 1.0)[0].1, 90.0));
        assert!(close(e.tick(&r, 1.0)[0].1, 80.0));
    }

    #[test]
    fn seeded_output_is_the_ramp_starting_point() {
        let tuning = Tuning {
            step_up: 10.0,
            ..Tuning::default()
        };
        let mut e = Engine::new(vec![FanControl::new("a", Curve::Flat(50.0), tuning)]);
        e.controls_mut()[0].set_output(20.0);
        assert!(close(e.tick(&Readings::new(), 1.0)[0].1, 30.0));
        assert!(close(e.controls()[0].output(), 30.0));
    }
}
