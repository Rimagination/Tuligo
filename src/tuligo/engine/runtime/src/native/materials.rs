//! Convert portable scene material descriptions to the worker's AEC_PBR table.
//! Resolve all paths in the parent; the worker runs in a different directory.
use super::{error, geometry, parse, save_json, Result};
use crate::{forge::bake, pbr};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Cursor, Write},
    path::{Path, PathBuf},
};

fn number(v: &Value, lo: f64, hi: f64) -> bool {
    v.as_f64().is_some_and(|x| (lo..=hi).contains(&x))
}
fn factor(key: &str, v: &Value) -> Result<()> {
    let valid = if key == "tint" {
        v.as_array()
            .is_some_and(|arr| arr.len() == 3 && arr.iter().all(|x| number(x, 0., 100.)))
    } else {
        pbr::FACTOR_KEYS.contains(&key) && number(v, 0., 100.)
    };
    if !valid {
        return Err(format!("Invalid PBR factor {key}; use tint RGB or gain, normal_scale, metallic_mul, roughness_mul in 0..100"));
    }
    Ok(())
}

pub(super) fn animate(look: &mut Value, changes: &Value) -> Result<()> {
    let updates = changes.as_object().ok_or("Expected keyframe.pbr object")?;
    for (name, patch) in updates {
        if !look["pbr"][name].is_object() {
            return Err(format!("Unknown PBR slot {name}"));
        }
        for (key, value) in patch
            .as_object()
            .filter(|p| !p.is_empty())
            .ok_or("Empty PBR update")?
        {
            factor(key, value).map_err(|e| format!("{name}: {e}"))?;
        }
    }
    for (name, patch) in updates {
        look["pbr"][name]
            .as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
    }
    Ok(())
}

fn local(base: &Path, value: &Value) -> Result<PathBuf> {
    let file = value
        .as_str()
        .filter(|s| !s.is_empty() && !s.contains("://"))
        .ok_or("Expected a local file")?;
    let path = base.join(file);
    let path = path
        .canonicalize()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if !path.is_file() {
        return Err(format!("Expected regular file {}", path.display()));
    }
    Ok(path)
}
fn check_image<R: io::BufRead + io::Seek>(reader: image::io::Reader<R>) -> Result<()> {
    if !matches!(
        reader.format(),
        Some(image::ImageFormat::Png | image::ImageFormat::Jpeg)
    ) {
        return Err("Expected a PNG or JPEG texture".into());
    }
    let (w, h) = reader.into_dimensions().map_err(error)?;
    if w == 0 || h == 0 || w > 8192 || h > 8192 || w * h > 32 * 1024 * 1024 {
        return Err("PBR map exceeds 8192px per axis or 32 Mi texels".into());
    }
    Ok(())
}

