//! Measured environment radiance, specimen instancing and mineral weathering.
use crate::{
    garden::{Batch, Paint},
    model::{array, idx, range, xyz, Mesh},
    settings::{library, look},
};
use glam::{vec3, Mat4, Quat, Vec2, Vec3};
use rayon::prelude::*;
use serde_json::Value;
use std::{collections::HashMap, f32::consts::PI, fs, io::BufReader};

pub const SPECIES: [&str; 7] = [
    "fern_02",
    "grass_medium_02",
    "periwinkle_plant",
    "shrub_01",
    "shrub_02",
    "shrub_04",
    "flower_gazania",
];

// Keep the measured elevation. Shift the panorama in azimuth without moving the camera.
// Pixel averaging in linear radiance preserves the solar disk's contribution.
pub fn sky(art: &Value, w: usize, h: usize, azimuth: f32) -> Vec<[f32; 4]> {
    let hdri = match art["field_env"].as_str().unwrap_or("ballawley_park") {
        "ballawley_park" => "park.hdr",
        "pretoria_gardens" => "pretoria_gardens.hdr",
        "kloofendal_48d_partly_cloudy_puresky" => "kloofendal_48d_partly_cloudy_puresky.hdr",
        _ => panic!("Unknown environment ID"),
    };
    let path = library().join("assets/field43").join(hdri);
    let hdr =
        image::codecs::hdr::HdrDecoder::new(BufReader::new(fs::File::open(path).unwrap())).unwrap();
    let meta = hdr.metadata();
    assert_eq!((meta.width as usize, meta.height as usize), (2 * w, 2 * h));
    let px = hdr.read_image_hdr().unwrap();
    let peak = px
        .iter()
        .take(2 * w * h)
        .enumerate()
        .max_by_key(|(_, p)| p[1].to_bits())
        .unwrap()
        .0;
    let sun = peak % (2 * w);
    let target = (((azimuth + 1.5 * PI) / (2. * PI)) * (2 * w) as f32).round() as isize;
    let shift = (sun as isize - target).rem_euclid(2 * w as isize) as usize;
    let sky = art["field_sky"].as_f64().unwrap() as f32;
    let beam = art["field_sun"].as_f64().unwrap() as f32;
    assert!(sky > 0. && beam >= 0.);
    println!(
        "Measured 4k sky: peak elevation {:.2} deg, shift {} px",
        90. - (peak / (2 * w)) as f32 * 90. / h as f32,
        shift
    );
    (0..w * h)
        .into_par_iter()
        .map(|i| {
            let x = (2 * (i % w) + shift) % (2 * w);
            let y = 2 * (i / w);
            let mut v = Vec3::ZERO;
            for j in y..y + 2 {
                for k in [x, (x + 1) % (2 * w)] {
                    let c = Vec3::from_array(px[j * (2 * w) + k].0);
                    let highlight = (c.max_element() - 10.).max(0.) / c.max_element().max(0.001);
                    v += c * (sky + (beam - sky) * highlight);
                }
            }
            (v * 0.25).extend(1.).to_array()
        })
        .collect()
}

