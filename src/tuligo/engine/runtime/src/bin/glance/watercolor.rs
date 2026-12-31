//! Orthographic pigment and ink shading. The visible surface and the light map
//! come from the GLB rasterizer. No plan, image overlay or scene-specific coordinates.
use super::{occlusion, rasterize, shade_vertex, Hit, Material, Ortho, Tex};
use glam::{vec2, vec3, vec4, Vec2, Vec3, Vec4};
use rayon::prelude::*;
use serde_json::Value;
use std::f32::consts::PI;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Surface {
    Paper,
    Context,
    Road,
    Water,
    Roof,
    Lawn,
    Grove,
    Bed,
    Walk,
    Deck,
    Leaves,
    Wood,
    Metal,
    Other,
}
use Surface::*;

impl Surface {
    fn from_material(name: &str) -> Self {
        match name {
            "Context" => Context,
            "Road" => Road,
            "Water" => Water,
            "Building" => Roof,
            "Lawn" => Lawn,
            "Grove" => Grove,
            "Planting" => Bed,
            "Walk" => Walk,
            "Deck" => Deck,
            "Trunk" | "Seat" => Wood,
            "Leg" => Metal,
            s if s.starts_with("Foliage_") => Leaves,
            _ => Other,
        }
    }
    fn site(self) -> bool {
        matches!(self, Lawn | Grove | Bed | Walk | Deck)
    }
}

// Integer lattice noise keeps the paper grain repeatable across threads and runs.
fn grain(x: i32, y: i32) -> f32 {
    let mut v = (x as u32).wrapping_mul(0x8da6b343) ^ (y as u32).wrapping_mul(0xd8163841);
    v = (v ^ (v >> 16)).wrapping_mul(0x7feb352d);
    v = (v ^ (v >> 15)).wrapping_mul(0x846ca68b);
    (v ^ (v >> 16)) as f32 * (2. / u32::MAX as f32) - 1.
}
fn noise(p: Vec2) -> f32 {
    let b = p.floor();
    let f = p - b;
    let s = f * f * (3. - 2. * f);
    let (x, y) = (b.x as i32, b.y as i32);
    let mix = |a, b, t| a + (b - a) * t;
    mix(
        mix(grain(x, y), grain(x + 1, y), s.x),
        mix(grain(x, y + 1), grain(x + 1, y + 1), s.x),
        s.y,
    )
}

// Separable box filter for the outline or the packed lighting and coverage channels.
// Transpose each pass so the moving sum stays cache-local along both axes.
fn blur<T>(mut src: Vec<T>, width: usize, height: usize, radius: usize) -> Vec<T>
where
    T: Copy
        + Default
        + std::iter::Sum
        + std::ops::Add<Output = T>
        + std::ops::AddAssign
        + std::ops::Sub<Output = T>
        + std::ops::Mul<f32, Output = T>,
{
    let mut dst = vec![T::default(); src.len()];
    for (w, h) in [(width, height), (height, width)] {
        let r = radius.min(w - 1);
        let norm = 1. / (2 * r + 1) as f32;
        for y in 0..h {
            let row = &src[y * w..(y + 1) * w];
            let mut sum = row[0] * r as f32 + row[..=r].iter().copied().sum::<T>();
            for x in 0..w {
                dst[x * h + y] = sum * norm;
                sum += row[(x + r + 1).min(w - 1)] - row[x.saturating_sub(r)];
            }
        }
        std::mem::swap(&mut src, &mut dst);
    }
    src
}

struct Swatch {
    kind: Surface,
    ink: Vec3,
    shade: f32,
}

// The swatches are in display RGB. Pigment mixes start from the material and
// lighting at the actual intersection, before applying the local wash.
fn pigment(kind: Surface, rgb: Vec3, facing: f32) -> Vec3 {
    match kind {
        Paper => vec3(251., 249., 242.),
        Context => vec3(211., 214., 205.),
        Road => vec3(213., 211., 210.),
        Water => vec3(147., 184., 197.),
        Roof => vec3(240., 238., 234.),
        Lawn => vec3(224., 228., 139.),
        Grove => vec3(178., 188., 107.),
        Bed => vec3(128., 147., 79.),
        Walk => vec3(243., 239., 228.),
        Deck => vec3(219., 188., 150.),
        Wood => vec3(159., 106., 67.),
        Metal => vec3(85., 86., 72.),
        Leaves => rgb * vec3(0.86, 0.81, 0.77) + vec3(19., 33., 22.) + (facing - 0.54) * 32.,
        Other => rgb * 0.80 + vec3(42., 42., 38.) + (facing - 0.65) * 30.,
    }
}