#[derive(Default)]
struct Shelf {
    items: BTreeMap<String, (PathBuf, Value)>,
    hashes: BTreeMap<PathBuf, String>,
    checked: BTreeSet<PathBuf>,
    used: serde_json::Map<String, Value>,
}
impl Shelf {
    fn catalog(&mut self, path: &Path) -> Result<()> {
        let data = parse(&fs::read(path).map_err(error)?)?;
        for (key, entry) in data.as_object().ok_or("Expected material catalog object")? {
            let valid = key.split_once('@').is_some_and(|(id, ver)| {
                !id.is_empty()
                    && id.bytes().all(|b| {
                        b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b)
                    })
                    && !ver.is_empty()
                    && !ver.starts_with('0')
                    && ver.bytes().all(|b| b.is_ascii_digit())
            });
            if !valid
                || !entry.is_object()
                || self
                    .items
                    .insert(key.clone(), (path.parent().unwrap().into(), entry.clone()))
                    .is_some()
            {
                return Err(format!("Duplicate or invalid catalog entry {key}"));
            }
        }
        Ok(())
    }
    fn load(&mut self, key: &str, kind: &str) -> Result<(PathBuf, Value)> {
        let (dir, item) = self
            .items
            .get(key)
            .ok_or_else(|| format!("Missing asset {key}. Set pbr_catalogs or --library"))?;
        if item["kind"] != kind
            || item["unit"] != "m"
            || ["license", "source"]
                .iter()
                .any(|&k| !item[k].as_str().is_some_and(|s| !s.trim().is_empty()))
        {
            return Err(format!(
                "Expected {kind} {key} with source, license and unit m"
            ));
        }
        let path = local(dir, &item["file"])?;
        if !self.hashes.contains_key(&path) {
            let mut digest = Sha256::new();
            io::copy(&mut fs::File::open(&path).map_err(error)?, &mut digest).map_err(error)?;
            self.hashes
                .insert(path.clone(), format!("{:x}", digest.finalize()));
        }
        if item["sha256"].as_str() != Some(self.hashes[&path].as_str()) {
            return Err(format!("SHA-256 mismatch for {key}"));
        }
        self.used.insert(key.to_string(), item.clone());
        Ok((path, item.clone()))
    }
    fn material(&mut self, id: &str) -> Result<Value> {
        let (base, item) = self.load(id, "material")?;
        let mut maps = json!({"basecolor":base});
        if let Some(channels) = item.get("channels") {
            for (name, ref_id) in channels
                .as_object()
                .ok_or("Expected named catalog channels")?
            {
                let (p, _) = self.load(ref_id.as_str().ok_or("Expected texture ID")?, "texture")?;
                maps[name] = json!(p);
            }
        }
        if let Some(refs) = item.get("companions") {
            for id in refs.as_array().ok_or("Expected companion IDs")? {
                self.load(id.as_str().ok_or("Expected companion ID")?, "texture")?;
            }
        }
        for k in ["tile_m", "normal_format"] {
            if let Some(v) = item.get(k) {
                maps[k] = v.clone()
            }
        }
        Ok(maps)
    }
    fn image(&mut self, base: &Path, v: &Value) -> Result<Value> {
        let path = local(base, v)?;
        if self.checked.insert(path.clone()) {
            check_image(image::io::Reader::open(&path).map_err(error)?)
                .map_err(|e| format!("{}: {e}", path.display()))?;
        }
        Ok(json!(path))
    }
}

fn generate(
    spec: &Value,
    baker: &mut Option<bake::Baker>,
    out: &Path,
    index: usize,
) -> Result<Value> {
    bake::params(spec)?;
    let engine = baker.get_or_insert_with(|| unsafe { bake::Baker::new(false) });
    let paint = unsafe { engine.bake(spec)? };
    let mut result = json!({});
    for (channel, png) in ["basecolor", "mr", "normal"].into_iter().zip(paint.maps) {
        let file = out.join(format!("material-{index}-{channel}.png"));
        fs::File::create_new(&file)
            .and_then(|mut f| f.write_all(&png))
            .map_err(error)?;
        result[channel] = json!(file);
    }
    Ok(result)
}

