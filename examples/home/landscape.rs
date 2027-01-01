//! Offline stand-in for a host image decoder. Generate only on a cache miss.
//! A small sun, layered ridges and a reflection use the selected title's palette.
use super::art::COVERS;

pub(super) const WIDTH: u32 = 256;
pub(super) const HEIGHT: u32 = 144;

fn blend(a: u32, b: u32, t: u32) -> u32 {
    let pair = |mask| (((a & mask) * (256 - t) + (b & mask) * t) >> 8) & mask;
    pair(0xff00ff) | pair(0x00ff00)
}

pub(super) fn pixels(id: usize, revision: u64) -> Vec<u8> {
    let seed = (id as u32)
        .wrapping_mul(2654435761)
        .wrapping_add((revision as u32).wrapping_mul(2246822519));
    let (_, _, base, sky, light) = COVERS[id % COVERS.len()];
    let dark = blend(base, 0x02071c, 183);
    let mist = blend(sky, light, 155);
    let sun = blend(light, 0xfff9ea, 153);
    let x0 = (62 + seed % 132) as i32;
    let y0 = (43 + seed / 57 % 22) as i32;
    let radius = (20 + seed / 83 % 13) as i32;
    let mut ridges = [[0_i32; WIDTH as usize]; 3];
    for (layer, row) in ridges.iter_mut().enumerate() {
        let phase = (seed >> (layer * 7)) as u8 as f32 * 0.049;
        for (x, y) in row.iter_mut().enumerate() {
            let f = x as f32 * 0.034 + phase;
            // Keep eight fractional bits for the silhouette's edge coverage.
            *y = ((71.
                + 13. * layer as f32
                + 11. * f.sin()
                + 6. * (2.43 * f).cos()
                + 2. * (6.6 * f).sin()
                + 0.9 * (20.2 * f).cos())
                * 256.) as i32;
        }
    }
    let mut pixels = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
    for y in 0..HEIGHT as i32 {
        let sky_color = if y < 50 {
            blend(dark, sky, 60 + y as u32 * 3)
        } else {
            blend(blend(dark, sky, 210), mist, ((y - 50) as u32 * 6).min(256))
        };
        for x in 0..WIDTH as i32 {
            let d2 = (x - x0).pow(2) + (y - y0).pow(2);
            let noise = ((y as u32 * 457 + x as u32 * 1789) ^ seed).wrapping_mul(0x9e3779b9);
            let mut color = if noise.is_multiple_of(347) && y < 50 {
                blend(sky_color, sun, 155)
            } else {
                blend(sky_color, light, (4400 - d2).max(0) as u32 / 31)
            };
            // Near the rim, signed distance is approximately (r² - d²) / 2r.
            let rim = radius * radius - d2;
            if rim > -radius {
                let disc = blend(sun, light, (y - y0 + radius) as u32 * 3);
                color = if rim >= radius {
                    disc
                } else {
                    blend(color, disc, (128 + rim * 128 / radius) as u32)
                };
            }
            for (layer, shade) in [blend(base, sky, 154), base, dark].into_iter().enumerate() {
                let depth = (y << 8) - ridges[layer][x as usize];
                if depth >= 0 {
                    color = blend(shade, mist, (depth as u32 >> 7).min(70));
                } else if depth > -256 {
                    color = blend(color, shade, (depth + 256) as u32);
                }
            }
            if y > 102 {
                let width = (y - 100) / 2 + 5;
                let strip = (x - x0 + (noise % 13) as i32 - 6).abs();
                let lake = blend(sky, dark, 107 + (y - 103) as u32 * 3);
                color = if strip < width {
                    blend(
                        lake,
                        sun,
                        ((width - strip) * (185 - (y - 102) * 3) / width) as u32,
                    )
                } else {
                    lake
                };
            }
            let [_, r, g, b] = color.to_be_bytes();
            pixels.extend_from_slice(&[r, g, b, 255]);
        }
    }
    pixels
}
