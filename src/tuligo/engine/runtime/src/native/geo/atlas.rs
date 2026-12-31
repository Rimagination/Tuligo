//! Shared PBR facade sheets for the Midtown kit. Coordinates are in source pixels,
//! from the upper left. The same UV grid drives flat bays and recessed glazing.
use super::*;
use image::{ImageOutputFormat, Rgb, RgbImage};
use std::{io::Cursor, sync::Arc};

pub(super) const FILES: [&str; 3] = ["masonry.jpg", "towers.jpg", "lobby.jpg"];
pub(super) type Library = Arc<Atlas>;
pub(super) struct Atlas {
    pub digest: String,
    sheets: Vec<Vec<Vec<u8>>>,
    pub detailed: bool,
}

struct Panel {
    source: usize,
    bounds: [u32; 4],
    cells: [u32; 2],
    // Glass inside one bay, left, top, right, bottom.
    glass: [f64; 4],
}
const PANELS: [Panel; 7] = [
    Panel {
        source: 0,
        bounds: [17, 3, 625, 625],
        cells: [4, 3],
        glass: [0.27, 0.25, 0.79, 0.92],
    },
    Panel {
        source: 1,
        bounds: [16, 9, 621, 624],
        cells: [4, 3],
        glass: [0.16, 0.26, 0.86, 0.89],
    },
    Panel {
        source: 0,
        bounds: [654, 3, 1247, 616],
        cells: [4, 3],
        glass: [0.17, 0.21, 0.86, 0.89],
    },
    Panel {
        source: 0,
        bounds: [19, 630, 625, 1250],
        cells: [4, 3],
        glass: [0.215, 0.25, 0.81, 0.93],
    },
    Panel {
        source: 1,
        bounds: [3, 628, 625, 1213],
        cells: [8, 3],
        glass: [0.035, 0.22, 0.965, 0.96],
    },
    Panel {
        source: 1,
        bounds: [632, 628, 1251, 1213],
        cells: [8, 3],
        glass: [0.10, 0.24, 0.90, 0.96],
    },
    Panel {
        source: 2,
        bounds: [0, 0, 1254, 1254],
        cells: [5, 4],
        glass: [0.04, 0.14, 0.96, 0.92],
    },
];

pub(super) fn coords(mat: usize, seed: u64, w: f64, h: f64) -> [P; 4] {
    let [nx, ny] = PANELS[mat - 16].cells;
    let x = if mat == 22 {
        2. - (w * 0.5).floor()
    } else {
        ((seed >> 8) % nx as u64) as f64
    };
    let y = ((seed >> 24) % ny as u64) as f64;
    let uv = |u, v| P::new(u / nx as f64, v / ny as f64);
    [uv(x, y + h), uv(x + w, y + h), uv(x + w, y), uv(x, y)]
}

pub(super) fn opening(mat: usize) -> [f64; 4] {
    let [l, t, r, b] = PANELS[mat - 16].glass;
    [l - 0.025, 1. - b - 0.02, r + 0.025, 1. - t + 0.025]
}

pub(super) fn pane(mat: usize, origin: P, door: bool) -> [P; 4] {
    let panel = &PANELS[mat - 16];
    let grid = P::new(panel.cells[0] as f64, panel.cells[1] as f64);
    let cell = (origin * grid).round();
    let [left, top, right, bottom] = if mat == 22 {
        // Always use a door for the centre and never repeat it on display windows.
        let row = cell.y.rem_euclid(4.) as usize;
        let (top, bottom) = [(0.1, 0.9), (0.3, 0.82), (0.065, 0.94), (0.19, 0.80)][row];
        let (l, r) = if door {
            (0.418, 0.582)
        } else {
            [
                (0.08, 0.226),
                (0.226, 0.368),
                (0.629, 0.771),
                (0.771, 0.914),
            ][((cell.x as i32) - i32::from(cell.x > 2.)).rem_euclid(4) as usize]
        };
        [l, (cell.y + top) / 4., r, (cell.y + bottom) / 4.]
    } else {
        let [l, t, r, b] = panel.glass;
        let a = (cell + P::new(l + 0.055, t + 0.055)) / grid;
        let b = (cell + P::new(r - 0.055, b - 0.055)) / grid;
        [a.x, a.y, b.x, b.y]
    };
    [
        P::new(left, bottom),
        P::new(right, bottom),
        P::new(right, top),
        P::new(left, top),
    ]
}