// Same precedence as model::append_selected. Imported GLBs may remap a slot on one node.
#[derive(Default)]
struct Slot {
    nodes: BTreeSet<String>,
    author_uv: bool,
}
fn slots(doc: &Value, art: &Value) -> Result<BTreeMap<String, Slot>> {
    let mut slots = BTreeMap::new();
    let scene = doc["scene"].as_u64().unwrap_or(0) as usize;
    let mut stack: Vec<_> = doc["scenes"][scene]["nodes"]
        .as_array()
        .ok_or("Missing GLB scene")?
        .iter()
        .collect();
    let mut seen = BTreeSet::new();
    while let Some(id) = stack.pop() {
        let index = id.as_u64().ok_or("Invalid node")? as usize;
        if !seen.insert(index) {
            return Err("Duplicate GLB node".into());
        }
        let node = &doc["nodes"][index];
        stack.extend(node["children"].as_array().into_iter().flatten());
        let Some(mesh) = node["mesh"].as_u64() else {
            continue;
        };
        let node_name = node["name"].as_str().unwrap_or("");
        for p in doc["meshes"][mesh as usize]["primitives"]
            .as_array()
            .ok_or("Missing primitives")?
        {
            let fallback = format!("material_{}", p["material"]);
            let src = p["material"]
                .as_u64()
                .and_then(|i| doc["materials"][i as usize]["name"].as_str())
                .unwrap_or(&fallback);
            let alias = art["aliases"][src].as_str().unwrap_or(src);
            let key = art["node_materials"][node_name].as_str().unwrap_or(alias);
            let key = art["surface_overrides"][node_name][key]
                .as_str()
                .unwrap_or(key);
            let slot = slots.entry(key.to_owned()).or_insert_with(|| Slot {
                author_uv: true,
                ..Slot::default()
            });
            slot.nodes.insert(node_name.into());
            let attr = &p["attributes"];
            slot.author_uv &= key == src
                && attr["TEXCOORD_0"].as_u64().is_some_and(|id| {
                    let uv = &doc["accessors"][id as usize];
                    let pos = &doc["accessors"][attr["POSITION"].as_u64().unwrap_or(0) as usize];
                    uv["type"] == "VEC2"
                        && uv["componentType"] == 5126
                        && uv["count"] == pos["count"]
                        && uv["sparse"].is_null()
                });
        }
    }
    Ok(slots)
}

fn validate(spec: &Value, slot: &Slot) -> Result<()> {
    let embedded = spec["asset"] == "glb:uv0";
    let uv = embedded || spec["projection"] == "uv0";
    if uv && !slot.author_uv {
        return Err(
            "UV0 needs the original GLB name and float TEXCOORD_0 on every primitive".into(),
        );
    }
    for (k, v) in spec.as_object().ok_or("Expected material object")? {
        if pbr::FACTOR_KEYS.contains(&k.as_str()) {
            factor(k, v)?;
            continue;
        }
        if embedded && k != "asset" {
            return Err("glb:uv0 accepts material factors only".into());
        }
        let valid = match k.as_str() {
            "asset" => v.as_str().is_some_and(|s| !s.is_empty()),
            "projection" => v == "world" || v == "uv0",
            "maps" | "generate" => v.is_object(),
            "tile_m" => !uv && number(v, 0.01, 500.),
            "grade_m" => !uv && v.as_f64().is_some_and(|n| (n as f32).is_finite()),
            "cylinders" => {
                !uv && v.as_array().is_some_and(|names| {
                    names
                        .iter()
                        .all(|n| n.as_str().is_some_and(|s| slot.nodes.contains(s)))
                })
            }
            "finish" => matches!(
                v.as_str(),
                Some(
                    "raw"
                        | "mineral"
                        | "flagstone"
                        | "limewash"
                        | "base_stone"
                        | "old_paving"
                        | "drum_stone"
                        | "formwork"
                        | "asphalt"
                        | "wear"
                )
            ),
            "weather" => number(v, 0., 3.),
            "variation" => number(v, 0., 100.),
            "damp" | "ao_strength" => number(v, 0., 1.),
            "aggregate" => number(v, 0., 100.),
            "normal_format" => v == "OpenGL" || v == "DirectX",
            "asphalt_map" => spec["finish"] == "asphalt" && v.is_string(),
            _ => false,
        };
        if !valid {
            return Err(format!("Unsupported or invalid PBR field {k}"));
        }
    }
    let sources = ["asset", "maps", "generate"]
        .iter()
        .filter(|&&k| spec.get(k).is_some())
        .count();
    if sources != 1 {
        return Err("Use exactly one of asset, maps, generate".into());
    }
    Ok(())
}