fn texture(s: &Swatch, p: Vec2, ground_uv: Vec2, cover: Vec4, relief: f32) -> Vec3 {
    let mut c = s.ink;
    let [shade, leaf, water, lawn] = cover.to_array();
    // Warm and cool pigments spread at different scales. Distort the lattice to
    // avoid straight, tiled noise cells in large flat lawns.
    let uv = p + vec2(noise(p / 13.), noise(p / 17. + 45.)) * 4.1;
    let broad = noise(uv / 72.);
    let cloud = noise(uv / 28. + 114.) * 0.77 + noise(uv / 11. + 187.) * 0.38;
    let brush = noise(p / 4.1 + 25.);
    let speck = noise(p / 1.55 - 37.);
    let tide = (1. - (cloud + 0.17 * broad).abs() * 10.).max(0.);
    let pool = broad * 0.45 + cloud * 0.73 + brush * 0.29 + speck * 0.16 - tide * 0.21;
    let shadow = 0.46 * s.shade + 0.54 * shade;
    let muted = vec3(1., 0.94, 0.73);
    match s.kind {
        Lawn => {
            c += muted * (15. * pool + 3. * speck - 32. * (1. - lawn));
            c += vec3(7., 2., -6.) * broad;
            c -= vec3(42., 38., 22.) * leaf;
            c -= vec3(45., 40., 28.) * shadow;
        }
        Grove | Bed => {
            c += muted * (23. * pool + 6. * speck - 36. * leaf);
            c += vec3(12., 5., -7.) * cloud;
            c -= vec3(41., 39., 21.) * shadow;
        }
        Leaves => {
            c += muted * (24. * pool + 12. * speck + 9. * brush + 18. * relief);
            c -= vec3(22., 24., 15.) * shadow;
            c += vec3(59., 56., 39.) * (speck + 0.52 * brush - 0.46).max(0.);
        }
        Water => {
            let flow = ground_uv.y + 0.045 * ground_uv.x + noise(ground_uv / 31.) * 2.3;
            let ripple = noise(vec2(ground_uv.x / 16., flow / 1.35));
            c += muted * (11. * pool + 4. * ripple - 30. * (1. - water));
            c += vec3(4., 6., 4.) * cloud;
            c += vec3(42., 42., 36.) * ((ripple - 0.78) * 3.).max(0.);
            c -= vec3(35., 29., 25.) * shadow;
        }
        Walk | Deck => {
            let u = ground_uv.dot(vec2(0.933, -0.36));
            let v = ground_uv.dot(vec2(0.36, 0.933));
            let joint = |f: f32| ((f * PI).cos().abs() - 0.971).max(0.) * 34.;
            let seams = if s.kind == Walk {
                joint(u / 11.5) * 0.75 + joint(v / 8.6) * 0.62
            } else {
                joint(u / 3.4) * 2.1 + 0.8 * noise(vec2(u / 1.7, v / 14.))
            };
            c += muted * (9. * pool + 3. * speck - 16. * seams);
            c -= vec3(53., 50., 42.) * shadow;
        }
        Context => {
            c += muted * (21. * pool + 2. * speck);
            c += vec3(-6., -3., 3.) * broad;
            c -= vec3(106., 72., 156.) * water * (1. + 0.56 * brush);
            c -= vec3(35., 34., 32.) * shadow;
        }
        Paper => c += muted * (2.8 * pool - 22. * shadow),
        Road | Roof => c += muted * (7. * pool - 36. * shadow),
        Wood | Metal | Other => c += muted * (12. * pool - 48. * shadow),
    }
    c
}

