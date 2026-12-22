//! Project bindings are checked by proof.py. Keep native texture IDs stable.
use crate::{
    gpu::{Gpu, Pic},
    settings::look,
};
use ash::vk::Format;
use glam::{Vec2, Vec3};
use rayon::prelude::*;
use serde_json::Value;
use std::{collections::BTreeSet, env, fs, sync::OnceLock};

pub fn bindings() -> &'static Value {
    static LOCK: OnceLock<Value> = OnceLock::new();
    LOCK.get_or_init(|| {
        env::var_os("AEC_PBR")
            .map(|path| serde_json::from_slice(&fs::read(path).unwrap()).unwrap())
            .unwrap_or(Value::Null)
    })
}
fn scalar(v: &Value, k: &str, default: f32) -> f32 {
    v[k].as_f64().map(|f| f as f32).unwrap_or(default)
}
pub fn projection(key: &str, node: &str, points: &[Vec3]) -> Option<(f32, Option<(Vec2, f32)>)> {
    let desc = &bindings()[key];
    if desc.is_null() {
        return None;
    }
    let spec = &look()["pbr"][key];
    let tile = scalar(spec, "tile_m", scalar(desc, "tile_m", 0.));
    assert!(tile >= 0.01 && tile <= 500.);
    let cylinder = spec["cylinders"]
        .as_array()
        .filter(|ls| ls.iter().any(|s| s.as_str() == Some(node)))
        .map(|_| {
            let lo = points
                .iter()
                .fold(Vec3::splat(f32::INFINITY), |a, p| a.min(*p));
            let hi = points
                .iter()
                .fold(Vec3::splat(f32::NEG_INFINITY), |a, p| a.max(*p));
            let c = (lo + hi) * 0.5;
            let r = (hi.x - lo.x) * 0.5;
            assert!(
                r > 0. && ((hi.z - lo.z) * 0.5 - r).abs() < 0.01 * r,
                "Expected a Z-up cylinder"
            );
            (
                Vec2::new(c.x, -c.z),
                (std::f32::consts::TAU * r / tile).round().max(1.),
            )
        });
    Some((tile, cylinder))
}
pub fn unwrap(p: Vec3, start: Vec3, origin: Vec2, repeats: f32, size: f32) -> Vec2 {
    let a = (start.y - origin.y).atan2(start.x - origin.x);
    let b = (p.y - origin.y).atan2(p.x - origin.x);
    let d = (b - a).sin().atan2((b - a).cos());
    Vec2::new((a + d) * repeats / std::f32::consts::TAU, p.z / size)
}

pub const FACTOR_KEYS: [&str; 5] = [
    "tint",
    "gain",
    "metallic_mul",
    "roughness_mul",
    "normal_scale",
];
pub fn factors(spec: &Value, mat: &mut [u32; 64]) {
    let factor = scalar(spec, "gain", 1.);
    for i in 0..3 {
        mat[i] = (factor * spec["tint"][i].as_f64().unwrap_or(1.) as f32).to_bits();
    }
    mat[3] = scalar(spec, "metallic_mul", 1.).to_bits();
    mat[5] = scalar(spec, "roughness_mul", 1.).to_bits();
    mat[11] = scalar(spec, "normal_scale", 1.).to_bits();
}
// Strict subset: named materials with three embedded maps, float UV0, repeat sampling.
// Fail closed on unimplemented UV transforms and external textures.
fn embedded_maps(name: &str, (d, data): (&Value, &[u8])) -> [image::RgbaImage; 3] {
    use crate::model::num;
    let mut materials = d["materials"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["name"] == name);
    let m = materials.next().expect("Missing embedded material");
    assert!(
        materials.next().is_none(),
        "Duplicate embedded material name"
    );
    let p = &m["pbrMetallicRoughness"];
    assert!(m["alphaMode"].as_str().unwrap_or("OPAQUE") == "OPAQUE");
    [
        &p["baseColorTexture"],
        &p["metallicRoughnessTexture"],
        &m["normalTexture"],
    ]
    .map(|map| {
        assert!(map["index"].is_u64() && num(&map["texCoord"]) == 0 && map["extensions"].is_null());
        let tex = &d["textures"][num(&map["index"])];
        if tex["sampler"].is_u64() {
            let s = &d["samplers"][num(&tex["sampler"])];
            for k in ["wrapS", "wrapT"] {
                assert_eq!(s[k].as_u64().unwrap_or(10497), 10497);
            }
        }
        assert!(tex["source"].is_u64());
        let img = &d["images"][num(&tex["source"])];
        assert!(img["bufferView"].is_u64() && img["uri"].is_null());
        let v = &d["bufferViews"][num(&img["bufferView"])];
        assert_eq!(num(&v["buffer"]), 0);
        let start = num(&v["byteOffset"]);
        image::load_from_memory(&data[start..start + num(&v["byteLength"])])
            .unwrap()
            .into_rgba8()
    })
}

