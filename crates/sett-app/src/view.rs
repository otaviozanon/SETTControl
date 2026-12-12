//! Curve editor geometry: chart ratios to °C/% and point editing. Pure functions.

pub const TEMP_MIN: f32 = 20.0;
pub const TEMP_MAX: f32 = 100.0;

pub fn temp_to_x(temp: f32) -> f32 {
    ((temp - TEMP_MIN) / (TEMP_MAX - TEMP_MIN)).clamp(0.0, 1.0)
}

fn x_to_temp(x: f32) -> f32 {
    TEMP_MIN + x.clamp(0.0, 1.0) * (TEMP_MAX - TEMP_MIN)
}

/// Percent of sorted `points` at `temp`, linear between points and flat beyond the ends.
pub fn value_at(points: &[(f32, f32)], temp: f32) -> f32 {
    let (Some(&first), Some(&last)) = (points.first(), points.last()) else {
        return 0.0;
    };
    if temp <= first.0 {
        return first.1;
    }
    if temp >= last.0 {
        return last.1;
    }
    let i = points.partition_point(|&(t, _)| t <= temp);
    let ((t0, p0), (t1, p1)) = (points[i - 1], points[i]);
    p0 + (p1 - p0) * (temp - t0) / (t1 - t0)
}

/// Moves point `index` to chart ratios `(x, y)`, rounded to whole °C/% and kept at least
/// 1 °C away from its neighbours so the point order never changes while dragging.
pub fn move_point(points: &[(f32, f32)], index: usize, x: f32, y: f32) -> Vec<(f32, f32)> {
    let mut out = points.to_vec();
    if index >= out.len() {
        return out;
    }
    let lo = if index == 0 {
        TEMP_MIN
    } else {
        out[index - 1].0 + 1.0
    };
    let hi = if index + 1 == out.len() {
        TEMP_MAX
    } else {
        out[index + 1].0 - 1.0
    };
    let temp = if lo <= hi {
        x_to_temp(x).round().clamp(lo, hi)
    } else {
        out[index].0
    };
    out[index] = (temp, (y.clamp(0.0, 1.0) * 100.0).round());
    out
}

/// Inserts a point at chart ratios `(x, y)` in temperature order; ignored when that whole
/// °C already has a point.
pub fn add_point(points: &[(f32, f32)], x: f32, y: f32) -> Vec<(f32, f32)> {
    let mut out = points.to_vec();
    let temp = x_to_temp(x).round();
    if out.iter().any(|&(t, _)| t == temp) {
        return out;
    }
    let at = out.partition_point(|&(t, _)| t < temp);
    out.insert(at, (temp, (y.clamp(0.0, 1.0) * 100.0).round()));
    out
}

/// Removes point `index`, never going below two points.
pub fn remove_point(points: &[(f32, f32)], index: usize) -> Vec<(f32, f32)> {
    let mut out = points.to_vec();
    if out.len() > 2 && index < out.len() {
        out.remove(index);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temperature_maps_to_chart_ratio() {
        assert_eq!(temp_to_x(20.0), 0.0);
        assert_eq!(temp_to_x(60.0), 0.5);
        assert_eq!(temp_to_x(140.0), 1.0);
    }

    #[test]
    fn value_at_interpolates_and_is_flat_beyond_ends() {
        let points = [(30.0, 20.0), (70.0, 100.0)];
        assert_eq!(value_at(&points, 50.0), 60.0);
        assert_eq!(value_at(&points, 10.0), 20.0);
        assert_eq!(value_at(&points, 90.0), 100.0);
        assert_eq!(value_at(&[], 50.0), 0.0);
    }

    #[test]
    fn move_point_snaps_to_whole_units() {
        let pts = [(40.0, 25.0), (60.0, 50.0), (80.0, 90.0)];
        assert_eq!(
            move_point(&pts, 1, 0.52, 0.613),
            vec![(40.0, 25.0), (62.0, 61.0), (80.0, 90.0)]
        );
    }

    #[test]
    fn move_point_stays_between_neighbours() {
        let pts = [(40.0, 25.0), (60.0, 50.0), (80.0, 90.0)];
        assert_eq!(move_point(&pts, 1, 1.0, 0.5)[1], (79.0, 50.0));
        assert_eq!(move_point(&pts, 1, 0.0, 0.5)[1], (41.0, 50.0));
    }

    #[test]
    fn move_point_clamps_percent_and_ignores_bad_index() {
        let pts = [(40.0, 25.0)];
        assert_eq!(move_point(&pts, 0, 0.5, 1.7), vec![(60.0, 100.0)]);
        assert_eq!(move_point(&pts, 3, 0.5, 0.5), pts.to_vec());
    }

    #[test]
    fn add_point_inserts_in_temperature_order() {
        let pts = [(40.0, 25.0), (80.0, 90.0)];
        assert_eq!(
            add_point(&pts, 0.5, 0.6),
            vec![(40.0, 25.0), (60.0, 60.0), (80.0, 90.0)]
        );
    }

    #[test]
    fn add_point_on_existing_temperature_is_ignored() {
        let pts = [(40.0, 25.0), (80.0, 90.0)];
        assert_eq!(add_point(&pts, 0.25, 0.5), pts.to_vec());
    }

    #[test]
    fn remove_point_keeps_at_least_two() {
        let pts = [(40.0, 25.0), (60.0, 50.0), (80.0, 90.0)];
        assert_eq!(remove_point(&pts, 1), vec![(40.0, 25.0), (80.0, 90.0)]);
        assert_eq!(remove_point(&pts[..2], 0), pts[..2].to_vec());
        assert_eq!(remove_point(&pts, 9), pts.to_vec());
    }

    #[test]
    fn move_point_between_adjacent_neighbours_keeps_temperature() {
        let pts = [(40.0, 25.0), (41.0, 50.0), (42.0, 90.0)];
        assert_eq!(move_point(&pts, 1, 0.9, 0.3)[1], (41.0, 30.0));
    }
}
