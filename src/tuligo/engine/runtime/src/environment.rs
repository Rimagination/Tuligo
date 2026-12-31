//! Scene-linear Radiance panoramas with an optional directional sun.
//! At zero rotation the centre faces +X and the top is +Z in authoring space.
use glam::{vec3, Vec3};
use image::codecs::hdr::HdrDecoder;
use rayon::prelude::*;
use serde_json::{json, Value};
use std::{
    f32::consts::{PI, TAU},
    fs::File,
    io::BufReader,
    path::Path,
};

#[test]
fn area_lights_preserve_radiance_and_reject_degenerate_faces() {
    let mut spec = json!({"area_lights":[{"center_m":[0,1,2],"half_u_m":[2,0,0],
        "half_v_m":[0,-1,0],"radiance":[1,0.5,0.25]}]});
    let scale = glam::Mat4::from_scale(Vec3::splat(0.5));
    let lamp = area_lights(&spec, scale).unwrap()[0];
    assert_eq!(lamp[0], [0., 0.5, 1., 0.]);
    assert_eq!(lamp[1], [1., 0., 0., 0.]);
    assert_eq!(lamp[3], [1., 0.5, 0.25, 0.]);
    spec["area_lights"][0]["visible_glossy"] = false.into();
    assert_eq!(area_lights(&spec, scale).unwrap()[0][3][3], 1.);
    spec["area_lights"][0]["half_v_m"] = json!([4, 0, 0]);
    assert!(area_lights(&spec, scale).is_err());
}

fn open(file: &Path) -> Result<HdrDecoder<BufReader<File>>, String> {
    let f = File::open(file).map_err(|e| e.to_string())?;
    let hdr = HdrDecoder::new(BufReader::new(f)).map_err(|e| e.to_string())?;
    let m = hdr.metadata();
    if m.height.checked_mul(2) != Some(m.width) || m.width > 8192 || m.width < 2 {
        return Err("Expected a 2:1 Radiance .hdr up to 8192px wide".into());
    }
    Ok(hdr)
}

pub fn resolve(art: &mut Value, base: &Path) -> Result<(), String> {
    area_lights(art, glam::Mat4::IDENTITY)?;
    if art.get("environment").is_none() {
        return Ok(());
    }
    if art.get("softboxes").is_some() {
        return Err("Choose environment or softboxes".into());
    }
    let env = &mut art["environment"];
    let file = base
        .join(env["hdr"].as_str().ok_or("Missing environment.hdr")?)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    open(&file)?;
    env["hdr"] = json!(file);
    for key in ["tint", "sun_color"] {
        if let Some(v) = env.get(key) {
            let c: [f32; 3] = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
            if !c.iter().all(|x| x.is_finite() && *x >= 0.) {
                return Err(format!("Invalid {key}"));
            }
        }
    }
    for (key, lo, hi) in [
        ("rotation_deg", -3600., 3600.),
        ("strength", 0.000001, 10000.),
    ] {
        if env
            .get(key)
            .is_some_and(|v| !v.as_f64().is_some_and(|x| (lo..=hi).contains(&x)))
        {
            return Err(format!("Invalid environment {key}"));
        }
    }
    Ok(())
}

/// One-sided rectangles in metres. The cross product of the half axes
/// points towards the lit side. Pack engine::light::AreaLight (4 x float4).
pub fn area_lights(art: &Value, axes: glam::Mat4) -> Result<Vec<[[f32; 4]; 4]>, String> {
    let Some(lamps) = art.get("area_lights") else {
        return Ok(vec![]);
    };
    let lamps = lamps.as_array().ok_or("Expected area_lights array")?;
    if lamps.len() > 4096 {
        return Err("Too many area lights".into());
    }
    lamps
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let get = |k: &str| {
                let a: [f32; 3] = serde_json::from_value(l[k].clone())
                    .map_err(|_| format!("Invalid area_lights[{i}].{k}"))?;
                let v = Vec3::from_array(a);
                if !v.is_finite() {
                    return Err(format!("Invalid area_lights[{i}].{k}"));
                }
                Ok(v)
            };
            let center = axes.transform_point3(get("center_m")?);
            let u = axes.transform_vector3(get("half_u_m")?);
            let v = axes.transform_vector3(get("half_v_m")?);
            let rad = get("radiance")?;
            if !center.is_finite()
                || !u.cross(v).is_finite()
                || u.cross(v).length_squared() <= 0.
                || rad.min_element() < 0.
            {
                return Err(format!(
                    "Invalid area light geometry or radiance at index {i}"
                ));
            }
            let mut packed = [center, u, v, rad].map(|x| x.extend(0.).to_array());
            if let Some(flag) = l.get("visible_glossy") {
                if !flag.as_bool().ok_or("visible_glossy must be boolean")? {
                    packed[3][3] = 1.;
                }
            }
            Ok(packed)
        })
        .collect()
}

pub fn sky(spec: &Value, w: usize, h: usize, sun: Vec3, rad: f32, direct: f32) -> Vec<[f32; 4]> {
    let hdr = open(Path::new(spec["hdr"].as_str().unwrap())).unwrap();
    let width = hdr.metadata().width as usize;
    let height = width / 2;
    let pixels = hdr.read_image_hdr().expect("Invalid Radiance data");
    let tint = Vec3::from_array(crate::model::array(&spec["tint"], [1.; 3]).map(|v| v as f32))
        * spec["strength"].as_f64().unwrap_or(1.) as f32;
    let offset = spec["rotation_deg"].as_f64().unwrap_or(0.) as f32 / 360.;
    let cos_r = rad.max(0.003).cos();
    let beam = Vec3::from_array(crate::model::array(&spec["sun_color"], [1.; 3]).map(|v| v as f32))
        * direct.max(0.)
        / (TAU * (1. - cos_r));
    // Average linear radiance before building the solid-angle importance table.
    let n = width.div_ceil(w);
    (0..w * h)
        .into_par_iter()
        .map(|i| {
            let u = (i % w) as f32;
            let v = (i / w) as f32;
            let mut c = Vec3::ZERO;
            for dy in 0..n {
                let y = (v + (dy as f32 + 0.5) / n as f32) / h as f32;
                let row = ((y * height as f32) as usize).min(height - 1) * width;
                for dx in 0..n {
                    let x = (u + (dx as f32 + 0.5) / n as f32) / w as f32;
                    let k = (1.25 - x - offset) * width as f32 - 0.5;
                    let col = (k.floor() as i32).rem_euclid(width as i32) as usize;
                    let l = Vec3::from_array(pixels[row + col].0);
                    let r = Vec3::from_array(pixels[row + (col + 1) % width].0);
                    c += l.lerp(r, k - k.floor());
                }
            }
            c *= tint / (n * n) as f32;
            let phi = (u + 0.5) / w as f32 * TAU - PI;
            let el = (v + 0.5) / h as f32 * PI;
            if sun.dot(vec3(el.sin() * phi.sin(), el.cos(), el.sin() * phi.cos())) > cos_r {
                c += beam;
            }
            c.clamp(Vec3::splat(1e-8), Vec3::splat(65000.))
                .extend(1.)
                .to_array()
        })
        .collect()
}