pub unsafe fn attach(
    g: &mut Gpu,
    maps: &mut Vec<Pic>,
    name: &str,
    mat: &mut [u32; 64],
    used: &mut BTreeSet<String>,
    embedded: Option<(&Value, &[u8])>,
) {
    let record = &bindings()[name];
    if record.is_null() {
        return;
    }
    let spec = &look()["pbr"][name];
    assert_eq!(spec["asset"], record["asset"]);
    used.insert(name.into());
    if record["asset"] == "glb:uv0" {
        factors(spec, mat);
        for (i, pixels) in embedded_maps(name, embedded.expect("Missing GLB texture source"))
            .iter()
            .enumerate()
        {
            mat[24 + i * 12] = maps.len() as u32;
            let fmt = if i == 0 {
                Format::R8G8B8A8_SRGB
            } else {
                Format::R8G8B8A8_UNORM
            };
            maps.push(g.image(pixels.width(), pixels.height(), Some(pixels.as_raw()), fmt));
        }
        println!("PBR {name} embedded UV0 base/MR/normal");
        return;
    }
    let read = |key: &str| {
        image::open(record[key].as_str().unwrap())
            .unwrap()
            .into_rgba8()
    };
    let mut base = read("basecolor");
    let mut normal = read("normal");
    let rough = read("roughness");
    let metal = read("metallic");
    let (w, h) = base.dimensions();
    for other in [&normal, &rough, &metal] {
        assert_eq!((w, h), other.dimensions())
    }
    let mut mr = vec![0u8; (w * h * 4) as usize];
    mr.par_chunks_exact_mut(4).enumerate().for_each(|(i, p)| {
        p.copy_from_slice(&[255, rough.as_raw()[4 * i], metal.as_raw()[4 * i], 255])
    });
    factors(spec, mat);
    // Keep the original mean when reducing high-contrast staining on a new structure.
    let variation = scalar(spec, "variation", 1.);
    if variation != 1. {
        let mut means = [0u64; 3];
        for p in base.pixels() {
            for i in 0..3 {
                means[i] += p[i] as u64;
            }
        }
        let avg = means.map(|sum| sum as f32 / (w * h) as f32);
        let pixels: &mut [u8] = base.as_mut();
        pixels.par_chunks_exact_mut(4).for_each(|p| {
            for i in 0..3 {
                p[i] = (avg[i] + variation * (p[i] as f32 - avg[i]))
                    .round()
                    .clamp(0., 255.) as u8;
            }
        });
    }
    match spec["finish"].as_str().unwrap_or("raw") {
        "raw" => {}
        "mineral" => crate::field::mineral(
            &mut base,
            &mut normal,
            &mut mr,
            scalar(spec, "weather", 1.).clamp(0., 2.),
            scalar(spec, "tile_m", 10.),
        ),
        k @ ("flagstone" | "limewash" | "base_stone" | "old_paving" | "drum_stone") => {
            crate::patina::surface(
                &mut base,
                &mut normal,
                &mut mr,
                k,
                scalar(spec, "weather", 1.).clamp(0., 3.),
            )
        }
        "formwork" => {
            crate::finish::finish(&mut base, "concrete");
            let damp = scalar(spec, "damp", 0.);
            let tile = scalar(spec, "tile_m", scalar(record, "tile_m", 1.));
            let pixels: &mut [u8] = base.as_mut();
            pixels
                .par_chunks_exact_mut(4)
                .zip(mr.par_chunks_exact_mut(4))
                .enumerate()
                .for_each(|(i, (px, m))| {
                    let u = (i % w as usize) as f32 / w as f32;
                    let v = (i / w as usize) as f32 / h as f32;
                    let streak = crate::finish::noise(u, v, 91, 3);
                    let foot = (-v.min(1. - v) * tile / (0.18 + 0.08 * streak)).exp() * damp;
                    for k in 0..3 {
                        let a = 1. - foot * [0.29, 0.24, 0.27][k];
                        px[k] = (px[k] as f32 * a).clamp(0., 255.) as u8;
                    }
                    m[1] = (m[1] as f32 * (1. - 0.26 * foot)).clamp(0., 255.) as u8;
                });
        }
        "asphalt" => {
            // The gravel graph supplies fine aggregate and microrelief. Mix in a photographic binder.
            let road = image::open(crate::settings::library().join("assets/clean_asphalt.jpg"))
                .unwrap()
                .into_rgb8();
            let road = image::imageops::resize(&road, w, h, image::imageops::FilterType::Triangle);
            let average = base.pixels().map(|p| p[1] as u64).sum::<u64>() as f32 / (w * h) as f32;
            let pixels: &mut [u8] = base.as_mut();
            let aggregate = scalar(spec, "aggregate", 0.19);
            pixels
                .par_chunks_exact_mut(4)
                .zip(mr.par_chunks_exact_mut(4))
                .enumerate()
                .for_each(|(i, (p, m))| {
                    let u = (i % w as usize) as f32 / w as f32;
                    let v = (i / w as usize) as f32 / h as f32;
                    let n = crate::finish::noise;
                    let q =
                        1. + 0.084 * n(u, v, 2, 9) + 0.046 * n(u, v, 5, 36) + 0.035 * n(u, v, 4, 3);
                    let idx =
                        ((i / w as usize * 5) % h as usize * w as usize + (i * 5) % w as usize) * 4;
                    let mineral =
                        (rough.as_raw()[idx] as f32 - rough.as_raw()[4 * i] as f32) * 0.04;
                    for k in 0..3 {
                        let binder = road.as_raw()[3 * i + k] as f32;
                        p[k] = (binder * q + (p[k] as f32 - average) * aggregate + mineral)
                            .clamp(26., 130.) as u8;
                    }
                    m[1] = (0.42 * m[1] as f32 + 0.58 * 169. + 21. * n(u, v, 2, 9)) as u8;
                });
        }
        "wear" => crate::finish::finish(&mut base, "wear"),
        other => panic!("Unknown finish {other}"),
    }
    let id = maps.len() as u32;
    for (i, pixels) in [base.as_raw(), &mr, normal.as_raw()]
        .into_iter()
        .enumerate()
    {
        mat[24 + i * 12] = id + i as u32;
        let fmt = if i == 0 {
            Format::R8G8B8A8_SRGB
        } else {
            Format::R8G8B8A8_UNORM
        };
        maps.push(g.image(w, h, Some(pixels), fmt));
    }
    println!(
        "PBR {name} {} {w}x{h} GPU maps {}..{}",
        record["asset"],
        id,
        id + 2
    );
}