pub(super) fn interior(mat: usize, pos: V, origin: P) -> P {
    let seed = pos.to_array().iter().fold(2166136261u32, |h, v| {
        (h ^ ((v * 4.).round() as i32 as u32)).wrapping_mul(16777619)
    });
    let [nx, ny] = PANELS[mat - 16].cells;
    origin
        + P::new(
            f64::from((seed >> 7) % nx) / f64::from(nx),
            f64::from((seed >> 21) % ny) / f64::from(ny),
        )
}

impl Panel {
    // Keep all three maps registered with the existing modular bay layout.
    // The normals represent shallow surface relief, never a second window frame.
    fn finish(&self, rgb: &mut RgbImage, lib: &street::Library) -> Result<Vec<Vec<u8>>> {
        let [nx, ny] = self.cells;
        let (w, h) = rgb.dimensions();
        let [l, t, r, b] = self.glass.map(|v| v as f32);
        let curtain = nx == 8;
        let lobby = self.source == 2;
        let cell = |x: u32, y: u32, width: u32, height: u32| {
            let u = (x as f32 + 0.5) * nx as f32 / width as f32;
            let v = (y as f32 + 0.5) * ny as f32 / height as f32;
            let id = u as u32 + nx * (v as u32);
            let k = ((id + 1).wrapping_mul(2654435761) >> 24) as f32 / 255.;
            let (u, v) = (u.fract(), v.fract());
            let glass = if lobby {
                (0.07..0.94).contains(&v)
            } else {
                (l..r).contains(&u) && (t..b).contains(&v)
            };
            (u, v, k, glass)
        };
        let src = &lib.concrete;
        let mean = src.as_raw().iter().map(|&v| v as u32).sum::<u32>() as f32 / (1024. * 1024.);
        let grain =
            |x: u32, y: u32| (src.get_pixel(x % 1024, y % 1024)[0] as f32 - mean).clamp(-65., 65.);
        for (x, y, p) in rgb.enumerate_pixels_mut() {
            let (u, v, k, glass) = cell(x, y, w, h);
            if glass {
                // Preserve the existing lobby artwork and interior shadows.
                let gain = if lobby {
                    0.93 + k * 0.09
                } else {
                    0.76 + k * 0.32
                };
                let cool = if lobby { 0. } else { (1. - v) * 0.08 };
                for (c, tint) in p.0.iter_mut().zip([1. - cool, 1., 1. + cool]) {
                    *c = (*c as f32 * gain * tint).min(255.) as u8
                }
            } else if !curtain && !lobby {
                let bleed = ((v - b).max(0.) * 8.).min(1.);
                let ends = ((u - l).abs().min((u - r).abs()) * 12.).min(1.);
                let runoff = bleed * (1. - ends) * (15. + 0.40 * grain(x * 3, y / 9));
                let delta = 0.40 * grain(x * 2, y * 2) + 0.2 * grain(x * 4, y / 7) - runoff;
                for c in &mut p.0 {
                    *c = (*c as f32 * 0.924 + delta).clamp(0., 255.) as u8
                }
            }
        }
        let (mw, mh) = (nx * 64, ny * 64);
        let mut mr = RgbImage::new(mw, mh);
        let mut normal = RgbImage::new(mw, mh);
        for (x, y, p) in mr.enumerate_pixels_mut() {
            let (u, v, k, glass) = cell(x, y, mw, mh);
            let (m, n) = if glass {
                // Small bow, smoother centre, slightly hazier edges.
                let (a, b) = (u * 2. - 1., v * 2. - 1.);
                let bow = 0.012 + 0.013 * k;
                let rim = a.abs().max(b.abs()).powi(6);
                let rough = (27. + k * 18. + 28. * rim) as u8;
                let metal = if lobby {
                    58
                } else if curtain {
                    103
                } else {
                    76
                };
                (Rgb([255, rough, metal]), street::normal(a * bow, b * bow))
            } else if curtain || lobby {
                (Rgb([255, 108, 140]), Rgb([128, 128, 255]))
            } else {
                let (a, b) = (x * 4, y * 4);
                let rough = (200. - grain(a, b) * 0.62).clamp(132., 245.) as u8;
                (
                    Rgb([255, rough / 6 * 6, 0]),
                    street::normal(
                        (grain(a + 2, b) - grain(a, b)) * 0.0024,
                        (grain(a, b + 2) - grain(a, b)) * 0.0024,
                    ),
                )
            };
            *p = m;
            normal.put_pixel(x, y, n);
        }
        Ok(vec![
            encode(rgb, ImageOutputFormat::Jpeg(92))?,
            encode(&mr, ImageOutputFormat::Png)?,
            encode(&normal, ImageOutputFormat::Jpeg(94))?,
        ])
    }
}

