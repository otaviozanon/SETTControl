//! Sensor identifiers and one tick's worth of readings.

use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SensorId(pub String);

impl From<&str> for SensorId {
    fn from(s: &str) -> Self {
        SensorId(s.to_owned())
    }
}

#[derive(Debug, Default, Clone)]
pub struct Readings(HashMap<SensorId, f32>);

impl Readings {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(&mut self, id: impl Into<SensorId>, value: f32) {
        self.0.insert(id.into(), value);
    }

    /// `None` when the sensor is missing or its value is not finite.
    pub fn get(&self, id: &SensorId) -> Option<f32> {
        self.0.get(id).copied().filter(|v| v.is_finite())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_sensor_is_none() {
        assert_eq!(Readings::new().get(&"cpu".into()), None);
    }

    #[test]
    fn stored_value_is_returned() {
        let mut r = Readings::new();
        r.set("cpu", 55.5);
        assert_eq!(r.get(&"cpu".into()), Some(55.5));
    }

    #[test]
    fn non_finite_value_is_treated_as_missing() {
        let mut r = Readings::new();
        r.set("cpu", f32::NAN);
        r.set("gpu", f32::INFINITY);
        assert_eq!(r.get(&"cpu".into()), None);
        assert_eq!(r.get(&"gpu".into()), None);
    }
}
