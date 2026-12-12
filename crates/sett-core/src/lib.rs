//! SETTControl fan curve engine. Pure logic: no hardware, no I/O.

pub mod curve;
pub mod engine;
pub mod scan;
pub mod sensor;
pub mod tuning;

pub use curve::{Curve, CurveError, Graph, MixOp};
pub use engine::{Engine, FanControl, FanId};
pub use scan::{Found, Scan};
pub use sensor::{Readings, SensorId};
pub use tuning::Tuning;

#[cfg(test)]
pub(crate) fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}
