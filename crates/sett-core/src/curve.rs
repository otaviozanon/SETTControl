//! Temperature to percent curves.

use crate::sensor::{Readings, SensorId};

#[derive(Debug, Clone, PartialEq)]
pub enum CurveError {
    NoPoints,
    NonFinite,
    DuplicateTemperature(f32),
}

/// Piecewise-linear curve over one sensor, with optional downward hysteresis.
#[derive(Debug, Clone)]
pub struct Graph {
    sensor: SensorId,
    points: Vec<(f32, f32)>,
    hysteresis: f32,
    held_temp: Option<f32>,
}

impl Graph {
    /// `points` are `(°C, %)` pairs in any order; percents are clamped to 0..=100.
    pub fn new(
        sensor: impl Into<SensorId>,
        mut points: Vec<(f32, f32)>,
    ) -> Result<Self, CurveError> {
        if points.is_empty() {
            return Err(CurveError::NoPoints);
        }
        if points.iter().any(|(t, p)| !t.is_finite() || !p.is_finite()) {
            return Err(CurveError::NonFinite);
        }
        points.sort_by(|a, b| a.0.total_cmp(&b.0));
        if let Some(w) = points.windows(2).find(|w| w[0].0 == w[1].0) {
            return Err(CurveError::DuplicateTemperature(w[0].0));
        }
        for p in &mut points {
            p.1 = p.1.clamp(0.0, 100.0);
        }
        Ok(Self {
            sensor: sensor.into(),
            points,
            hysteresis: 0.0,
            held_temp: None,
        })
    }

    /// The temperature must fall this many °C below the last applied value before the output drops.
    pub fn with_hysteresis(mut self, degrees: f32) -> Self {
        self.hysteresis = degrees.max(0.0);
        self
    }

    pub fn sensor(&self) -> &SensorId {
        &self.sensor
    }

    /// Sorted `(°C, %)` points.
    pub fn points(&self) -> &[(f32, f32)] {
        &self.points
    }

    pub fn hysteresis(&self) -> f32 {
        self.hysteresis
    }

    pub fn eval(&mut self, readings: &Readings) -> Option<f32> {
        let t = readings.get(&self.sensor)?;
        let held = match self.held_temp {
            Some(h) if t < h && t > h - self.hysteresis => h,
            _ => t,
        };
        self.held_temp = Some(held);
        Some(self.interpolate(held))
    }

