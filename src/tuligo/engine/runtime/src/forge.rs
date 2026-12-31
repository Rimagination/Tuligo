//! Native authoring session. All parameter edits are relative to the base
//! recipe, so comparisons and undo do not depend on the order of previews.
pub(crate) mod bake;
mod glb;
mod modifiers;
mod shape;
mod surface;
use glam::Vec3;
use rayon::prelude::*;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::Path,
    time::Instant,
};
type Result<T> = std::result::Result<T, String>;
fn require(s: &Value, fields: &[&str]) -> Result<()> {
    for k in s.as_object().ok_or("Expected object")?.keys() {
        if !fields.contains(&k.as_str()) {
            return Err(format!("Unknown field {k}"));
        }
    }
    Ok(())
}
fn number(s: &Value, key: &str, default: f32, min: f32, max: f32) -> Result<f32> {
    let value = match s.get(key) {
        Some(v) => v
            .as_f64()
            .ok_or_else(|| format!("Expected numeric {key}"))? as f32,
        None => default,
    };
    if !(min..=max).contains(&value) {
        return Err(format!("Invalid or missing {key}"));
    }
    Ok(value)
}
fn vector(s: &Value, key: &str) -> Result<Vec3> {
    let v = if key.is_empty() { s } else { &s[key] };
    let a = v
        .as_array()
        .filter(|x| x.len() == 3)
        .ok_or_else(|| format!("Expected vector {key}"))?;
    let mut out = [0.; 3];
    for (i, x) in a.iter().enumerate() {
        out[i] = x.as_f64().ok_or("Non-numeric vector")? as f32;
        if !out[i].is_finite() {
            return Err(format!("Invalid {key}"));
        }
    }
    Ok(Vec3::from_array(out))
}
fn size(s: &Value, key: &str, default: [u32; 2], min: u32, max: u32) -> Result<[u32; 2]> {
    let Some(v) = s.get(key) else {
        return Ok(default);
    };
    let a = v
        .as_array()
        .filter(|xs| xs.len() == 2)
        .ok_or_else(|| format!("Expected two integers for {key}"))?;
    let mut out = [0; 2];
    for (i, x) in a.iter().enumerate() {
        out[i] = x
            .as_u64()
            .and_then(|z| u32::try_from(z).ok())
            .filter(|z| (min..=max).contains(z))
            .ok_or_else(|| format!("Invalid {key}"))?;
    }
    Ok(out)
}
fn revision(base: &Value, patch: &Value) -> Result<Value> {
    require(patch, &["parts", "materials"])?;
    let mut current = base.clone();
    for (table, entries) in patch.as_object().unwrap() {
        for (name, params) in entries.as_object().ok_or("Expected named updates")? {
            let slot = current[table]
                .get_mut(name)
                .and_then(Value::as_object_mut)
                .ok_or_else(|| format!("Unknown {table} entry {name}"))?;
            let edit = params.as_object().ok_or("Expected object patch")?;
            if edit.contains_key("type") {
                return Err("Cannot change shape type in a patch".into());
            }
            slot.extend(edit.clone());
        }
    }
    Ok(current)
}
fn shape_key(s: &Value) -> Value {
    let mut v = s.clone();
    let obj = v.as_object_mut().unwrap();
    obj.remove("material");
    v
}
fn key(parts: &Value, v: &Value) -> Result<Value> {
    let mut signature = shape_key(v);
    if v["type"] == "coat" {
        let name = v["on"].as_str().ok_or("coat needs a ring parent")?;
        let parent = &parts[name];
        if parent["type"] != "ring" {
            return Err(format!("Invalid coat parent {name}"));
        }
        let mut profile = shape_key(parent);
        profile.as_object_mut().unwrap().remove("segments");
        signature["profile"] = profile;
    }
    Ok(signature)
}
struct Geometry {
    key: Value,
    mesh: shape::Mesh,
    bounds: [[f32; 3]; 2],
}
fn generate(spec: &Value, key: Value) -> Result<Geometry> {
    let mesh = modifiers::build(spec, key.get("profile"))?;
    verify_mesh(mesh, key)
}
fn verify_mesh(mesh: shape::Mesh, key: Value) -> Result<Geometry> {
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = Vec3::splat(f32::NEG_INFINITY);
    for &p in &mesh.pos {
        lo = lo.min(p.into());
        hi = hi.max(p.into());
    }
    if mesh.index.chunks_exact(3).any(|tri| {
        let a = Vec3::from(mesh.pos[tri[0] as usize]);
        let b = Vec3::from(mesh.pos[tri[1] as usize]);
        let c = Vec3::from(mesh.pos[tri[2] as usize]);
        let d = (b - a).cross(c - a).length_squared();
        !d.is_finite() || d == 0.
    }) {
        return Err("Degenerate triangles at selected size / sampling".into());
    }
    Ok(Geometry {
        key,
        mesh,
        bounds: [lo.to_array(), hi.to_array()],
    })
}
fn write(path: &Path, data: &Value) -> Result<()> {
    fs::File::create_new(path)
        .and_then(|mut f| f.write_all(&serde_json::to_vec_pretty(data)?))
        .map_err(|e| e.to_string())
}
pub(crate) fn check_stack(items: &Value) -> Result<Vec<String>> {
    modifiers::check(items)
}
fn validate(recipe: &Value) -> Result<()> {
    require(recipe, &["parts", "materials"])?;
    let parts = recipe["parts"]
        .as_object()
        .filter(|x| !x.is_empty())
        .ok_or("Expected named parts")?;
    let mats = recipe["materials"]
        .as_object()
        .ok_or("Expected materials")?;
    let mut active = BTreeSet::new();
    let mut total = 0u64;
    for (name, s) in parts {
        if name.is_empty() || !s.is_object() {
            return Err("Invalid part".into());
        }
        let mat = s["material"]
            .as_str()
            .filter(|k| !k.is_empty() && mats.contains_key(*k))
            .ok_or_else(|| format!("Missing material on {name}"))?;
        active.insert(mat);
        if let Some(stack) = s.get("modifiers") {
            check_stack(stack)?;
        }
        let [n, m] = shape::dimensions(s)?.map(u64::from);
        total += (n + 1) * (m + 1) * if s["type"] == "capsule" { 2 } else { 1 };
    }
    if total > 4_000_000 {
        return Err("Native batch exceeds four million vertices".into());
    }
    if active.len() != mats.len() {
        return Err("Every material must be assigned".into());
    }
    let mut pixels = 0;
    for spec in mats.values() {
        let p = bake::params(spec)?;
        pixels += u64::from(p[0]) * u64::from(p[1]);
    }
    if pixels > 32 * 1024 * 1024 {
        return Err("Material budget exceeds 32 Mi texels".into());
    }
    Ok(())
}
/// Neutral PBR-only pass for clients which construct their own geometry.
/// Validate the same recipe and never open a GLB or an existing texture.
pub fn maps(file: &str, folder: &str) -> Result<()> {
    let root = Path::new(folder);
    let doc: Value = serde_json::from_slice(&fs::read(file).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let start = Instant::now();
    validate(&doc)?;
    let mut baker = unsafe { bake::Baker::new(false) };
    let setup = start.elapsed().as_secs_f64();
    let mut slots = json!({});
    for (j, (name, value)) in doc["materials"].as_object().unwrap().iter().enumerate() {
        let paint = unsafe { baker.bake(value)? };
        let mut images = vec![];
        for (i, png) in paint.maps.iter().enumerate() {
            let file = format!("material-{j}-{i}.png");
            fs::File::create_new(root.join(&file))
                .and_then(|mut f| f.write_all(png))
                .map_err(|e| e.to_string())?;
            images.push(file);
        }
        slots[name] = json!(images);
    }
    write(
        &root.join("maps.json"),
        &json!({"slots":slots,"setup_s":setup,"dispatch_s":baker.dispatch_s,
        "encode_s":baker.encode_s,"total_s":start.elapsed().as_secs_f64()}),
    )
}
pub fn run(file: &str, folder: &str, gpu_mesh: bool) -> Result<()> {
    let start = Instant::now();
    let root = Path::new(folder);
    let mut doc: Value = serde_json::from_slice(&fs::read(file).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let edits = doc
        .as_object_mut()
        .ok_or("Expected native recipe")?
        .remove("edits")
        .unwrap_or(json!([]));
    let edits = edits.as_array().ok_or("Expected edits array")?;
    validate(&doc)?;
    let mut models = BTreeMap::<String, Geometry>::new();
    let mut paints = BTreeMap::<String, bake::Paint>::new();
    let mut report = vec![];
    let recipe_s = start.elapsed().as_secs_f64();
    let mut baker = None;
    let mut art = json!({"pbr":{}});
    for name in doc["materials"].as_object().unwrap().keys() {
        art["pbr"][name] = json!({"asset":"glb:uv0"});
    }
    let empty = json!({});
    for (i, patch) in std::iter::once(&empty).chain(edits.iter()).enumerate() {
        let t = Instant::now();
        let rev = revision(&doc, patch)?;
        validate(&rev)?;
        let (parts, materials) = (&rev["parts"], &rev["materials"]);
        let mut changed = vec![];
        for (name, s) in parts.as_object().unwrap() {
            let k = key(parts, s)?;
            if models.get(name).is_none_or(|g| g.key != k) {
                changed.push((name.clone(), s, k));
            }
        }
        let before_setup = t.elapsed();
        let painter = baker.get_or_insert_with(|| unsafe { bake::Baker::new(gpu_mesh) });
        let setup = (t.elapsed() - before_setup).as_secs_f64();
        let (compute, other): (Vec<_>, Vec<_>) = changed.into_iter().partition(|(_, s, _)| {
            painter.builder.is_some()
                && s.get("modifiers").is_none()
                && matches!(
                    s["type"].as_str(),
                    Some("turned" | "upholstery" | "welt" | "stitch")
                )
        });
        let controls = compute
            .into_par_iter()
            .map(|(name, s, key)| {
                let patch = shape::craft::sample(s).map_err(|e| format!("{name}: {e}"))?;
                Ok((name, key, patch))
            })
            .collect::<Result<Vec<_>>>()?;
        let control_s = t.elapsed().as_secs_f64() - setup;
        let gpu_vertices: usize = controls.iter().map(|v| v.2.vertices()).sum();
        let mut generated = if let Some(builder) = &painter.builder {
            unsafe { builder.build(&mut painter.gpu, &controls)? }
        } else {
            vec![]
        };
        let gpu_parts: Vec<_> = generated.iter().map(|p| p.0.clone()).collect();
        drop(controls);
        let tessellation_s = t.elapsed().as_secs_f64() - setup - control_s;
        let cpu = other
            .into_par_iter()
            .map(|(name, s, k)| {
                let g = generate(s, k).map_err(|why| format!("{name}: {why}"))?;
                Ok((name, g))
            })
            .collect::<Result<Vec<_>>>()?;
        generated.extend(cpu);
        generated.sort_by(|a, b| a.0.cmp(&b.0));
        let rebuilt: Vec<_> = generated.iter().map(|(n, _)| n.clone()).collect();
        models.extend(generated);
        let geometry_s = t.elapsed().as_secs_f64() - setup;
        let mut baked = Vec::new();
        painter.dispatch_s = 0.;
        painter.encode_s = 0.;
        for (name, s) in materials.as_object().unwrap() {
            if paints.get(name).is_none_or(|p| p.spec != *s) {
                paints.insert(name.clone(), unsafe { painter.bake(s)? });
                baked.push(name);
            }
        }
        let before = Instant::now();
        let model = format!("model-{i:04}.glb");
        glb::save(&root.join(&model), parts, &models, &paints)?;
        let export_s = before.elapsed().as_secs_f64();
        write(&root.join(format!("recipe-{i:04}.json")), &rev)?;
        let triangles: usize = models.values().map(|g| g.mesh.index.len() / 3).sum();
        report.push(
            json!({"model":model,"triangles":triangles,"parts_rebuilt":rebuilt,
            "gpu_parts":gpu_parts,"gpu_vertices":gpu_vertices,"controls_s":control_s,"gpu_mesh_and_audit_s":tessellation_s,
            "materials_baked":baked,"geometry_s":geometry_s,"device_setup_s":setup,
            "gpu_and_readback_s":painter.dispatch_s,"png_encode_s":painter.encode_s,
            "glb_export_s":export_s,"total_s":t.elapsed().as_secs_f64()}),
        );
    }
    write(&root.join("art.json"), &art)?;
    write(
        &root.join("native.json"),
        &json!({"schema":1,"backend":"rust-vulkan","frames":report,
        "recipe_s":recipe_s,"total_s":start.elapsed().as_secs_f64(),"delivery_allowed":false}),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn base() -> Value {
        json!({"parts":{
        "roll":{"type":"ring","major_m":0.04,"radius_m":0.02,"center_m":[0,0,0.02],"segments":[32,12],"material":"a"},
        "shell":{"type":"coat","on":"roll","thickness_m":0.002,"segments":[32,16],"drops":[[30,8,40]],"material":"a"},
        "wall":{"type":"panel","size_m":[2,0.2,1],"center_m":[0,0,0.5],"material":"a"},
        "seat":{"type":"cushion","resolution":12,"size_m":[1,0.8,0.2],"center_m":[0,0,0.1],"material":"a"},
        "ceramic":{"type":"vessel","resolution":32,"profile_m":[[0.1,0],[0.2,0.3],[0.19,0.3],[0.09,0]],"center_m":[0,0,0],"material":"a"},
        "rod":{"type":"capsule","radius_m":0.0012,"from_m":[0,0,0],"to_m":[0,0.01,0],"material":"a"}},
        "materials":{"a":{"color":[1,0.5,0.3]}}})
    }
    #[test]
    fn dependencies_and_absolute_restore() {
        let v = base();
        validate(&v).unwrap();
        let k = |d: &Value| key(&d["parts"], &d["parts"]["shell"]).unwrap();
        let edited = revision(&v, &json!({"parts":{"roll":{"radius_m":0.019}}})).unwrap();
        assert_ne!(k(&v), k(&edited));
        assert_eq!(
            k(&v),
            k(&revision(&v, &json!({"parts":{"roll":{"segments":[64,16]}}})).unwrap())
        );
        assert_eq!(v, revision(&v, &json!({})).unwrap());
        assert!(revision(&v, &json!({"parts":{"typo":{}}})).is_err());
        assert!(bake::params(&json!({"color":[1,0,0],"size":[3072,1024]})).is_ok());
        assert!(bake::params(&json!({"color":[1,0,0],"size":[4096,4096]})).is_err());
    }
    #[test]
    fn every_triangle_has_valid_winding_and_uv() {
        let v = base();
        for s in v["parts"].as_object().unwrap().values() {
            let g = generate(s, key(&v["parts"], s).unwrap()).unwrap();
            let m = g.mesh;
            assert!(m.uv.iter().flatten().all(|q| (0.0..=1.0).contains(q)));
            for f in m.index.chunks_exact(3) {
                let v = |i: usize| Vec3::from(m.pos[f[i] as usize]);
                let n: Vec3 = f.iter().map(|&i| Vec3::from(m.norm[i as usize])).sum();
                assert!((v(1) - v(0)).cross(v(2) - v(0)).dot(n) > 0.);
            }
        }
    }
}
