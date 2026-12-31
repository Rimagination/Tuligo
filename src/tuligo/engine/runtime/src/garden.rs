//! Import the frozen background, re-instance the two glTF trees and build foliage in Rust.
use crate::model::*;
use glam::{vec2, vec3, Mat4, Quat, Vec2, Vec3};
use rand::{rngs::StdRng, Rng, SeedableRng};
use rayon::prelude::*;
use serde_json::Value;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_6, TAU};
use std::{collections::HashMap, fs};
pub type Paint = ([f32; 3], f32, f32, u32);
pub type Batch = (String, Mesh, Vec<Mat4>);
pub fn windows() -> Vec<u8> {
    let mut v = vec![];
    for i in 0..4096 {
        let (x, y) = (i % 64, i / 64);
        v.extend(
            if x < 4 || x > 59 || y < 7 || y > 56 || (x >= 30 && x <= 31) {
                [255u8, 245, 229, 255]
            } else if y < 13 {
                [117, 145, 157, 255]
            } else {
                [92, 116, 132, 255]
            },
        );
    }
    v
}
fn plant_tree(no: usize, trees: &Value) -> Vec<(Batch, Paint)> {
    let key = format!("island_tree_0{}", no + 1);
    let root = crate::settings::library().join("assets").join(&key);
    let j: Value =
        serde_json::from_slice(&fs::read(root.join(format!("{key}_1k.gltf"))).unwrap()).unwrap();
    let bytes = fs::read(root.join(j["buffers"][0]["uri"].as_str().unwrap())).unwrap();
    let mut lo = f32::MAX;
    let mut hi = f32::MIN;
    let mut parts = vec![];
    for p in j["meshes"][0]["primitives"].as_array().unwrap() {
        let attr = &p["attributes"];
        let axis = |k: &str| {
            xyz(&j, &bytes, &attr[k])
                .into_iter()
                .map(|p| vec3(p.x, -p.z, p.y))
                .collect::<Vec<_>>()
        };
        let v = axis("POSITION");
        for pt in &v {
            lo = lo.min(pt.z);
            hi = hi.max(pt.z);
        }
        let name = j["materials"][num(&p["material"])]["name"]
            .as_str()
            .unwrap()
            .to_owned();
        let (start, n, t) = range(&j, &attr["TEXCOORD_0"]);
        assert_eq!(t, 5126);
        let uv = bytemuck::cast_slice::<u8, [f32; 2]>(&bytes[start..start + 8 * n])
            .iter()
            .map(|v| Vec2::from_array(*v))
            .collect();
        let m = Mesh {
            v,
            n: axis("NORMAL"),
            uv,
            f: idx(&j, &bytes, &p["indices"]),
        };
        let leaf = name.ends_with("leaves");
        let tex = 6
            + 3 * no as u32
            + if leaf {
                1
            } else if name.ends_with("branches") {
                2
            } else {
                0
            };
        let color = if !leaf {
            [0.89, 0.9, 0.82]
        } else if no == 0 {
            [1.93, 2.66, 1.67]
        } else {
            [2.72, 2.31, 1.33]
        };
        parts.push((name, m, (color, 0.8, 0., tex)));
    }
    let mut locs = vec![];
    for r in trees.as_array().unwrap() {
        let [x, y, z, species, a, b, h, deg] = array(r, [0.; 8]).map(|v| v as f32);
        if species as usize != no {
            continue;
        }
        locs.push(Mat4::from_scale_rotation_translation(
            vec3(a, b, h) / (hi - lo),
            Quat::from_rotation_z(deg.to_radians()),
            vec3(x, y, z - lo * h / (hi - lo) - 0.03),
        ));
    }
    parts
        .into_iter()
        .map(|(k, m, p)| ((k, m, locs.clone()), p))
        .collect()
}
fn shrub(n: usize) -> (Mesh, Mesh) {
    let mut rng = StdRng::seed_from_u64(4423 + n as u64);
    let mut r = || rng.gen_range(-1f32..1.);
    let split_leaf = crate::settings::knob("leaf_spray", 0.) > 0.5;
    let mut crown = Mesh::default();
    let mut leaf = Mesh::default();
    for j in 0..if n < 5 { 15 } else { 44 } {
        let a = j as f32 * 2.4;
        let s = if n < 5 {
            0.203 + 0.055 * r()
        } else {
            0.147 + 0.053 * r()
        };
        let h = 0.487 + 0.319 * r();
        let rad = (0.256 + 0.121 * r()) * (1. - 1.93 * (h - 0.39).powi(2));
        let center = vec3(a.cos() * rad, a.sin() * rad, h);
        let mut prev = [Vec3::ZERO; 10];
        for l in 0..7 {
            let phi = l as f32 * FRAC_PI_6 - FRAC_PI_2;
            let mut next = [Vec3::ZERO; 10];
            for k in 0..10 {
                let u = (k as f32 + 0.5 * (l % 2) as f32) * 0.62831853;
                let d = vec3(u.cos() * phi.cos(), u.sin() * phi.cos(), 1.3 * phi.sin());
                next[k] = center + s * d * (1. + 0.237 * r());
                if l > 0 && l < 6 {
                    let p = next[k];
                    let sc = if n < 5 { 0.056 } else { 0.068 };
                    for _ in 0..if n < 5 { 3 } else { 2 } {
                        let mut q = || p + sc * vec3(r(), r(), r());
                        if n < 5 && split_leaf {
                            let (l, b, t) = (q(), q(), q());
                            let c = l * 0.26 + b * 0.31 + t * 0.43 + 0.04 * d;
                            let mid = (b + t) * 0.5 + 0.028 * d;
                            leaf.tri(l, b, c);
                            leaf.tri(l, c, t);
                            leaf.tri(b, mid, c);
                            leaf.tri(c, mid, t);
                        } else {
                            leaf.tri(q(), q(), q());
                        }
                    }
                }
            }
            if l > 0 {
                for k in 0..10 {
                    let j = (k + 1) % 10;
                    crown.quad(prev[k], prev[j], next[j], next[k]);
                }
            }
            prev = next;
        }
    }
    (crown, leaf)
}
#[test]
fn context_preserves_affine_instances() {
    let mut v = serde_json::json!({});
    assert_eq!(context_transforms(&v).unwrap(), vec![Mat4::IDENTITY]);
    let m = Mat4::from_translation(Vec3::Z);
    v["instances"] = serde_json::json!([m.to_cols_array(), m.to_cols_array()]);
    assert_eq!(context_transforms(&v).unwrap(), vec![m, m]);
    v["instances"][0][0] = 0.into();
    assert!(context_transforms(&v).is_err());
    v["instances"] = serde_json::json!([]);
    assert!(context_transforms(&v).is_err());
}

