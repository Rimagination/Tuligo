//! The native frontend and SDK both emit AEC_PBR bindings. Keep native texture IDs stable.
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
// GLB channels are independent. Missing maps leave the corresponding factor active.
// Never resolve URIs embedded in an untrusted GLB.
pub(crate) struct Embedded<'a> {
    pub bytes: &'a [u8],
    pub clamp: bool,
}
pub(crate) fn embedded_sources<'a>(
    name: &str,
    d: &Value,
    data: &'a [u8],
) -> Result<[Option<Embedded<'a>>; 3], String> {
    let mut materials = d["materials"]
        .as_array()
        .ok_or("Missing materials")?
        .iter()
        .filter(|m| m["name"] == name);
    let m = materials
        .next()
        .ok_or_else(|| format!("Missing embedded material {name}"))?;
    if materials.next().is_some()
        || m.get("alphaMode")
            .is_some_and(|v| v != "OPAQUE" && v != "BLEND" && v != "MASK")
    {
        return Err(format!("Expected one valid GLB material named {name}"));
    }
    let at = |key: &str, id: &Value| {
        id.as_u64()
            .and_then(|i| d[key].get(i as usize))
            .ok_or_else(|| format!("Invalid {key} index on {name}"))
    };
    let map = |source: &Value| -> Result<Embedded<'a>, String> {
        if source.get("texCoord").is_some_and(|k| k != 0) || !source["extensions"].is_null() {
            return Err(format!(
                "Unsupported GLB texture transform or UV set on {name}"
            ));
        }
        let texture = at("textures", &source["index"])?;
        let mut clamp = false;
        if let Some(id) = texture.get("sampler") {
            let sampler = at("samplers", id)?;
            let mode = |k: &str| sampler.get(k).map_or(Some(10497), Value::as_u64);
            match (mode("wrapS"), mode("wrapT")) {
                (Some(10497), Some(10497)) => {}
                (Some(33071), Some(33071)) => clamp = true,
                _ => return Err(format!("Expected GLB repeat or clamp wrapping on {name}")),
            }
        }
        let image = at("images", &texture["source"])?;
        let view = at("bufferViews", &image["bufferView"])?;
        if !image["uri"].is_null() || view["buffer"] != 0 {
            return Err(format!("Expected embedded texture data on {name}"));
        }
        let start = view
            .get("byteOffset")
            .map_or(Some(0), Value::as_u64)
            .ok_or("Invalid GLB texture offset")?;
        let length = view["byteLength"]
            .as_u64()
            .ok_or("Missing texture length")?;
        let end = start.checked_add(length).ok_or("Invalid texture range")?;
        let bytes = data
            .get(start as usize..end as usize)
            .ok_or_else(|| format!("Truncated GLB texture on {name}"))?;
        Ok(Embedded { bytes, clamp })
    };
    let p = &m["pbrMetallicRoughness"];
    let sources = [
        p.get("baseColorTexture"),
        p.get("metallicRoughnessTexture"),
        m.get("normalTexture"),
    ];
    if sources.iter().all(|x| x.is_none()) {
        return Err(format!("No embedded maps on {name}"));
    }
    let [base, mr, normal] = sources;
    Ok([
        base.map(map).transpose()?,
        mr.map(map).transpose()?,
        normal.map(map).transpose()?,
    ])
}

#[test]
fn independent_glb_channels_and_sampler() {
    let mut doc = serde_json::json!({
        "materials":[{"name":"wall","normalTexture":{"index":0}}],
        "textures":[{"source":0,"sampler":0}],"samplers":[{"wrapS":33071,"wrapT":33071}],
        "images":[{"bufferView":0}],"bufferViews":[{"buffer":0,"byteLength":3}]
    });
    let [base, mr, n] = embedded_sources("wall", &doc, b"map").unwrap();
    assert!(base.is_none() && mr.is_none() && n.unwrap().clamp);
    assert!(embedded_sources("wall", &doc, b"ma").is_err());
    doc["images"][0]["uri"] = "x".into();
    assert!(embedded_sources("wall", &doc, b"map").is_err());
}