pub(super) fn encode(im: &RgbImage, format: ImageOutputFormat) -> Result<Vec<u8>> {
    let mut buf = Cursor::new(Vec::new());
    im.write_to(&mut buf, format).map_err(error)?;
    Ok(buf.into_inner())
}
impl Atlas {
    pub fn load(dir: &Path, street: Option<&street::Library>) -> Result<Library> {
        let mut hash = Sha256::new();
        let mut images = Vec::new();
        for name in FILES {
            let path = dir.join(name);
            let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            hash.update(Sha256::digest(&bytes));
            let format = image::ImageFormat::Jpeg;
            let reader = image::io::Reader::with_format(Cursor::new(&bytes), format);
            if reader.into_dimensions().map_err(error)? != (1254, 1254) {
                return Err(format!("Expected 1254x1254 JPEG for {name}"));
            }
            images.push(
                image::load_from_memory_with_format(&bytes, format)
                    .map_err(error)?
                    .into_rgb8(),
            );
        }
        let sheets = PANELS
            .par_iter()
            .map(|p| {
                let [l, t, r, b] = p.bounds;
                let mut rgb =
                    image::imageops::crop_imm(&images[p.source], l, t, r - l, b - t).to_image();
                if let Some(lib) = street {
                    return p.finish(&mut rgb, lib);
                }
                // Standard glTF G=roughness, B=metallic. A mild reflective tint on
                // opaque glass approximates a view into an unmodelled interior.
                let [nx, ny] = p.cells;
                let [x0, y0, x1, y1] = p.glass;
                let mr = RgbImage::from_fn(64 * nx, 64 * ny, |x, y| {
                    let u = (f64::from(x % 64) + 0.5) / 64.;
                    let v = (f64::from(y % 64) + 0.5) / 64.;
                    if (p.source == 2 && (0.07..0.94).contains(&v))
                        || (x0..x1).contains(&u) && (y0..y1).contains(&v)
                    {
                        Rgb([255, 52, 49])
                    } else if nx == 8 {
                        Rgb([255, 102, 140])
                    } else {
                        Rgb([255, 202, 0])
                    }
                });
                Ok(vec![
                    encode(&rgb, ImageOutputFormat::Jpeg(92))?,
                    encode(&mr, ImageOutputFormat::Png)?,
                ])
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Arc::new(Self {
            digest: format!("{:x}", hash.finalize()),
            detailed: street.is_some(),
            sheets,
        }))
    }
    pub fn data(&self, mat: usize, channel: usize) -> &[u8] {
        &self.sheets[mat - 16][channel]
    }
    pub fn filename(mat: usize, channel: usize) -> String {
        format!(
            "facade-{mat}-{}",
            ["base.jpg", "mr.png", "normal.jpg"][channel]
        )
    }
    pub fn save_shared(&self, output: &Path) -> Result<usize> {
        let mut bytes = 0;
        for mat in 16..=22 {
            for channel in 0..self.sheets[mat - 16].len() {
                let data = self.data(mat, channel);
                save(output.join(Self::filename(mat, channel)), data)?;
                bytes += data.len();
            }
        }
        Ok(bytes)
    }
}

#[test]
fn bays_share_a_grid_and_storefronts_skip_the_central_door() {
    for mat in 16..=22 {
        let [l, b, r, t] = opening(mat);
        assert!(0. < l && l < r && r < 1. && 0. < b && b < t && t < 1.);
        let cell = coords(mat, 9876, 1., 1.);
        let p = pane(mat, cell[3], mat == 22);
        assert!(p[0].x > cell[0].x && p[1].x < cell[1].x);
        assert!(p[0].y < cell[0].y && p[2].y > cell[2].y);
    }
    for x in -12..=12 {
        let p = pane(22, P::new(x as f64 / 5., 0.), false);
        assert!(p[1].x < 0.4 || p[0].x > 0.6);
    }
}
