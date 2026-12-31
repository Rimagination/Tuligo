//! An optional Manhattan design prior. Inference only, never survey evidence.
//! Reuse seven small sheets for the whole city. Only the nearest LOD uses them.
use super::*;
use image::{Rgb, RgbImage};
use std::sync::OnceLock;
#[path = "kit.rs"]
mod kit;
#[path = "relief.rs"]
mod relief;
pub(super) use relief::Relief;

#[derive(Default, Debug, Copy, Clone)]
pub(super) struct Hints {
    floors: Option<f64>,
    commercial: bool,
    residential: bool,
    old: bool,
    explicit: Option<usize>,
    flat: bool,
    pub lanes: u8,
    pub crossing: bool,
}
pub(super) type District = BTreeMap<i64, Hints>;
pub(super) fn district(doc: &Value) -> District {
    doc["elements"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let t = &e["tags"];
            if t.get("building").is_none()
                && t.get("building:part").is_none()
                && t.get("lanes").is_none()
                && t.get("crossing:markings").is_none()
            {
                return None;
            }
            let id = e["id"].as_i64()?;
            let key = match e["type"].as_str()? {
                "way" => id,
                "relation" => -id.saturating_abs(),
                _ => return None,
            };
            let tag = |k: &str| t[k].as_str().unwrap_or("");
            let floors = tag("building:levels")
                .parse::<f64>()
                .ok()
                .or_else(|| t["building:levels"].as_f64())
                .filter(|f| (1.0..=250.).contains(f));
            let year = tag("start_date")
                .get(..4)
                .and_then(|s| s.parse::<u32>().ok());
            let explicit = match tag("building:material") {
                "glass" => Some(20),
                "metal" | "steel" => Some(21),
                "brick" => Some(19),
                "stone" | "limestone" => Some(16),
                "concrete" => Some(17),
                "sandstone" => Some(18),
                _ => None,
            };
            Some((
                key,
                Hints {
                    lanes: tag("lanes")
                        .parse::<u8>()
                        .ok()
                        .filter(|n| (2..=8).contains(n))
                        .unwrap_or(0),
                    crossing: tag("footway") == "crossing"
                        && matches!(tag("crossing:markings"), "zebra" | "ladder"),
                    floors,
                    old: year.is_some_and(|y| y < 1945),
                    explicit,
                    commercial: matches!(
                        tag("building"),
                        "office" | "hotel" | "retail" | "commercial"
                    ),
                    residential: matches!(tag("building"), "apartments" | "house" | "residential"),
                    flat: matches!(tag("roof:shape"), "" | "flat")
                        && tag("roof:material") != "glass",
                },
            ))
        })
        .collect()
}