    fn interpolate(&self, t: f32) -> f32 {
        let first = self.points[0];
        let last = self.points[self.points.len() - 1];
        if t <= first.0 {
            return first.1;
        }
        if t >= last.0 {
            return last.1;
        }
        let i = self.points.partition_point(|&(pt, _)| pt <= t);
        let (t0, p0) = self.points[i - 1];
        let (t1, p1) = self.points[i];
        p0 + (p1 - p0) * (t - t0) / (t1 - t0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MixOp {
    Max,
    Min,
    Avg,
}

#[derive(Debug, Clone)]
pub enum Curve {
    Flat(f32),
    Graph(Graph),
    Mix(MixOp, Vec<Curve>),
}

impl Curve {
    pub fn linear(
        sensor: impl Into<SensorId>,
        (t_min, p_min): (f32, f32),
        (t_max, p_max): (f32, f32),
    ) -> Result<Self, CurveError> {
        Graph::new(sensor, vec![(t_min, p_min), (t_max, p_max)]).map(Curve::Graph)
    }

    /// `None` when any sensor feeding this curve is unavailable.
    pub fn eval(&mut self, readings: &Readings) -> Option<f32> {
        match self {
            Curve::Flat(p) => Some((*p).clamp(0.0, 100.0)),
            Curve::Graph(g) => g.eval(readings),
            Curve::Mix(op, curves) => {
                if curves.is_empty() {
                    return None;
                }
                // Evaluate every child so each one's hysteresis state stays current.
                let values: Vec<Option<f32>> =
                    curves.iter_mut().map(|c| c.eval(readings)).collect();
                let values: Vec<f32> = values.into_iter().collect::<Option<_>>()?;
                Some(match op {
                    MixOp::Max => values.iter().copied().fold(f32::MIN, f32::max),
                    MixOp::Min => values.iter().copied().fold(f32::MAX, f32::min),
                    MixOp::Avg => values.iter().sum::<f32>() / values.len() as f32,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::close;

    fn at(t: f32) -> Readings {
        let mut r = Readings::new();
        r.set("cpu", t);
        r
    }

    /// 30 °C -> 20 %, 70 °C -> 100 %: 2 % per °C.
    fn ramp_graph() -> Graph {
        Graph::new("cpu", vec![(30.0, 20.0), (70.0, 100.0)]).unwrap()
    }

    #[test]
    fn interpolates_between_points() {
        assert!(close(ramp_graph().eval(&at(50.0)).unwrap(), 60.0));
    }

    #[test]
    fn clamps_to_end_points_outside_range() {
        let mut g = ramp_graph();
        assert!(close(g.eval(&at(10.0)).unwrap(), 20.0));
        assert!(close(g.eval(&at(90.0)).unwrap(), 100.0));
    }

    #[test]
    fn exact_point_returns_its_percent() {
        let mut g = Graph::new("cpu", vec![(30.0, 20.0), (50.0, 40.0), (70.0, 100.0)]).unwrap();
        assert!(close(g.eval(&at(50.0)).unwrap(), 40.0));
    }

    #[test]
    fn unsorted_points_are_sorted() {
        let mut g = Graph::new("cpu", vec![(70.0, 100.0), (30.0, 20.0)]).unwrap();
        assert!(close(g.eval(&at(50.0)).unwrap(), 60.0));
    }

    #[test]
    fn percent_is_clamped_to_0_100() {
        let mut g = Graph::new("cpu", vec![(30.0, -10.0), (70.0, 150.0)]).unwrap();
        assert!(close(g.eval(&at(10.0)).unwrap(), 0.0));
        assert!(close(g.eval(&at(90.0)).unwrap(), 100.0));
    }

    #[test]
    fn missing_sensor_is_none() {
        assert_eq!(ramp_graph().eval(&Readings::new()), None);
    }

    #[test]
    fn rejects_empty_points() {
        assert_eq!(Graph::new("cpu", vec![]).unwrap_err(), CurveError::NoPoints);
    }

    #[test]
    fn rejects_duplicate_temperature() {
        let err = Graph::new("cpu", vec![(30.0, 20.0), (30.0, 50.0)]).unwrap_err();
        assert_eq!(err, CurveError::DuplicateTemperature(30.0));
    }

    #[test]
    fn rejects_non_finite_point() {
        let err = Graph::new("cpu", vec![(f32::NAN, 20.0)]).unwrap_err();
        assert_eq!(err, CurveError::NonFinite);
    }

    #[test]
    fn hysteresis_holds_output_on_small_drop() {
        let mut g = ramp_graph().with_hysteresis(5.0);
        assert!(close(g.eval(&at(60.0)).unwrap(), 80.0));
        assert!(close(g.eval(&at(57.0)).unwrap(), 80.0));
    }

    #[test]
    fn hysteresis_releases_after_full_drop() {
        let mut g = ramp_graph().with_hysteresis(5.0);
        g.eval(&at(60.0));
        assert!(close(g.eval(&at(55.0)).unwrap(), 70.0));
    }

    #[test]
    fn hysteresis_never_delays_a_rise() {
        let mut g = ramp_graph().with_hysteresis(5.0);
        g.eval(&at(60.0));
        g.eval(&at(57.0));
        assert!(close(g.eval(&at(62.0)).unwrap(), 84.0));
    }

    #[test]
    fn hysteresis_is_measured_from_the_latest_peak() {
        let mut g = ramp_graph().with_hysteresis(5.0);
        g.eval(&at(60.0));
        assert!(close(g.eval(&at(65.0)).unwrap(), 90.0));
        assert!(close(g.eval(&at(61.0)).unwrap(), 90.0));
        assert!(close(g.eval(&at(60.0)).unwrap(), 80.0));
    }

    #[test]
    fn flat_is_clamped() {
        assert_eq!(Curve::Flat(150.0).eval(&Readings::new()), Some(100.0));
        assert_eq!(Curve::Flat(-5.0).eval(&Readings::new()), Some(0.0));
    }

    #[test]
    fn linear_interpolates_between_its_two_points() {
        let mut c = Curve::linear("cpu", (40.0, 30.0), (80.0, 90.0)).unwrap();
        assert!(close(c.eval(&at(60.0)).unwrap(), 60.0));
    }

    #[test]
    fn mix_combines_children() {
        let mk = |op| Curve::Mix(op, vec![Curve::Flat(30.0), Curve::Flat(60.0)]);
        assert_eq!(mk(MixOp::Max).eval(&Readings::new()), Some(60.0));
        assert_eq!(mk(MixOp::Min).eval(&Readings::new()), Some(30.0));
        assert_eq!(mk(MixOp::Avg).eval(&Readings::new()), Some(45.0));
    }

    #[test]
    fn mix_with_a_missing_sensor_is_none() {
        let mut c = Curve::Mix(
            MixOp::Max,
            vec![Curve::Flat(30.0), Curve::Graph(ramp_graph())],
        );
        assert_eq!(c.eval(&Readings::new()), None);
    }

    #[test]
    fn empty_mix_is_none() {
        assert_eq!(Curve::Mix(MixOp::Avg, vec![]).eval(&Readings::new()), None);
    }

    #[test]
    fn accessors_expose_sorted_points_and_settings() {
        let g = Graph::new("cpu", vec![(70.0, 100.0), (30.0, 20.0)])
            .unwrap()
            .with_hysteresis(4.0);
        assert_eq!(g.sensor(), &SensorId::from("cpu"));
        assert_eq!(g.points(), &[(30.0, 20.0), (70.0, 100.0)]);
        assert_eq!(g.hysteresis(), 4.0);
    }
}
