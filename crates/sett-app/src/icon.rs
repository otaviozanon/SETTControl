//! Procedural app icon: a yellow fan on a rounded gray tile, drawn in code so no image
//! decoder or asset file is needed.

use std::f32::consts::TAU;

pub const BG: [u8; 3] = [0x3a, 0x3a, 0x3a];
pub const FAN: [u8; 3] = [0xff, 0xc8, 0x2e];

const BLADES: f32 = 5.0;
const SAMPLES: u32 = 4;

/// Colour at a point in tile units (0..1 on both axes), or `None` outside the rounded tile.
fn shade(x: f32, y: f32) -> Option<[u8; 3]> {
    let corner = 0.22;
    let qx = ((x - 0.5).abs() - (0.5 - corner)).max(0.0);
    let qy = ((y - 0.5).abs() - (0.5 - corner)).max(0.0);
    if qx * qx + qy * qy > corner * corner {
        return None;
    }
    let (dx, dy) = ((x - 0.5) * 2.0, (y - 0.5) * 2.0);
    let d = (dx * dx + dy * dy).sqrt();
    let yellow = if d <= 0.09 {
        false
    } else if d <= 0.22 {
        true
    } else if d < 0.78 {
        let phase = (dy.atan2(dx) + 1.6 * d) * BLADES / TAU;
        phase - phase.floor() < 0.42
    } else {
        (0.82..=0.94).contains(&d)
    };
    Some(if yellow { FAN } else { BG })
}

/// `size`×`size` RGBA8 pixels, 4×4 supersampled for smooth edges.
pub fn fan_icon_rgba(size: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    let n = (SAMPLES * SAMPLES) as f32;
    for py in 0..size {
        for px in 0..size {
            let (mut sum, mut hits) = ([0.0f32; 3], 0.0);
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let x = (px as f32 + (sx as f32 + 0.5) / SAMPLES as f32) / size as f32;
                    let y = (py as f32 + (sy as f32 + 0.5) / SAMPLES as f32) / size as f32;
                    if let Some(c) = shade(x, y) {
                        for (s, v) in sum.iter_mut().zip(c) {
                            *s += f32::from(v);
                        }
                        hits += 1.0;
                    }
                }
            }
            if hits == 0.0 {
                out.extend([0, 0, 0, 0]);
            } else {
                out.extend(sum.map(|s| (s / hits).round() as u8));
                out.push((hits / n * 255.0).round() as u8);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: u32 = 64;

    fn pixel(img: &[u8], x: u32, y: u32) -> [u8; 4] {
        let i = ((y * SIZE + x) * 4) as usize;
        [img[i], img[i + 1], img[i + 2], img[i + 3]]
    }

    #[test]
    fn buffer_is_rgba_of_requested_size() {
        assert_eq!(fan_icon_rgba(SIZE).len(), (SIZE * SIZE * 4) as usize);
    }

    #[test]
    fn corners_outside_rounded_tile_are_transparent() {
        assert_eq!(pixel(&fan_icon_rgba(SIZE), 0, 0)[3], 0);
    }

    #[test]
    fn hub_is_yellow_with_gray_centre() {
        let img = fan_icon_rgba(SIZE);
        assert_eq!(pixel(&img, 32, 32), [BG[0], BG[1], BG[2], 255]);
        assert_eq!(pixel(&img, 37, 32), [FAN[0], FAN[1], FAN[2], 255]);
    }

    #[test]
    fn outer_ring_is_yellow() {
        assert_eq!(
            pixel(&fan_icon_rgba(SIZE), 60, 32),
            [FAN[0], FAN[1], FAN[2], 255]
        );
    }
}
