//! Fan discovery. Each PWM output in turn is held at 0 %, ramped to 100 % and held there,
//! `SWEEP` seconds in total, while every tachometer is watched. The tachometer that follows
//! the output belongs to it; tachometers that spin but follow no output are fans without
//! PWM control.
//!
//! Driven by the caller: every tick, write `percent()` to `channel()`, wait, then feed the
//! measured RPMs to `update`.

const HOLD_LOW: f32 = 3.0;
const RAMP: f32 = 5.0;
pub const SWEEP: f32 = 10.0;
/// A tachometer below this at 100 % is not a spinning fan.
const MIN_RPM: f32 = 200.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub pwm: Option<usize>,
    pub tach: Option<usize>,
    /// RPM at 0 % (or the lowest seen for fans without PWM).
    pub min_rpm: f32,
    pub max_rpm: f32,
}

#[derive(Debug, Clone)]
pub struct Scan {
    pwm_count: usize,
    channel: usize,
    t: f32,
    low: Vec<f32>,
    seen_min: Vec<f32>,
    seen_max: Vec<f32>,
    claimed: Vec<bool>,
    found: Vec<Found>,
}

fn rpm(rpms: &[Option<f32>], j: usize) -> f32 {
    rpms.get(j).copied().flatten().unwrap_or(0.0)
}

impl Scan {
    pub fn new(pwm_count: usize, tach_count: usize) -> Self {
        Self {
            pwm_count,
            channel: 0,
            t: 0.0,
            low: vec![0.0; tach_count],
            seen_min: vec![f32::MAX; tach_count],
            seen_max: vec![0.0; tach_count],
            claimed: vec![false; tach_count],
            found: Vec::new(),
        }
    }

    /// Output being swept; `None` once finished.
    pub fn channel(&self) -> Option<usize> {
        (self.channel < self.pwm_count).then_some(self.channel)
    }

    pub fn percent(&self) -> f32 {
        if self.t < HOLD_LOW {
            0.0
        } else {
            ((self.t - HOLD_LOW) / RAMP * 100.0).min(100.0)
        }
    }

    /// 0..=1 over the whole scan.
    pub fn progress(&self) -> f32 {
        if self.pwm_count == 0 {
            return 1.0;
        }
        ((self.channel as f32 + self.t / SWEEP) / self.pwm_count as f32).min(1.0)
    }

    pub fn seconds_left(&self) -> f32 {
        ((self.pwm_count - self.channel.min(self.pwm_count)) as f32 * SWEEP - self.t).max(0.0)
    }

    /// `rpms` were measured with `percent()` applied since the previous tick.
    /// Returns `true` when the current output just finished (release it to the BIOS).
    pub fn update(&mut self, dt: f32, rpms: &[Option<f32>]) -> bool {
        if self.channel().is_none() {
            return false;
        }
        for j in 0..self.low.len() {
            let r = rpm(rpms, j);
            self.seen_max[j] = self.seen_max[j].max(r);
            self.seen_min[j] = self.seen_min[j].min(r);
        }
        let was_low = self.t < HOLD_LOW;
        self.t += dt.max(0.0);
        if was_low && self.t >= HOLD_LOW {
            self.low = (0..self.low.len()).map(|j| rpm(rpms, j)).collect();
        }
        if self.t < SWEEP {
            return false;
        }
        self.finish_channel(rpms);
        true
    }

    fn finish_channel(&mut self, rpms: &[Option<f32>]) {
        let best = (0..self.low.len())
            .filter(|&j| !self.claimed[j])
            .map(|j| (j, rpm(rpms, j), rpm(rpms, j) - self.low[j]))
            .filter(|&(_, high, delta)| high >= MIN_RPM && delta >= (0.2 * high).max(150.0))
            .max_by(|a, b| a.2.total_cmp(&b.2));
        self.found.push(match best {
            Some((j, high, _)) => {
                self.claimed[j] = true;
                Found {
                    pwm: Some(self.channel),
                    tach: Some(j),
                    min_rpm: self.low[j],
                    max_rpm: high,
                }
            }
            None => Found {
                pwm: Some(self.channel),
                tach: None,
                min_rpm: 0.0,
                max_rpm: 0.0,
            },
        });
        self.channel += 1;
        self.t = 0.0;
    }

    /// Outputs in order, then unclaimed spinning tachometers. Complete once `channel()` is
    /// `None`.
    pub fn result(&self) -> Vec<Found> {
        let mut out = self.found.clone();
        for j in 0..self.low.len() {
            if !self.claimed[j] && self.seen_max[j] >= MIN_RPM {
                out.push(Found {
                    pwm: None,
                    tach: Some(j),
                    min_rpm: self.seen_min[j],
                    max_rpm: self.seen_max[j],
                });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Output 0 drives nothing, output 1 drives tach 1, output 2 drives tach 3, tach 0 is a
    /// fixed-speed fan, tach 2 is an empty header. Released outputs sit at 50 %.
    fn rig(pwm: &[f32; 3]) -> Vec<Option<f32>> {
        let fan = |p: f32| 500.0 + 16.0 * p;
        vec![
            Some(1200.0),
            Some(fan(pwm[1])),
            Some(0.0),
            Some(fan(pwm[2])),
        ]
    }

    fn run(scan: &mut Scan) {
        let mut pwm = [50.0; 3];
        while let Some(ch) = scan.channel() {
            pwm[ch] = scan.percent();
            if scan.update(0.5, &rig(&pwm)) {
                pwm[ch] = 50.0;
            }
        }
    }

    #[test]
    fn pairs_outputs_with_their_tachometers_and_finds_fixed_fans() {
        let mut scan = Scan::new(3, 4);
        run(&mut scan);
        let found = scan.result();
        let pairs: Vec<_> = found.iter().map(|f| (f.pwm, f.tach)).collect();
        assert_eq!(
            pairs,
            vec![
                (Some(0), None),
                (Some(1), Some(1)),
                (Some(2), Some(3)),
                (None, Some(0)),
            ]
        );
        assert_eq!((found[1].min_rpm, found[1].max_rpm), (500.0, 2100.0));
        assert_eq!(found[3].max_rpm, 1200.0);
    }

    #[test]
    fn each_output_takes_sweep_seconds_from_zero_to_full() {
        let mut scan = Scan::new(2, 1);
        assert_eq!((scan.percent(), scan.seconds_left()), (0.0, 2.0 * SWEEP));
        let mut ticks = 0;
        while scan.channel() == Some(0) {
            scan.update(0.5, &[Some(1000.0)]);
            ticks += 1;
        }
        assert_eq!(ticks, (SWEEP / 0.5) as usize);
        assert!((scan.progress() - 0.5).abs() < 1e-6);
        scan.t = HOLD_LOW + RAMP / 2.0;
        assert_eq!(scan.percent(), 50.0);
    }

    #[test]
    fn board_without_outputs_finishes_immediately() {
        let scan = Scan::new(0, 0);
        assert_eq!((scan.channel(), scan.progress()), (None, 1.0));
        assert!(scan.result().is_empty());
    }
}