// Each named node is a separate plant, not a cluster in the source file's display layout.
pub fn plants(data: &Value, out: &mut Vec<Batch>, paints: &mut HashMap<String, Paint>, first: u32) {
    let dir = library().join("assets/field43");
    for (offset, key) in SPECIES.iter().enumerate() {
        let Some(points) = data[*key].as_array() else {
            continue;
        };
        let doc: Value =
            serde_json::from_slice(&fs::read(dir.join(format!("{key}.gltf"))).unwrap()).unwrap();
        let bin = fs::read(dir.join(format!("{key}.bin"))).unwrap();
        let nodes = doc["nodes"].as_array().unwrap();
        let mut group = vec![Vec::new(); nodes.len()];
        for item in points {
            let [x, y, z, height, angle, seed, aspect] = array(item, [0.; 7]).map(|v| v as f32);
            assert!(height > 0. && aspect > 0.);
            group[seed as usize % nodes.len()].push((vec3(x, y, z), height, angle, aspect));
        }
        for (i, n) in nodes.iter().enumerate() {
            if group[i].is_empty() {
                continue;
            }
            let p = &doc["meshes"][n["mesh"].as_u64().unwrap() as usize]["primitives"][0];
            let a = &p["attributes"];
            let q = Quat::from_array(array(&n["rotation"], [0., 0., 0., 1.]).map(|v| v as f32))
                .normalize();
            let sc = Vec3::from_array(array(&n["scale"], [1.; 3]).map(|v| v as f32));
            let axis = |v: Vec3| {
                let x = q * v;
                vec3(x.x, -x.z, x.y)
            };
            let mut v = xyz(&doc, &bin, &a["POSITION"]);
            let mut lo = Vec3::splat(f32::INFINITY);
            let mut hi = Vec3::splat(f32::NEG_INFINITY);
            for pt in &mut v {
                *pt = axis(*pt * sc);
                lo = lo.min(*pt);
                hi = hi.max(*pt);
            }
            let mut foot = Vec3::ZERO;
            let mut count = 0;
            for &pt in &v {
                if pt.z <= lo.z + (hi.z - lo.z) * 0.035 {
                    foot += pt;
                    count += 1;
                }
            }
            let anchor = vec3(foot.x / count as f32, foot.y / count as f32, lo.z);
            let size = (hi.z - lo.z).max(0.001);
            for pt in &mut v {
                *pt = (*pt - anchor) / size;
            }
            let normal = xyz(&doc, &bin, &a["NORMAL"])
                .into_iter()
                .map(|p| axis(p / sc).normalize_or_zero())
                .collect();
            let (s, count, ty) = range(&doc, &a["TEXCOORD_0"]);
            assert_eq!(ty, 5126);
            let uv = bytemuck::cast_slice::<u8, [f32; 2]>(&bin[s..s + 8 * count])
                .iter()
                .map(|p| Vec2::from_array(*p))
                .collect();
            let f = idx(&doc, &bin, &p["indices"]);
            let mesh = Mesh {
                v,
                n: normal,
                uv,
                f,
            };
            let transforms = group[i]
                .iter()
                .map(|&(origin, h, angle, a)| {
                    Mat4::from_scale_rotation_translation(
                        vec3(a, 1. / a, 1.) * h,
                        Quat::from_rotation_z(angle),
                        origin,
                    )
                })
                .collect();
            let name = format!("field_{key}_{i}");
            let value = look()["botany_gain"].as_f64().unwrap_or(1.) as f32;
            let rgb = [value * 0.96, value, value * 0.91];
            paints.insert(name.clone(), (rgb, 0.78, 0., first + offset as u32));
            out.push((name, mesh, transforms));
        }
        println!(
            "Botany {key}: {} specimens, {} forms",
            points.len(),
            nodes.len()
        );
    }
}

// Sample measured color, normal and roughness together. Weather is tied to height and
// run-off, never to the output image. The exposure multipliers are artistic controls.
pub fn mineral(
    base: &mut image::RgbaImage,
    normal: &mut image::RgbaImage,
    mr: &mut [u8],
    wear: f32,
    tile: f32,
) {
    let (w, h) = (base.width() as usize, base.height() as usize);
    let old = base.clone();
    let raw = normal.clone();
    let initial = mr.to_vec();
    let a: &mut [u8] = base.as_mut();
    let b: &mut [u8] = normal.as_mut();
    a.par_chunks_exact_mut(4)
        .zip(b.par_chunks_exact_mut(4))
        .zip(mr.par_chunks_exact_mut(4))
        .enumerate()
        .for_each(|(i, ((p, n), m))| {
            let (x, y) = (i % w, i / w);
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            let height = (v - 0.073).max(0.) * tile;
            let noise = crate::finish::noise;
            let broad = noise(u, v, 6, 5);
            let streak = noise(u, v, 85, 3) + noise(u, v, 164, 7) * 0.32;
            let runoff = (streak * 0.67 + noise(u, v, 23, 3) * 0.6 + broad * 0.35 - 0.12).max(0.);
            let splash = (-height / (0.135 + streak * 0.075 + broad * 0.04).max(0.037)).exp();
            let contact = (-height / 0.025).exp();
            let dust = (32. * splash + 20. * contact + runoff * 16. - 7. * broad) * wear;
            let sx = (x * 4) % w;
            let sy = (y * 4) % h;
            let sample = old.get_pixel(sx as u32, sy as u32);
            let source = raw.get_pixel(sx as u32, sy as u32);
            let intensity =
                (sample[0] as f32 * 0.5 + sample[1] as f32 * 0.4 + sample[2] as f32 * 0.1) - 136.;
            for c in 0..3 {
                p[c] = ([208., 205., 199.][c] + intensity * 0.82 - dust * [0.94, 1., 1.06][c])
                    .clamp(8., 252.) as u8;
                n[c] = source[c];
            }
            m[1] = (initial[4 * (sy * w + sx) + 1] as f32 - dust * 0.43).clamp(70., 247.) as u8;
        });
}