fn context_transforms(m: &Value) -> Result<Vec<Mat4>, String> {
    let Some(raw) = m.get("instances") else {
        return Ok(vec![Mat4::IDENTITY]);
    };
    let items = raw
        .as_array()
        .filter(|v| !v.is_empty())
        .ok_or("Expected nonempty instances")?;
    items
        .iter()
        .map(|v| {
            let a: [f32; 16] = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
            let t = Mat4::from_cols_array(&a);
            if [a[3], a[7], a[11], a[15]] != [0., 0., 0., 1.]
                || !t.is_finite()
                || !t.inverse().is_finite()
            {
                return Err("Expected an invertible affine instance transform".into());
            }
            Ok(t)
        })
        .collect()
}

// The portable entry point admits only explicit local mesh batches. The SDK
// also has legacy stock vegetation and terrain resources, not needed here.
pub fn validate_context(path: &std::path::Path) -> Result<std::path::PathBuf, String> {
    let path = path.canonicalize().map_err(|e| e.to_string())?;
    let root = path.parent().ok_or("Invalid context directory")?;
    let data = fs::read(&path).map_err(|e| e.to_string())?;
    let doc: Value = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    if doc.as_object().is_none_or(|o| o.len() != 1) {
        return Err("Context requires a single meshes array".into());
    }
    for m in doc["meshes"]
        .as_array()
        .filter(|v| !v.is_empty())
        .ok_or("Expected context meshes")?
    {
        if m.get("kind").is_some() {
            return Err("Native context takes plain mesh batches only".into());
        }
        context_transforms(m)?;
        let p = &m["mat"];
        let rgb: [f32; 3] = serde_json::from_value(p["rgb"].clone()).map_err(|e| e.to_string())?;
        if !rgb.iter().all(|x| x.is_finite() && *x >= 0.)
            || !["m", "r"]
                .iter()
                .all(|k| p[*k].as_f64().is_some_and(|x| (0.0..=1.0).contains(&x)))
        {
            return Err("Invalid context color, roughness or metalness".into());
        }
        let f = root
            .join(m["file"].as_str().ok_or("Missing context mesh file")?)
            .canonicalize()
            .map_err(|e| e.to_string())?;
        if !f.starts_with(root) || !f.is_file() {
            return Err("Context mesh must be under its manifest directory".into());
        }
        let b = fs::read(f).map_err(|e| e.to_string())?;
        let n = m["n"]
            .as_u64()
            .filter(|n| *n >= 3 && *n < (b.len() / 12) as u64)
            .ok_or("Invalid vertex count")? as usize;
        if b.len() % 12 != 0
            || !b[..12 * n]
                .chunks_exact(4)
                .all(|v| f32::from_le_bytes(v.try_into().unwrap()).is_finite())
            || !b[12 * n..]
                .chunks_exact(4)
                .all(|v| (u32::from_le_bytes(v.try_into().unwrap()) as usize) < n)
        {
            return Err("Malformed context mesh or index out of range".into());
        }
    }
    Ok(path)
}