pub(super) struct Style {
    pub material: usize,
    floors: f64,
    tint: [f32; 3],
    seed: u64,
    lobby: bool,
    pub flat: bool,
}
impl Style {
    pub fn infer(d: &District, id: i64, h: f64, min: f64, style: usize) -> Self {
        let hints = d.get(&id).copied().unwrap_or_default();
        let seed = id.unsigned_abs().wrapping_mul(0x9e3779b97f4a7c15);
        let material = hints.explicit.unwrap_or_else(|| match () {
            _ if hints.old && style != 3 => 18,
            _ if hints.residential && h < 45. => {
                if style == 3 {
                    19
                } else {
                    16
                }
            }
            _ if h > 350. && style == 0 && hints.floors.is_some_and(|n| h / n > 4.6) => 17,
            _ if h > 200. && style == 0 => 16,
            _ if style == 4 && seed % 5 == 0 => 21,
            _ if h < 25. && style == 1 => 19,
            _ => 16 + style,
        });
        let span = h - min;
        let usual = if hints.residential || material == 19 {
            3.05
        } else if material >= 20 {
            3.95
        } else {
            3.38
        };
        let nominal = hints
            .floors
            .map(|n| h / n)
            .filter(|x| (2.4..=6.).contains(x))
            .unwrap_or(usual);
        let floors = (span / nominal).round().max(1.);
        let value = 0.76 + ((seed >> 40) % 25) as f32 * 0.01;
        let tint = match material {
            20 if seed % 3 == 0 => [value * 0.79, value, value * 0.91],
            20 | 21 => [value * 0.91, value * 0.96, value],
            19 => [value, value * 0.86, value * 0.8],
            _ => [value, value * 0.96, value * 0.92],
        };
        Self {
            material,
            floors,
            tint,
            seed,
            flat: hints.flat && span > 9.,
            lobby: min == 0.
                && floors >= 3.
                && (hints.commercial || (!hints.residential && (material >= 20 || h > 28.))),
        }
    }
    pub fn wall(
        &self,
        mesh: &mut glb::Mesh,
        corners: [V; 4],
        detail: Option<Relief>,
        grade: impl Fn(f64) -> f64,
    ) -> Result<()> {
        let [a, b, c, d] = corners;
        let width = a.distance(b);
        let height = a.distance(d);
        if height < 1.85 || width < 0.55 {
            mesh.face(23, &corners, None);
            return Ok(());
        }
        let size = match self.material {
            17 if self.floors > 70. => 4.7,
            20 | 21 => 1.52,
            19 => 2.32,
            _ => 2.91,
        };
        let bays = (width / size).round().max(1.);
        let u0 = ((self.seed >> 8) % 8) as f64 / 8.;
        let v0 = ((self.seed >> 24) % 8) as f64 / 8.;
        let coords = |w: f64, h: f64| {
            let (u, v) = (u0 + w / 8., v0 + h / 8.);
            [P::new(u0, v), P::new(u, v), P::new(u, v0), P::new(u0, v0)]
        };
        // Punch before emitting the atlas. A complete backing quad would seal the holes.
        let mut band = |mat, corners, bays: f64, floors: f64, tint, exposure| -> Result<()> {
            let uv = if mesh.atlas.is_some() {
                atlas::coords(mat, self.seed, bays, floors)
            } else {
                coords(bays, floors)
            };
            let count = [bays as usize, floors as usize];
            if let Some(opt) = detail {
                if let Some(kit) = opt.kit {
                    return kit.emit(
                        mesh,
                        kit::Band {
                            mat,
                            corners,
                            count,
                            uv,
                            tint,
                            exposure,
                        },
                        opt.rows,
                        &grade,
                    );
                }
            }
            mesh.wall(mat, corners, uv, tint, exposure);
            if let Some(detail) = detail {
                detail.dress(mesh, corners, mat, count[0], count[1])?;
            }
            Ok(())
        };
        let mut lower = [a, b];
        let mut floors = self.floors;
        if self.lobby && width >= 3. {
            let fraction = (height / self.floors * 1.25)
                .clamp(3.6, 5.8)
                .min(height / 2.)
                / height;
            lower = [a.lerp(d, fraction), b.lerp(c, fraction)];
            band(
                22,
                [a, b, lower[1], lower[0]],
                (width / 2.2).round(),
                1.,
                [1.; 3],
                [0.55, 0.91],
            )?;
            floors -= 1.;
        }
        // The gradient approximates less access to skylight at street level.
        let base = if height > 24. { 0.63 } else { 0.80 };
        band(
            self.material,
            [lower[0], lower[1], c, d],
            bays,
            floors,
            self.tint,
            [base, 1.],
        )?;
        Ok(())
    }
    // Place a small mechanical enclosure strictly inside a roof triangle.
    // Its size is bounded by the incircle. Skip narrow roofs and recesses.
    pub fn equipment(&self, mesh: &mut glb::Mesh, triangle: [V; 3]) {
        let [a, b, c] = triangle;
        let (x, y, z) = (b.distance(c), c.distance(a), a.distance(b));
        let s = x + y + z;
        let r = (b - a).cross(c - a).length() / s;
        if !r.is_finite() || r <= 2.6 || self.seed % 4 == 0 {
            return;
        }
        let center = (a * x + b * y + c * z) / s;
        let u = (b - a).normalize();
        let v = V::Z.cross(u);
        let unit = r.min(6.);
        let make = |du: f64, dv: f64, dz: f64| center + unit * (u * du + v * dv) + V::Z * dz;
        let box_at =
            |mesh: &mut glb::Mesh, w: f64, h: f64, z0: f64, z1: f64, side: usize, top: usize| {
                let ring = [(-w, -h), (w, -h), (w, h), (-w, h)];
                let low = ring.map(|(a, b)| make(a, b, z0));
                let high = ring.map(|(a, b)| make(a, b, z1));
                for i in 0..4 {
                    let j = (i + 1) % 4;
                    mesh.face(side, &[low[i], low[j], high[j], high[i]], None)
                }
                mesh.face(top, &high, None)
            };
        box_at(mesh, 0.71, 0.43, 0.01, 0.19, 24, 24);
        box_at(mesh, 0.63, 0.36, 0.19, 1.24, 23, 23);
        for x in [-0.3, 0.3] {
            let ring: [V; 10] = std::array::from_fn(|i| {
                let (s, c) = (i as f64 * std::f64::consts::TAU / 10.).sin_cos();
                make(x + c * 0.218, s * 0.218, 1.26)
            });
            mesh.face(24, &ring, None)
        }
    }
}