fn rgba(value: &Value) -> image::RgbaImage {
    image::open(value.as_str().expect("Invalid image path"))
        .expect("Cannot decode PBR texture")
        .into_rgba8()
}
fn resized(v: &Value, w: u32, h: u32) -> image::RgbaImage {
    let p = rgba(v);
    if p.dimensions() == (w, h) {
        p
    } else {
        image::imageops::resize(&p, w, h, image::imageops::FilterType::Triangle)
    }
}
// AO is a linear visibility factor. Waterframe's hit shader consumes G/B from MR,
// so fold it into sRGB albedo here, not into the roughness or metallic channels.
fn occlude(base: &mut image::RgbaImage, occlusion: &[u8], strength: f32) {
    let lut: [f32; 256] = std::array::from_fn(|i| {
        let c = i as f32 / 255.;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    });
    let pixels: &mut [u8] = base.as_mut();
    pixels
        .par_chunks_exact_mut(4)
        .zip(occlusion.par_chunks_exact(4))
        .for_each(|(p, m)| {
            let weight = 1. - strength * (1. - m[0] as f32 / 255.);
            if weight != 1. {
                for c in &mut p[..3] {
                    let v = lut[*c as usize] * weight;
                    let s = if v <= 0.0031308 {
                        v * 12.92
                    } else {
                        1.055 * v.powf(1. / 2.4) - 0.055
                    };
                    *c = (255. * s).round() as u8;
                }
            }
        });
}
#[test]
fn ambient_visibility_modulates_light_before_srgb_encoding() {
    let mut pixels = image::RgbaImage::from_pixel(2, 1, image::Rgba([255, 255, 255, 47]));
    occlude(&mut pixels, &[128, 0, 0, 0, 255, 0, 0, 0], 1.);
    assert_eq!(pixels.as_raw(), &[188, 188, 188, 47, 255, 255, 255, 47]);
}

fn external_maps(record: &Value) -> (image::RgbaImage, image::RgbaImage, Vec<u8>) {
    use image::{Rgba, RgbaImage};
    let mut base = rgba(&record["basecolor"]);
    let (w, h) = base.dimensions();
    let mut normal = if let Some(path) = record.get("normal") {
        resized(path, w, h)
    } else {
        RgbaImage::from_pixel(w, h, Rgba([128, 128, 255, 255]))
    };
    if record["normal_format"] == "DirectX" {
        for p in normal.pixels_mut() {
            p[1] = 255 - p[1];
        }
    }
    let mut mr = if let Some(path) = record.get("orm").or_else(|| record.get("mr")) {
        resized(path, w, h).into_raw()
    } else {
        RgbaImage::from_pixel(w, h, Rgba([255, 128, 0, 255])).into_raw()
    };
    for (channel, index) in [("roughness", 1), ("metallic", 2)] {
        if let Some(value) = record.get(channel) {
            if let Some(n) = value.as_f64() {
                for p in mr.chunks_exact_mut(4) {
                    p[index] = (n * 255.).round() as u8;
                }
            } else {
                let map = resized(value, w, h);
                for (p, src) in mr.chunks_exact_mut(4).zip(map.pixels()) {
                    p[index] = src[0];
                }
            }
        }
    }
    let strength = scalar(record, "ao_strength", 1.);
    if let Some(path) = record.get("ao") {
        occlude(&mut base, resized(path, w, h).as_raw(), strength);
    } else if record.get("orm").is_some() {
        occlude(&mut base, &mr, strength);
    }
    (base, normal, mr)
}