// Use a second depth pass for the inked site line: crowns and seats occlude
// the ground in the beauty pass but must not create holes in the boundary.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint(
    arg: &Value,
    data: &[f32],
    points: &[Vec3],
    cam: Ortho,
    sun: Ortho,
    hits: &[Hit],
    map: &[f32],
    mats: &[Material],
    tex: &[Tex],
    kernel: &[Vec2],
    ground: f32,
    show_floor: bool,
) -> Vec<u8> {
    let (w, h) = (cam.w, cam.h);
    let px = (w as f32 / 1792.).max(0.28);
    let exposure = arg["exposure"].as_f64().unwrap() as f32;
    let materials: Vec<_> = arg["materials"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| Surface::from_material(m["name"].as_str().unwrap_or("")))
        .collect();
    let surface = |face: usize| materials[data[36 * face + 11] as usize];
    let mask = if arg["site_outline"] == true {
        let mut inside = vec![0.; w * h];
        rasterize(
            cam,
            points,
            |i| surface(i).site(),
            |i, hit| {
                if hit.z > f32::NEG_INFINITY {
                    inside[i] = 1.;
                }
            },
        );
        // Smooth pixel stair steps in the display contour only. Keep the original
        // boundaries and visible material transitions of the input mesh intact.
        let coverage = blur(inside, w, h, (px * 5.).round() as usize);
        Some(blur(coverage, w, h, (px * 3.).round() as usize))
    } else {
        None
    };

    let paint: Vec<_> = hits
        .par_iter()
        .enumerate()
        .map(|(i, &hit)| {
            let p = cam.plane(i % w, i / w);
            if hit.face == u32::MAX {
                let shade = if show_floor {
                    let at = p + cam.eye * ((ground - p.z) / cam.eye.z);
                    occlusion(sun, map, at, Vec3::Z, kernel, true)
                } else {
                    0.
                };
                return Swatch {
                    kind: Paper,
                    ink: pigment(Paper, Vec3::ONE, 1.),
                    shade,
                };
            }
            let kind = surface(hit.face as usize);
            let pos = p + cam.eye * hit.z;
            let (n, albedo, _, _) = shade_vertex(data, points, hit, mats, tex, cam);
            let shade = occlusion(sun, map, pos, n, &kernel[..16], false);
            let facing = n.dot(sun.eye).max(0.);
            let value = albedo.clamp(Vec3::ZERO, Vec3::ONE).powf(1. / 2.2) * 255.;
            let ink = pigment(kind, value, facing)
                - Vec3::splat((1. - n.z).max(0.) * if kind == Leaves { 0. } else { 22. });
            Swatch { kind, ink, shade }
        })
        .collect();

    let coverage = paint
        .par_iter()
        .map(|s| {
            vec4(
                s.shade,
                u8::from(s.kind == Leaves) as f32,
                u8::from(s.kind == Water) as f32,
                u8::from(s.kind == Lawn) as f32,
            )
        })
        .collect();
    let coverage = blur(
        blur(coverage, w, h, (px * 7.).round() as usize),
        w,
        h,
        (px * 4.).round() as usize,
    );
    let mut washed = vec![Vec3::ZERO; w * h];
    washed.par_iter_mut().enumerate().for_each(|(i, c)| {
        let (x, y) = (i % w, i / w);
        let s = &paint[i];
        let p = vec2(x as f32, y as f32) / px;
        let relief = if s.kind == Leaves {
            let radius = (px * 4.).round() as usize;
            let left = hits[i - x.min(radius)].z;
            let above = hits[i - w * y.min(radius)].z;
            ((hits[i].z - (left + above) * 0.5) * cam.scale / (16. * px)).clamp(-1., 1.)
        } else {
            0.
        };
        // Anchor paving and ripples to the horizontal model plane in all views.
        // Only the paper grain and wet pigment follow the sheet.
        let uv = if matches!(s.kind, Walk | Deck | Water) {
            let pos = cam.plane(x, y) + cam.eye * hits[i].z;
            pos.truncate() * vec2(1792., -1792.)
        } else {
            Vec2::ZERO
        };
        *c = texture(s, p, uv, coverage[i], relief);
    });
    drop(coverage);
    let mut output = vec![0; w * h * 3];
    output
        .par_chunks_exact_mut(3)
        .enumerate()
        .for_each(|(i, out)| {
            let (x, y) = (i % w, i / w);
            let p = vec2(x as f32, y as f32) / px;
            let neighbours = |step: f32| {
                let d = ((step * px).round() as usize).max(1);
                [
                    i - x.min(d),
                    i + (w - 1 - x).min(d),
                    i - w * y.min(d),
                    i + w * (h - 1 - y).min(d),
                ]
            };
            let kind = paint[i].kind;
            let mut c = washed[i];
            let dry = noise(p / 2.8 + 19.);
            let mut stain = Vec3::ZERO;
            let mut line = 0_f32;
            for j in neighbours(0.78) {
                stain += washed[j] - c;
                if paint[j].kind != kind {
                    line += 1.;
                }
            }
            // Diffusion across the real material edges. Keep small leaf holes visible.
            c += stain * (0.061 + 0.022 * dry);
            let mut bloom = Vec3::ZERO;
            for j in neighbours(2. + 0.7 * dry) {
                bloom += washed[j] - c;
            }
            c += bloom * 0.021;
            if kind == Road && neighbours(4.3).iter().any(|&j| paint[j].kind == Context) {
                c = c.lerp(vec3(250., 248., 237.), 0.86);
            }
            let ink = match kind {
                Lawn | Walk | Grove | Bed | Deck => 0.40,
                Water | Road | Roof => 0.23,
                Leaves => 0.10,
                Wood | Metal | Other => 0.32,
                Paper | Context => 0.037,
            };
            c = c.lerp(vec3(65., 62., 37.), ink * line.min(1.) * (1. + 0.27 * dry));
            if let Some(site) = mask.as_ref() {
                // At thumbnail sizes keep a visible stroke even on a pixel boundary.
                let half_width = (0.175 * 11. * px).max(0.92);
                let band = half_width - (site[i] - 0.5).abs() * 11. * px;
                c = c.lerp(
                    vec3(185., 46., 31.),
                    (0.94 + 0.045 * dry) * (band + 0.5).clamp(0., 1.),
                );
            }
            let fiber = noise(p * vec2(0.85, 1.75));
            let grain = grain(x as i32, y as i32) + 0.55 * fiber + 0.48 * noise(p * 0.44);
            let paper = if matches!(kind, Paper | Roof) { 4. } else { 8. };
            let rgb = (c * exposure.powf(1. / 2.2) + grain * paper + 0.5)
                .clamp(Vec3::ZERO, Vec3::splat(255.));
            out.copy_from_slice(&rgb.to_array().map(|v| v as u8));
        });
    output
}