type Sheet = OnceLock<Result<Vec<u8>>>;
pub(super) fn texture(material: usize) -> Result<&'static [u8]> {
    static SHEETS: [Sheet; 7] = [const { OnceLock::new() }; 7];
    let cell = SHEETS.get(material - 16).ok_or("Unknown facade sheet")?;
    cell.get_or_init(|| {
        let image = RgbImage::from_fn(256, 256, |x, y| Rgb(pixel(material, x, y)));
        let mut buf = std::io::Cursor::new(Vec::new());
        image
            .write_to(&mut buf, image::ImageOutputFormat::Png)
            .map_err(error)?;
        Ok(buf.into_inner())
    })
    .as_deref()
    .map_err(Clone::clone)
}

fn pixel(mat: usize, x: u32, y: u32) -> [u8; 3] {
    let (i, j) = (x / 32, y / 32);
    let (u, v) = ((x % 32) as i32, (y % 32) as i32);
    let seed = (i + 8 * j + 87 * mat as u32)
        .wrapping_mul(2654435761)
        .rotate_left(13);
    let shade = |col: [i32; 3], offset: i32| col.map(|c| (c + offset).clamp(0, 255) as u8);
    let variation = (seed % 37) as i32 - 16;
    let glass = |base, top: i32| {
        let blind = if seed % 5 == 1 && v < top + ((seed >> 8) % 17) as i32 {
            43 - (v % 2) * 9
        } else {
            0
        };
        let reflection = if v > 17 { -11 } else { 4 };
        shade(
            base,
            variation + blind + reflection + (v - top).min(5) * 3 - 14,
        )
    };
    // Floor-to-ceiling glazing, alternating opaque spandrels and vertical fins.
    if mat == 20 || mat == 21 {
        let dark = mat == 21;
        if u < if dark { 4 } else { 1 } {
            return if u == 0 {
                [48, 63, 74]
            } else {
                [130, 138, 141]
            };
        }
        if v == 0 || v == 9 {
            return [50, 69, 79];
        }
        if v < 9 {
            return shade(
                if dark { [69, 78, 83] } else { [108, 137, 150] },
                (v - 5) * 2,
            );
        }
        if v == 10 || u == 31 {
            return [179, 194, 201];
        }
        return glass(if dark { [80, 97, 111] } else { [144, 177, 195] }, 10);
    }
    if mat == 22 {
        if v < 3 {
            return [140, 135, 121];
        }
        if v < 9 || v > 29 || u < 2 || u == 31 {
            return [47, 47, 45];
        }
        if v == 13 || u == 2 {
            return [188, 158, 102];
        }
        if seed % 3 == 0 && (18..28).contains(&v) {
            return [196, 157, 106];
        }
        return glass([83, 103, 110], 9);
    }
    let (wall, left, top, base) = match mat {
        16 => ([235, 228, 210], 6, 6, 27),
        17 => ([223, 226, 222], 4, 4, 28),
        18 => ([213, 186, 150], 5, 7, 27),
        _ => ([175, 109, 83], 7, 5, 26),
    };
    if mat == 19 && (v == base + 1 || v == top - 1) && (4..28).contains(&u) {
        return [201, 187, 161];
    }
    if mat == 18 && v < 3 {
        return shade(wall, if v == 0 { -63 } else { 18 });
    }
    if mat == 16 && (u == 2 || u == 29) {
        return shade(wall, if u == 2 { 9 } else { -40 });
    }
    if u < left || u >= 32 - left || v < top || v >= base {
        let joint = if mat == 19 {
            v % 3 == 0 || (u + (v / 3 % 2) * 4) % 8 == 0
        } else {
            v % 16 == 0
        };
        return shade(wall, if joint { -16 } else { variation / 4 });
    }
    if u == left || v == top || u == 31 - left || v == base - 1 {
        return [52, 56, 55];
    }
    if mat != 17 && (u == 16 || v == 14) {
        return [165, 161, 144];
    }
    if mat == 18 && (u == 10 || u == 22) {
        return [94, 86, 72];
    }
    glass(
        if mat == 17 {
            [125, 148, 160]
        } else {
            [84, 99, 111]
        },
        top,
    )
}