/// Decode each GLB buffer view once per colour space, in bounded batches.
/// Index keys refer to immutable bytes in the GLB for this scene only.
type ViewKey = (usize, usize, bool);
pub type ImageSlots = std::collections::HashMap<ViewKey, u32>;
fn view_key(data: &[u8], srgb: bool) -> ViewKey {
    (data.as_ptr() as usize, data.len(), srgb)
}
pub unsafe fn upload_embedded(
    g: &mut Gpu,
    maps: &mut Vec<Pic>,
    embedded: Option<(&Value, &[u8])>,
) -> ImageSlots {
    let mut slots = ImageSlots::new();
    let Some((doc, bin)) = embedded else {
        return slots;
    };
    let mut work = Vec::new();
    for (name, binding) in bindings().as_object().into_iter().flatten() {
        if binding["asset"] != "glb:uv0" {
            continue;
        }
        for (i, map) in embedded_sources(name, doc, bin)
            .expect("Invalid UV0 maps")
            .into_iter()
            .enumerate()
        {
            let Some(map) = map else { continue };
            let key = view_key(map.bytes, i == 0);
            if slots.contains_key(&key) {
                continue;
            }
            let (w, h) = image::io::Reader::new(std::io::Cursor::new(map.bytes))
                .with_guessed_format()
                .unwrap()
                .into_dimensions()
                .unwrap();
            slots.insert(key, (maps.len() + work.len()) as u32);
            work.push((map.bytes, i == 0, w as u64 * h as u64));
        }
    }
    let mut pending = work.as_slice();
    while !pending.is_empty() {
        let mut pixels = 0;
        let mut n = 0;
        for &(_, _, size) in pending {
            if n > 0 && pixels + size > 12 * 1024 * 1024 {
                break;
            }
            pixels += size;
            n += 1;
        }
        let (batch, rest) = pending.split_at(n);
        let decoded: Vec<_> = batch
            .par_iter()
            .map(|(bytes, srgb, _)| {
                let img = image::load_from_memory(bytes)
                    .expect("Invalid embedded texture")
                    .into_rgba8();
                let format = if *srgb {
                    Format::R8G8B8A8_SRGB
                } else {
                    Format::R8G8B8A8_UNORM
                };
                (img, format)
            })
            .collect();
        for (img, format) in decoded {
            maps.push(g.image(img.width(), img.height(), Some(img.as_raw()), format));
        }
        pending = rest;
    }
    slots
}
pub unsafe fn attach(
    g: &mut Gpu,
    maps: &mut Vec<Pic>,
    name: &str,
    mat: &mut [u32; 64],
    used: &mut BTreeSet<String>,
    embedded: Option<(&Value, &[u8])>,
    slots: &ImageSlots,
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
        let (doc, data) = embedded.expect("Missing GLB texture source");
        for (i, bytes) in embedded_sources(name, doc, data)
            .expect("Invalid UV0 maps")
            .into_iter()
            .enumerate()
        {
            let Some(map) = bytes else { continue };
            if map.clamp {
                mat[25 + i * 12] = 24;
            }
            mat[24 + i * 12] = slots[&view_key(map.bytes, i == 0)];
        }
        println!("PBR {name} embedded UV0 base/MR/normal");
        return;
    }
    let (mut base, mut normal, mut mr) = external_maps(record);
    let (w, h) = base.dimensions();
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
            let road = image::open(
                record["asphalt_map"]
                    .as_str()
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| crate::settings::library().join("assets/clean_asphalt.jpg")),
            )
            .unwrap()
            .into_rgb8();
            let road = image::imageops::resize(&road, w, h, image::imageops::FilterType::Triangle);
            let average = base.pixels().map(|p| p[1] as u64).sum::<u64>() as f32 / (w * h) as f32;
            let pixels: &mut [u8] = base.as_mut();
            let aggregate = scalar(spec, "aggregate", 0.19);
            let rough: Vec<_> = mr.chunks_exact(4).map(|p| p[1]).collect();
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
                    let mineral = (rough[idx / 4] as f32 - rough[i] as f32) * 0.04;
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