pub fn context(mats: &mut HashMap<String, Paint>) -> Vec<Batch> {
    let Some(path) = crate::settings::shot()["context"].as_str() else {
        return vec![];
    };
    let j: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let mut output = vec![];
    for (i, m) in j["meshes"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .enumerate()
    {
        let t = fs::read(
            std::path::Path::new(path)
                .parent()
                .unwrap()
                .join(m["file"].as_str().unwrap()),
        )
        .unwrap();
        let n = num(&m["n"]);
        let v = bytemuck::cast_slice::<u8, [f32; 3]>(&t[..12 * n]);
        let f = bytemuck::cast_slice::<u8, [u32; 3]>(&t[n * 12..]);
        let id = if m["kind"] == "land" {
            "turf".to_string()
        } else if m["kind"] == "river" {
            "river".to_string()
        } else {
            format!("bg_{i}")
        };
        let mut group = Mesh::default();
        let facade = m["kind"] == "city" && m["mat"]["m"].as_f64().unwrap_or(0.) > 0.1;
        for face in f {
            let p = face.map(|k| Vec3::from_array(v[k as usize]));
            let uv = p.map(|x| {
                if facade {
                    vec2((x.x + x.y) / 3.43, x.z / 3.45)
                } else {
                    vec2(x.x, x.y) / 18.
                }
            });
            group.flat(p[0], p[1], p[2], uv);
        }
        // Interpolate only the distant terrain's shading normals. Vertices and triangle IDs stay fixed.
        let smooth = crate::settings::knob("ridge_smooth", 0.).clamp(0., 1.);
        if smooth > 0. && m["kind"] == "mountains" {
            let mut accum = vec![Vec3::ZERO; n];
            for (face, normal) in f.iter().zip(group.n.chunks_exact(3)) {
                for i in face {
                    accum[*i as usize] += normal[0];
                }
            }
            for (face, normals) in f.iter().zip(group.n.chunks_exact_mut(3)) {
                for (i, normal) in face.iter().zip(normals) {
                    let avg = accum[*i as usize].normalize_or(*normal);
                    *normal = normal.lerp(avg, smooth).normalize_or(*normal);
                }
            }
        }
        if m["kind"] != "river" {
            let p = &m["mat"];
            let c = array(&p["rgb"], [0.32; 3]).map(|d| d as f32 * if facade { 2.3 } else { 1. });
            mats.insert(
                id.clone(),
                (
                    c,
                    p["r"].as_f64().unwrap() as f32,
                    p["m"].as_f64().unwrap() as f32,
                    if facade { 5 } else { u32::MAX },
                ),
            );
        }
        let transforms = context_transforms(m).expect("Invalid context matrices");
        output.push((id, group, transforms));
    }
    crate::botanical::populate(&j["planting"], &mut output, mats);
    let mut treeplan = j["trees"].clone();
    if treeplan.is_null() {
        treeplan = serde_json::json!([]);
    }
    let mut mix = StdRng::seed_from_u64(629387);
    for idx in 5..8 {
        for t in j["shrubs"][idx.to_string()]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[])
        {
            let [x, y, z, w, d, h] = array(t, [0.; 6]);
            if (x - crate::settings::triple("eye_m").x as f64)
                .hypot(y - crate::settings::triple("eye_m").y as f64)
                > 500.
                && mix.gen_range(0..3) > 0
            {
                continue;
            }
            let wvar = crate::settings::knob("canopy", 0.) as f64;
            let seed = (x * 11.451 + y * 16.71).sin();
            let cap = 1. + wvar * (0.115 + 0.146 * seed);
            let side = 1. + wvar * (0.22 - 0.21 * seed);
            treeplan.as_array_mut().unwrap().push(serde_json::json!([
                x,
                y,
                -0.11,
                mix.gen_range(0..2),
                w * 0.86 * side,
                d * 0.89 * side,
                h * 1.08 * cap + z,
                mix.gen_range(0f32..360.)
            ]));
        }
    }
    if !treeplan.as_array().unwrap().is_empty() {
        for list in (0..2usize)
            .into_par_iter()
            .map(|n| plant_tree(n, &treeplan))
            .collect::<Vec<_>>()
        {
            for (entry, paint) in list {
                mats.insert(entry.0.clone(), paint);
                output.push(entry);
            }
        }
    }
    let mut rng = StdRng::seed_from_u64(351);
    for (idx, c) in [
        [0.069, 0.163, 0.032],
        [0.105, 0.212, 0.035],
        [0.254, 0.285, 0.038],
        [0.457, 0.116, 0.031],
        [0.461, 0.274, 0.038],
        [0.05, 0.115, 0.035],
        [0.058, 0.108, 0.057],
        [0.11, 0.171, 0.058],
    ]
    .into_iter()
    .enumerate()
    {
        let mut locs = vec![];
        for t in j["shrubs"][idx.to_string()]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[])
        {
            let [x, y, z, w, d, h] = array(t, [0.; 6]).map(|s| s as f32);
            let f = if idx < 5 { 1. } else { 0.72 };
            locs.push(Mat4::from_scale_rotation_translation(
                vec3(w * f, d * f, h * f),
                Quat::from_rotation_z(rng.gen_range(0.0..TAU)),
                vec3(x, y, z),
            ));
        }
        let (body, leaf) = shrub(idx);
        for (p, m, f) in [("shrub", body, 0.97), ("leaf", leaf, 1.62)] {
            let id = format!("{p}_{idx}");
            mats.insert(id.clone(), (c.map(|q| q * f), 0.86, 0., u32::MAX));
            output.push((id, m, locs.clone()));
        }
    }
    output
}