fn resolve_maps(
    shelf: &mut Shelf,
    base: &Path,
    maps: &mut Value,
    spec: &Value,
    library: Option<&Path>,
) -> Result<()> {
    if maps.get("basecolor").is_none() {
        return Err("Missing basecolor image".into());
    }
    if maps.get("mr").is_some() && maps.get("orm").is_some() {
        return Err("Choose mr or orm".into());
    }
    if maps.get("ao").is_some() && maps.get("orm").is_some() {
        return Err("Choose ao or orm".into());
    }
    for (k, v) in maps.as_object_mut().ok_or("Expected PBR maps")? {
        match k.as_str() {
            "roughness" | "metallic" if number(v, 0., 1.) => (),
            "basecolor" | "normal" | "roughness" | "metallic" | "ao" | "mr" | "orm" => {
                *v = shelf.image(base, v)?
            }
            "tile_m" if number(v, 0.01, 500.) => (),
            "normal_format" if v == "OpenGL" || v == "DirectX" => (),
            _ => return Err(format!("Invalid PBR map or metadata: {k}")),
        }
    }
    for k in ["normal_format", "tile_m", "ao_strength", "projection"] {
        if let Some(v) = spec.get(k) {
            maps[k] = v.clone()
        }
    }
    if maps.get("tile_m").is_none() {
        maps["tile_m"] = json!(1.)
    }
    if spec["finish"] == "asphalt" {
        let road = match spec.get("asphalt_map") {
            Some(file) => file.clone(),
            None => json!(library
                .ok_or("finish=asphalt requires asphalt_map or --library")?
                .join("assets/clean_asphalt.jpg")),
        };
        maps["asphalt_map"] = shelf.image(base, &road)?;
    }
    Ok(())
}

#[test]
fn glb_coverage_and_emission_keep_explicit_art() {
    let m = json!({"alphaMode":"BLEND","pbrMetallicRoughness":{"baseColorFactor":[1,1,1,0.6]},
        "emissiveFactor":[0.5,1,0],"extensions":{"KHR_materials_emissive_strength":{"emissiveStrength":2}}});
    let mut slot = Value::Null;
    glb_surface(&m, &mut slot).unwrap();
    assert_eq!(slot["coverage"], 0.6);
    assert_eq!(slot["emission"], json!([1.0, 2.0, 0.0]));
    let mut manual = json!({"transmission":0.7,"emission":[0,0,0]});
    glb_surface(&m, &mut manual).unwrap();
    assert!(manual.get("coverage").is_none());
    assert_eq!(manual["emission"], json!([0, 0, 0]));
}

// Alpha is coverage of a thin surface, distinct from refractive transmission.
fn glb_surface(m: &Value, slot: &mut Value) -> Result<()> {
    if !slot.is_null() && !slot.is_object() {
        return Err("Expected material object".into());
    }
    let alpha = &m["pbrMetallicRoughness"]["baseColorFactor"][3];
    if slot.get("coverage").is_none() && slot.get("transmission").is_none() {
        match m["alphaMode"].as_str().unwrap_or("OPAQUE") {
            "MASK" | "BLEND" => {
                slot["coverage"] = json!(alpha.as_f64().unwrap_or(1.));
                if m["alphaMode"] == "MASK" {
                    slot["cutoff"] = json!(m["alphaCutoff"].as_f64().unwrap_or(0.5));
                }
            }
            "OPAQUE" => {}
            _ => return Err("Unsupported GLB alpha mode".into()),
        }
    }
    if let Some(factor) = m
        .get("emissiveFactor")
        .filter(|_| slot.get("emission").is_none())
    {
        let rgb: [f32; 3] =
            serde_json::from_value(factor.clone()).map_err(|_| "Expected emissive RGB")?;
        let k = m["extensions"]["KHR_materials_emissive_strength"]["emissiveStrength"]
            .as_f64()
            .unwrap_or(1.) as f32;
        if !rgb.iter().all(|x| (*x * k).is_finite() && *x * k >= 0.) {
            return Err("Invalid GLB emission".into());
        }
        slot["emission"] = json!(rgb.map(|x| x * k));
    }
    Ok(())
}

// Merging GLBs may create multiple materials with the same display name.
pub(super) fn distinct_names(bytes: Vec<u8>) -> Result<Vec<u8>> {
    let (mut doc, bin) = geometry::document(&bytes)?;
    let mut names = BTreeSet::new();
    let mut changed = false;
    for (i, m) in doc["materials"]
        .as_array_mut()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let label = m["name"].as_str().unwrap_or("");
        if !label.is_empty() && names.insert(label.to_string()) {
            continue;
        }
        let mut key = format!("{label}#{i}");
        while !names.insert(key.clone()) {
            key.push('_');
        }
        m["name"] = json!(key);
        changed = true;
    }
    if changed {
        geometry::pack(&doc, bin)
    } else {
        Ok(bytes)
    }
}

pub(super) fn prepare(
    art: &mut Value,
    base: &Path,
    glb: &[u8],
    out: &Path,
) -> Result<Option<PathBuf>> {
    let library = art
        .as_object_mut()
        .ok_or("Expected art object")?
        .remove("pbr_library")
        .map(|v| {
            v.as_str()
                .map(|path| base.join(path))
                .ok_or("Expected library directory")
        })
        .transpose()?;
    if art["clay"] == true {
        art.as_object_mut().unwrap().remove("pbr");
        art.as_object_mut().unwrap().remove("pbr_catalogs");
        return Ok(None);
    }
    let (doc, bin) = geometry::document(glb)?;
    if art.get("pbr").is_some_and(|x| !x.is_object()) {
        return Err("Expected named PBR slots".into());
    }
    if art.get("glb_materials").is_some_and(|v| !v.is_boolean()) {
        return Err("glb_materials must be boolean".into());
    }
    if art["glb_materials"] == true {
        let used = slots(&doc, art)?;
        for m in doc["materials"].as_array().into_iter().flatten() {
            let Some(name) = m["name"].as_str() else {
                continue;
            };
            if !used.contains_key(name) {
                continue;
            }
            let mut slot = art["materials"][name].clone();
            glb_surface(m, &mut slot)?;
            if !slot.is_null() {
                art["materials"][name] = slot;
            }
            if art["pbr"].get(name).is_some() {
                continue;
            }
            let p = &m["pbrMetallicRoughness"];
            if p.get("baseColorTexture").is_none()
                && p.get("metallicRoughnessTexture").is_none()
                && m.get("normalTexture").is_none()
            {
                continue;
            }
            let tint = crate::model::array(&p["baseColorFactor"], [1.; 3]);
            art["pbr"][name] = json!({"asset":"glb:uv0","tint":tint,
                "roughness_mul":p["roughnessFactor"].as_f64().unwrap_or(1.),
                "metallic_mul":p["metallicFactor"].as_f64().unwrap_or(1.),
                "normal_scale":m["normalTexture"]["scale"].as_f64().unwrap_or(1.)});
        }
    }
    for (name, slot) in art["materials"].as_object().into_iter().flatten() {
        crate::scene::optics::encode(slot, 1., &mut [0; 64])
            .map_err(|e| format!("Material {name}: {e}"))?;
        if slot.get("water_layer").is_some() && art["subsurface"].get(name).is_some() {
            return Err(format!(
                "Water and subsurface walk cannot share material {name}"
            ));
        }
        for k in ["coverage", "cutoff", "mottling"] {
            if slot.get(k).is_some_and(|v| !number(v, 0., 1.)) {
                return Err(format!("Invalid material {k}"));
            }
        }
        if slot.get("ripples").is_some_and(|v| !v.is_boolean()) {
            return Err("ripples must be boolean".into());
        }
        if slot
            .get("uv_scale")
            .is_some_and(|x| !number(x, 0.001, 1000.))
        {
            return Err("Invalid uv_scale".into());
        }
        if let Some(c) = slot.get("emission") {
            let rgb: [f32; 3] =
                serde_json::from_value(c.clone()).map_err(|_| "Expected emissive RGB")?;
            if !rgb.iter().all(|x| x.is_finite() && *x >= 0.) {
                return Err("Invalid emission".into());
            }
        }
    }
    for material in doc["materials"].as_array().into_iter().flatten() {
        if material["extras"]["tuligo_ramp"] == true || material["extras"]["tuligo_baked"] == true {
            let key = material["name"]
                .as_str()
                .ok_or("Expected named ramp material")?;
            if art["pbr"].get(key).is_none() {
                art["pbr"][key] = json!({"asset":"glb:uv0"})
            }
        }
    }
    if !art["pbr"]
        .as_object()
        .is_some_and(|slots| !slots.is_empty())
    {
        return Ok(None);
    }
    let mut shelf = Shelf::default();
    let mut catalogs = BTreeSet::new();
    if let Some(dir) = &library {
        for file in [
            "catalog.json",
            "engineering/catalog.json",
            "field43/catalog.json",
        ] {
            let path = dir.join("assets").join(file);
            if path.is_file() {
                catalogs.insert(path.canonicalize().map_err(error)?);
            }
        }
    }
    if let Some(paths) = art.as_object_mut().unwrap().remove("pbr_catalogs") {
        for path in paths.as_array().ok_or("pbr_catalogs must be an array")? {
            catalogs.insert(local(base, path)?);
        }
    }
    for path in catalogs {
        shelf.catalog(&path)?
    }
    let slots = slots(&doc, art)?;
    let mut bindings = json!({});
    let mut baker = None;
    for (index, (name, spec)) in art["pbr"].as_object_mut().unwrap().iter_mut().enumerate() {
        let slot = slots
            .get(name)
            .ok_or_else(|| format!("Unknown PBR material: {name}"))?;
        validate(spec, slot).map_err(|e| format!("PBR {name}: {e}"))?;
        if spec["asset"] == "glb:uv0" {
            for bytes in pbr::embedded_sources(name, &doc, bin)?
                .into_iter()
                .flatten()
            {
                check_image(
                    image::io::Reader::new(Cursor::new(bytes.bytes))
                        .with_guessed_format()
                        .map_err(error)?,
                )
                .map_err(|e| format!("PBR {name}: {e}"))?;
            }
            bindings[name] = json!({"asset":"glb:uv0"});
            continue;
        }
        let mut maps = if let Some(id) = spec["asset"].as_str() {
            shelf.material(id)?
        } else if let Some(maps) = spec.as_object_mut().unwrap().remove("maps") {
            spec["asset"] = json!(format!("local:{name}"));
            maps
        } else {
            let recipe = spec.as_object_mut().unwrap().remove("generate").unwrap();
            spec["asset"] = json!(format!("generated:{name}"));
            generate(&recipe, &mut baker, out, index).map_err(|e| format!("PBR {name}: {e}"))?
        };
        resolve_maps(&mut shelf, base, &mut maps, spec, library.as_deref())
            .map_err(|e| format!("PBR {name}: {e}"))?;
        maps["asset"] = spec["asset"].clone();
        if maps["projection"] != "uv0" {
            spec["tile_m"] = maps["tile_m"].clone();
        }
        bindings[name] = maps;
    }
    if !shelf.used.is_empty() {
        save_json(&out.join("assets.lock.json"), &Value::Object(shelf.used))?
    }
    let file = out.join("bindings.json");
    save_json(&file, &bindings)?;
    Ok(Some(file))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changes_dynamic_material_factors() {
        let mut look = json!({"pbr":{"Oak":{"asset":"mat.oak@1","tile_m":1.25,"gain":0.9}}});
        animate(
            &mut look,
            &json!({"Oak":{"tint":[1,0.7,0.5],"roughness_mul":0.5}}),
        )
        .unwrap();
        assert_eq!(look["pbr"]["Oak"]["tile_m"], 1.25);
        assert_eq!(look["pbr"]["Oak"]["roughness_mul"], 0.5);
        let before = look.clone();
        for patch in [
            json!({"Oak":{"gain":1,"tile_m":2}}),
            json!({"Missing":{"gain":0.5}}),
            json!({"Oak":{"tint":[0,1]}}),
            json!({"Oak":{"metallic_mul":-1}}),
        ] {
            assert!(animate(&mut look, &patch).is_err());
            assert_eq!(before, look);
        }
    }

    #[test]
    fn resolves_relative_sources_checks_hash_and_reports_only_used_assets() {
        let dir = std::env::temp_dir().join(format!("tuligo-pbr-{}", rand::random::<u64>()));
        fs::create_dir(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let out = dir.join("output");
        fs::create_dir(&out).unwrap();
        let file = dir.join("Sample.png");
        image::RgbaImage::from_pixel(2, 2, image::Rgba([175, 96, 34, 255]))
            .save(&file)
            .unwrap();
        let sha = format!("{:x}", Sha256::digest(fs::read(&file).unwrap()));
        let entry = json!({"file":"Sample.png","kind":"material","tile_m":1.25,
            "source":"procedural","license":"CC0","unit":"m","sha256":sha});
        save_json(
            &dir.join("catalog.json"),
            &json!({"mat.oak@1":entry,"mat.unused@1":entry}),
        )
        .unwrap();
        let model =
            geometry::model(&parse(include_bytes!("studio.json")).unwrap()["model"]).unwrap();
        let mut art = json!({"pbr_catalogs":["catalog.json"],"pbr":{
            "Enamel":{"asset":"mat.oak@1"},
            "Copper":{"maps":{"basecolor":"Sample.png","metallic":0.8},"tile_m":0.1}}});
        let original = art.clone();
        let bindings = prepare(&mut art, &dir, &model, &out).unwrap().unwrap();
        let map = parse(&fs::read(&bindings).unwrap()).unwrap();
        assert_eq!(art["pbr"]["Enamel"]["tile_m"], 1.25);
        assert_eq!(map["Copper"]["metallic"], 0.8);
        assert_eq!(map["Copper"]["basecolor"], json!(file));
        let lock = out.join("assets.lock.json");
        assert_eq!(
            parse(&fs::read(&lock).unwrap()).unwrap(),
            json!({"mat.oak@1":entry})
        );
        for f in [bindings, lock] {
            fs::remove_file(f).unwrap();
        }
        // Keep the shared local source decodable. Only the catalog digest should fail.
        image::RgbaImage::from_pixel(2, 2, image::Rgba([175, 97, 34, 255]))
            .save(&file)
            .unwrap();
        assert!(prepare(&mut original.clone(), &dir, &model, &out)
            .unwrap_err()
            .contains("SHA-256"));
        fs::remove_file(file).unwrap();
        fs::remove_file(dir.join("catalog.json")).unwrap();
        fs::remove_dir(out).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn projected_materials_and_embedded_uvs_have_distinct_requirements() {
        let mut clay = json!({"clay":true,"pbr_library":"dir","pbr":{"Oak":{"asset":"glb:uv0"}}});
        assert_eq!(
            prepare(&mut clay, Path::new("."), &[], Path::new(".")).unwrap(),
            None
        );
        assert_eq!(clay, json!({"clay":true}));
        let slot = Slot::default();
        assert!(validate(&json!({"asset":"glb:uv0"}), &slot).is_err());
        assert!(validate(&json!({"generate":{"color":[1,1,1]}}), &slot).is_ok());
        assert!(validate(&json!({"generate":{},"maps":{}}), &slot).is_err());
        assert!(validate(&json!({"maps":{},"projection":"uv0"}), &slot).is_err());
        assert!(validate(&json!({"maps":{},"tile_m":0.}), &slot).is_err());
    }
}
