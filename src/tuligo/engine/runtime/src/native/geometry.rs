//! Data-only GLB modelling and measurement in Tuligo's Z-up, metre convention.
use glam::{DMat4, DQuat, DVec3 as V};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

#[path = "geometry/assembly.rs"]
mod assembly;
#[path = "geometry/check.rs"]
mod check;
#[path = "geometry/fusion.rs"]
mod fusion;
pub(super) mod human;
#[path = "geometry/joins.rs"]
mod joins;
#[path = "geometry/organic.rs"]
mod organic;
#[path = "geometry/ramp.rs"]
mod ramp;
#[path = "geometry/read.rs"]
mod read;
pub(super) use read::{animated_document, transform, Buffer};
#[path = "geometry/shapes.rs"]
mod shapes;
#[path = "geometry/sheets.rs"]
pub(super) mod sheets;
mod tree;

type Result<T> = std::result::Result<T, String>;
const MAX_VERTICES: usize = 2_000_000;
const MAX_TRIANGLES: usize = 10_000_000;

fn number(v: &Value) -> Result<f64> {
    v.as_f64()
        .filter(|x| x.is_finite())
        .ok_or_else(|| "expected finite number".into())
}
fn scalar(v: &Value, key: &str, default: f64) -> Result<f64> {
    v.get(key)
        .map_or(Ok(default), number)
        .map_err(|_| format!("invalid {key}"))
}
fn positive(v: &Value, key: &str) -> Result<f64> {
    let a = scalar(v, key, 0.)?;
    if a <= 0. {
        return Err(format!("expected positive {key}"));
    }
    Ok(a)
}
fn string<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("expected nonempty {key}"))
}
fn list(v: &Value, min: usize) -> Result<&[Value]> {
    v.as_array()
        .filter(|a| a.len() >= min)
        .map(Vec::as_slice)
        .ok_or_else(|| format!("expected at least {min} entries"))
}
fn array<const N: usize>(v: &Value) -> Result<[f64; N]> {
    let mut out = [0.; N];
    let a = list(v, N)?;
    if a.len() != N {
        return Err(format!("expected {N} numbers"));
    }
    for (x, v) in out.iter_mut().zip(a) {
        *x = number(v)?;
    }
    Ok(out)
}
fn point(v: &Value) -> Result<V> {
    array(v).map(V::from_array)
}
fn vector(v: &Value, key: &str, default: V) -> Result<V> {
    v.get(key).map_or(Ok(default), point)
}
fn fields(v: &Value, allowed: &[&str]) -> Result<()> {
    for key in v.as_object().ok_or("expected an object")?.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("unsupported field {key}"));
        }
    }
    Ok(())
}
fn count(v: &Value, key: &str, min: usize, default: usize) -> Result<usize> {
    match v.get(key) {
        None => Ok(default),
        Some(x) => x
            .as_u64()
            .filter(|i| (min as u64..=100_000).contains(i))
            .map(|n| n as usize)
            .ok_or_else(|| format!("invalid {key}")),
    }
}

#[derive(Clone, Copy)]
struct Bounds {
    lo: V,
    hi: V,
}
impl Bounds {
    fn new() -> Self {
        Self {
            lo: V::splat(f64::INFINITY),
            hi: V::splat(f64::NEG_INFINITY),
        }
    }
    fn extend(&mut self, p: V) {
        self.lo = self.lo.min(p);
        self.hi = self.hi.max(p);
    }
    fn center(&self) -> V {
        (self.lo + self.hi) * 0.5
    }
    fn report(&self) -> Value {
        json!({"min_m":self.lo.to_array(),"max_m":self.hi.to_array(),"size_m":(self.hi-self.lo).to_array(),"center_m":self.center().to_array()})
    }
}

fn gltf(p: V) -> V {
    V::new(p.x, p.z, -p.y)
}
fn palette() -> HashMap<String, Value> {
    // Match the linear factors of arch_mesh's named materials.
    let mut map = HashMap::new();
    for (name, color, roughness, metallic) in [
        ("Masonry", [0.38, 0.113, 0.063], 0.65, 0.),
        ("BrickEdge", [0.27, 0.070, 0.041], 0.65, 0.),
        ("Marble", [0.74, 0.692, 0.597], 0.52, 0.),
        ("StoneShade", [0.43, 0.373, 0.293], 0.65, 0.),
        ("Limestone", [0.62, 0.568, 0.49], 0.65, 0.),
        ("Granite", [0.367, 0.332, 0.293], 0.65, 0.),
        ("Flashings", [0.087, 0.091, 0.084], 0.52, 0.48),
        ("Bronze", [0.071, 0.055, 0.041], 0.39, 0.62),
        ("WornBronze", [0.253, 0.153, 0.068], 0.34, 0.68),
        ("Shadow", [0.009, 0.012, 0.013], 0.78, 0.),
        ("Reflective", [0.048, 0.082, 0.111], 0.11, 0.44),
        ("StandingSeam", [0.09, 0.153, 0.136], 0.55, 0.45),
        ("Terracotta", [0.294, 0.081, 0.042], 0.65, 0.),
        ("TileEdge", [0.174, 0.053, 0.036], 0.65, 0.),
        ("WroughtIron", [0.037, 0.048, 0.045], 0.4, 0.56),
    ] {
        map.insert(
            name.into(),
            json!({"color":color,"roughness":roughness,"metallic":metallic}),
        );
    }
    for (i, k) in [0.78, 0.86, 0.93, 1., 1.07, 1.17, 1.23].iter().enumerate() {
        map.insert(
            format!("Patina{i}"),
            json!({"color":[0.142*k,0.239*k,0.205*k],"roughness":0.49,"metallic":0.41}),
        );
    }
    map
}

fn material(name: &str, spec: &Value) -> Result<Value> {
    fields(spec, &["color", "roughness", "metallic", "gradient"])?;
    if let Some(g) = spec.get("gradient") {
        ramp::gradient(g)?;
    }
    let [r, g, b] = array(&spec["color"])?;
    let rough = scalar(spec, "roughness", 0.65)?;
    let metal = scalar(spec, "metallic", 0.)?;
    if [r, g, b, rough, metal]
        .iter()
        .any(|v| !(0.0..=1.0).contains(v))
    {
        return Err(format!("invalid PBR factor for {name}"));
    }
    Ok(
        json!({"name":name,"doubleSided":true,"pbrMetallicRoughness":{"baseColorFactor":[r,g,b,1.0],"roughnessFactor":rough,"metallicFactor":metal}}),
    )
}

#[derive(Default)]
struct Writer {
    bytes: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
    meshes: Vec<Value>,
    nodes: Vec<Value>,
    materials: Vec<Value>,
    images: Vec<Value>,
    textures: Vec<Value>,
    extras: Value,
}
impl Writer {
    fn accessor(&mut self, start: usize, indices: bool) -> usize {
        let n = self.views.len();
        let accessor_id = self.accessors.len();
        let len = self.bytes.len() - start;
        self.views.push(json!({"buffer":0,"byteOffset":start,"byteLength":len,"target":if indices{34963}else{34962}}));
        self.accessors.push(if indices {
            json!({"bufferView":n,"componentType":5125,"count":len/4,"type":"SCALAR"})
        } else {
            json!({"bufferView":n,"componentType":5126,"count":len/12,"type":"VEC3"})
        });
        accessor_id
    }
    fn vectors(&mut self, points: &[V]) -> Result<usize> {
        let start = self.bytes.len();
        let mut bounds = Bounds::new();
        for &p in points {
            let v = gltf(p).as_vec3();
            if !v.is_finite() {
                return Err("non-finite GLB coordinate".into());
            }
            bounds.extend(v.as_dvec3());
            for x in v.to_array() {
                self.bytes.extend(x.to_le_bytes());
            }
        }
        let n = self.accessor(start, false);
        self.accessors[n]["min"] = json!(bounds.lo.to_array());
        self.accessors[n]["max"] = json!(bounds.hi.to_array());
        Ok(n)
    }
    fn mesh(
        &mut self,
        mesh: &shapes::Mesh,
        name: &str,
        mat: usize,
        vertex_normals: &[V],
    ) -> Result<usize> {
        let primitive = self.primitive(mesh, mat, vertex_normals)?;
        let id = self.meshes.len();
        self.meshes
            .push(json!({"name":name,"primitives":[primitive]}));
        Ok(id)
    }
    fn primitive(
        &mut self,
        mesh: &shapes::Mesh,
        mat: usize,
        vertex_normals: &[V],
    ) -> Result<Value> {
        let pos = self.vectors(&mesh.points)?;
        let normals = self.vectors(vertex_normals)?;
        let start = self.bytes.len();
        for &i in &mesh.indices {
            self.bytes.extend(i.to_le_bytes());
        }
        let indices = self.accessor(start, true);
        Ok(
            json!({"attributes":{"POSITION":pos,"NORMAL":normals},"indices":indices,"material":mat,"mode":4}),
        )
    }
    fn finish(self) -> Result<Vec<u8>> {
        let roots: Vec<_> = (0..self.nodes.len()).collect();
        let mut doc = json!({"asset":{"version":"2.0","generator":"Tuligo native"},"scene":0,"scenes":[{"nodes":roots}],
            "materials":self.materials,"meshes":self.meshes,"nodes":self.nodes,"accessors":self.accessors,
            "bufferViews":self.views,"buffers":[{"byteLength":self.bytes.len()}]});
        if !self.images.is_empty() {
            doc["images"] = Value::Array(self.images);
            doc["textures"] = Value::Array(self.textures);
        }
        if !self.extras.is_null() {
            doc["extras"] = self.extras;
        }
        pack(&doc, &self.bytes)
    }
}

pub(super) fn pack(doc: &Value, bytes: &[u8]) -> Result<Vec<u8>> {
    let mut j = serde_json::to_vec(doc).map_err(|e| e.to_string())?;
    while j.len() % 4 != 0 {
        j.push(b' ');
    }
    let size = u32::try_from(28 + j.len() + bytes.len().next_multiple_of(4))
        .map_err(|_| "GLB too large")?;
    let mut out = Vec::with_capacity(size as usize);
    out.extend(b"glTF");
    out.extend(2u32.to_le_bytes());
    out.extend(size.to_le_bytes());
    out.extend((j.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(j);
    out.extend((bytes.len().next_multiple_of(4) as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(bytes);
    out.resize(size as usize, 0);
    Ok(out)
}

pub fn model(recipe: &Value) -> Result<Vec<u8>> {
    if recipe.get("human").is_some() {
        return human::model(recipe);
    }
    assemble(recipe)?.finish()
}

fn assemble(recipe: &Value) -> Result<Writer> {
    fields(
        recipe,
        &[
            "metres_per_unit",
            "materials",
            "parts",
            "contacts",
            "soft_joins",
            "fusion",
        ],
    )?;
    if number(&recipe["metres_per_unit"])? != 1. {
        return Err("expected metres_per_unit = 1".into());
    }
    let mut out = Writer::default();
    let mut colors = palette();
    if let Some(m) = recipe.get("materials") {
        for (name, spec) in m.as_object().ok_or("expected named materials")? {
            material(name, spec)?;
            colors.insert(name.clone(), spec.clone());
        }
    }
    let mut ids = HashMap::new();
    let mut names = HashSet::new();
    let mut triangles = 0;
    let parts = list(&recipe["parts"], 1)?;
    let links = joins::links(recipe)?;
    let requested: HashSet<_> = links.iter().flat_map(|&(a, b)| [a, b]).collect();
    let mut skins = organic::prepare(parts)?;
    let fused = fusion::prepare(recipe, &mut skins, &links)?;
    let mut shading = joins::smooth(recipe, &skins, &fused.names)?;
    let mut external = HashMap::new();
    for part in parts {
        fields(
            part,
            &[
                "name",
                "kind",
                "material",
                "source",
                "state",
                "array",
                "origin",
                "rotation_deg",
                "attach",
                "params",
            ],
        )?;
        let name = string(part, "name")?;
        let kind = string(part, "kind")?;
        let mat = string(part, "material")?;
        let state = part
            .get("state")
            .map_or(Ok("assumed"), |_| string(part, "state"))?;
        if !matches!(state, "assumed" | "documented" | "derived" | "conflict") {
            return Err(format!("invalid state for {name}"));
        }
        let source = if state == "assumed" && part.get("source").is_none() {
            "recipe / estimated"
        } else {
            string(part, "source")?
        };
        let spec = colors
            .get(mat)
            .ok_or_else(|| format!("unknown material {mat}"))?;
        if fused.names.iter().skip(1).any(|&n| n == name) {
            if !names.insert(name.to_owned()) {
                return Err(format!("duplicate part {name}"));
            }
            continue;
        }
        let material_id = if let Some(&id) = ids.get(mat) {
            id
        } else {
            let id = out.materials.len();
            out.materials.push(material(mat, spec)?);
            ids.insert(mat.to_owned(), id);
            id
        };
        let mut extras =
            json!({"aec_id":name,"aec_class":kind,"aec_source":source,"aec_state":state});
        if organic::is_skin(kind) {
            if !names.insert(name.to_owned()) {
                return Err(format!("duplicate part {name}"));
            }
            let mesh = skins.get(name).ok_or("missing skin")?;
            triangles += mesh.indices.len() / 3;
            if triangles > MAX_TRIANGLES || out.nodes.len() >= 100_000 {
                return Err("excessive organic geometry".into());
            }
            let normals = match shading.remove(name) {
                Some(n) => n,
                None => mesh.normals()?,
            };
            let id = out.mesh(mesh, name, material_id, &normals)?;
            out.meshes[id]["primitives"][0]["extras"] = json!({"tuligo_smooth":true});
            let root = fused.names.first() == Some(&name);
            if root {
                if matches!(
                    recipe["fusion"]["surface"].as_str(),
                    Some("feature" | "adaptive")
                ) {
                    out.meshes[id]["primitives"][0]["extras"]["tuligo_crease"] = json!(true);
                }
                extras["tuligo_sources"] = json!(fused.names);
                extras["tuligo_cell_m"] = recipe["fusion"]["cell_m"].clone();
                let labels = out.attribute("SCALAR", fused.labels.iter().map(|&i| [i as f32]));
                out.meshes[id]["primitives"][0]["attributes"]["_TULIGO_PART"] = json!(labels);
            }
            let tint = if root {
                recipe["fusion"].get("tint")
            } else {
                None
            };
            if tint.is_some()
                && parts.iter().any(|p| {
                    p["material"] == mat && !fused.names.contains(&p["name"].as_str().unwrap_or(""))
                })
            {
                return Err("use a separate material for tinted fusion".into());
            }
            if let Some(paint) = ramp::paint(spec, tint, mesh, &fused)? {
                out.paint(id, material_id, paint, &normals)?;
            }
            out.nodes
                .push(json!({"name":name,"mesh":id,"extras":extras}));
            continue;
        }
        if spec.get("gradient").is_some() {
            return Err("gradient materials require organic skins".into());
        }
        let origin = vector(part, "origin", V::ZERO)?;
        let yaw = scalar(part, "rotation_deg", 0.)?.to_radians();
        let a = &part["array"];
        if part.get("array").is_some() {
            fields(a, &["count", "step", "radius", "start_deg", "span_deg"])?;
        }
        let n = count(a, "count", 1, 1)?;
        if n + out.nodes.len() > 100_000 || (name.len() + source.len()) * n > 8_000_000 {
            return Err("too many placements".into());
        }
        let step = vector(a, "step", V::ZERO)?;
        let polar = a.get("radius").is_some();
        let radius = if polar { positive(a, "radius")? } else { 0. };
        let start = scalar(a, "start_deg", 0.)?;
        let span = scalar(a, "span_deg", 360.)?;
        if polar && (a.get("step").is_some() || span <= 0. || span > 360.)
            || !polar && n > 1 && step == V::ZERO
        {
            return Err("expected linear step or polar radius with span in (0,360]".into());
        }
        let (mut mesh, foliage) = if kind == "tree" {
            tree::build(&part["params"]).map_err(|e| format!("{name}: {e}"))?
        } else {
            (
                shapes::build(kind, &part["params"]).map_err(|e| format!("{name}: {e}"))?,
                Vec::new(),
            )
        };
        let mut normals = mesh.normals()?;
        if kind == "surface" {
            sheets::faces(&mut mesh, &mut normals, sheets::thickness(&part["params"])?)?;
        }
        let leaf_indices: usize = foliage.iter().map(|group| group.mesh.indices.len()).sum();
        triangles += (mesh.indices.len() + leaf_indices) / 3 * n;
        if triangles > MAX_TRIANGLES {
            return Err("too many scene triangles".into());
        }
        let id = out.mesh(&mesh, name, material_id, &normals)?;
        for group in foliage {
            let mat = if let Some(&id) = ids.get(group.name.as_str()) {
                id
            } else {
                let id = out.materials.len();
                let spec = colors.get(&group.name).unwrap_or(&group.material);
                if spec.get("gradient").is_some() {
                    return Err("gradient materials require organic skins".into());
                }
                out.materials.push(material(&group.name, spec)?);
                ids.insert(group.name, id);
                id
            };
            let leaves = group.mesh;
            let primitive = out.primitive(&leaves, mat, &leaves.normals()?)?;
            out.meshes[id]["primitives"]
                .as_array_mut()
                .unwrap()
                .push(primitive);
            if !requested.is_empty() {
                let base = mesh.points.len() as u32;
                mesh.points.extend(leaves.points);
                mesh.indices
                    .extend(leaves.indices.into_iter().map(|i| i + base));
            }
        }
        if kind == "surface" {
            let (rows, cols) = sheets::size(&part["params"])?;
            let uv = out.attribute("VEC2", sheets::uv(&part["params"], rows, cols)?.into_iter());
            let p = &mut out.meshes[id]["primitives"][0];
            p["attributes"]["TEXCOORD_0"] = json!(uv);
            p["extras"]["tuligo_surface"] = json!([rows, cols]);
        }
        for i in 0..n {
            let label = if a.is_null() {
                name.to_owned()
            } else {
                format!("{name}_{:03}", i + 1)
            };
            if !names.insert(label.clone()) {
                return Err(format!("duplicate part {label}"));
            }
            let (offset, angle) = if polar {
                let theta = (start + span * i as f64 / n as f64).to_radians();
                (
                    V::new(radius * theta.cos(), radius * theta.sin(), 0.),
                    theta,
                )
            } else {
                (step * i as f64, 0.)
            };
            let translation = gltf(origin + DQuat::from_rotation_z(yaw) * offset);
            if !translation.as_vec3().is_finite() {
                return Err("non-finite transform".into());
            }
            let rotation = DQuat::from_rotation_y(yaw + angle);
            if requested.contains(label.as_str()) {
                let points = mesh
                    .points
                    .iter()
                    .map(|p| {
                        let v = rotation * gltf(p.as_vec3().as_dvec3()) + translation;
                        V::new(v.x, -v.z, v.y)
                    })
                    .collect();
                external.insert(
                    label.clone(),
                    shapes::Mesh {
                        points,
                        indices: mesh.indices.clone(),
                    },
                );
            }
            extras["aec_id"] = json!(label);
            out.nodes.push(json!({"name":label,"mesh":id,"translation":translation.to_array(),"rotation":rotation.to_array(),"extras":extras}));
        }
    }
    let surface = |name: &str| {
        fused
            .regions
            .get(name)
            .or_else(|| skins.get(name))
            .or_else(|| external.get(name))
            .ok_or_else(|| format!("missing contact surface {name}"))
    };
    for &(a, b) in &links {
        if !fused.names.contains(&a) || !fused.names.contains(&b) {
            joins::verify(surface(a)?, surface(b)?, (a, b))?;
        }
    }
    if !links.is_empty() {
        out.extras["tuligo_contacts"] = json!(links);
    }
    if !fused.names.is_empty() {
        out.extras["tuligo_fusion"] = fused.report;
    }
    Ok(out)
}

pub(super) fn document(glb: &[u8]) -> Result<(Value, &[u8])> {
    read::document(glb)
}

pub fn inspect(glb: &[u8], rules: Option<&Value>) -> Result<Value> {
    if let Some(options) = rules.and_then(|r| r.get("assembly")) {
        let mut surfaces = Vec::new();
        let scene = read::traverse(glb, None, Some(&mut surfaces))?;
        let graph = assembly::report(&scene, surfaces, options)?;
        let mut report = check::report(scene, rules)?;
        report["review_required"] = graph["review_required"].clone();
        report["assembly"] = graph;
        return Ok(report);
    }
    check::report(read::scene(glb, None)?, rules)
}

/// Independent organic parts already use GLB-precision world vertices.
/// Reuse the exporter’s mesh and normal checks without serializing attributes
/// during fixed-camera silhouette searches. The final model is always exported.
pub(super) fn fit_skin(part: &Value) -> Result<Vec<[f32; 3]>> {
    let mut parts = organic::prepare(std::slice::from_ref(part))?;
    let mesh = parts
        .remove(string(part, "name")?)
        .ok_or("missing fit skin")?;
    mesh.normals()?;
    Ok(mesh
        .indices
        .iter()
        .map(|&i| mesh.points[i as usize].as_vec3().to_array())
        .collect())
}

pub(super) fn fit_positions(glb: &[u8]) -> Result<Vec<[f32; 3]>> {
    read::Proof::positions(glb)
}

/// Deindexed Z-up positions, normals, UV, linear RGB and proof material ID.
pub fn proof_mesh(glb: &[u8]) -> Result<(Vec<f32>, Vec<Value>)> {
    let mut proof = read::Proof::default();
    read::scene(glb, Some(&mut proof))?;
    Ok((proof.vertices, proof.materials))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metre_axes_instances_and_proof_attributes() {
        let doc = json!({"metres_per_unit":1,"parts":[
            {"name":"Pin","kind":"box","material":"Bronze","origin":[1,2,3],"rotation_deg":90,
             "array":{"count":3,"step":[3,0,0]},"params":{"size":[2,1,0.5]}}
        ]});
        let data = model(&doc).unwrap();
        let rules = json!({"metres_per_unit":1,"rules":[
            {"id":"span","source":"drawing","kind":"size","mesh":"Pin_001","xyz_m":[1,2,null],"tol_m":0.00001},
            {"id":"end","source":"drawing","kind":"position","mesh":"Pin_003","xyz_m":[1,8,3.25],"tol_m":0.00001},
            {"id":"gap","source":"drawing","kind":"gap","axis":"y","a":"Pin_001","b":"Pin_002","gap_m":1,"tol_m":0.00001},
            {"id":"base","source":"drawing","kind":"level","face":"bottom","mesh":"Pin_003","z_m":3}
        ]});
        let report = inspect(&data, Some(&rules)).unwrap();
        assert_eq!(report["summary"]["counts"]["match"], 4);
        assert_eq!(report["triangles"], 36);
        let (vertices, materials) = proof_mesh(&data).unwrap();
        assert_eq!(vertices.len(), 36 * 3 * 12);
        for tri in vertices.chunks_exact(36) {
            let vec = |i| V::new(tri[i] as f64, tri[i + 1] as f64, tri[i + 2] as f64);
            let face = (vec(12) - vec(0)).cross(vec(24) - vec(0)).normalize();
            assert!(face.dot(vec(3)) > 0.9999);
            assert_eq!(materials[tri[11] as usize]["name"], "Bronze");
            assert_eq!(tri[8], 0.071);
        }
    }

    #[test]
    fn reject_invalid_geometry_and_do_not_pass_unknown_rules() {
        let mut recipe = json!({"metres_per_unit":1,"parts":[
            {"name":"Body","kind":"loft","material":"Marble","params":{"sections":[[0,1],[1,2]],"subdivisions":4}}
        ]});
        let mut bytes = model(&recipe).unwrap();
        let cfg = json!({"metres_per_unit":1,"rules":[
            {"id":"A","kind":"size","mesh":"Body","source":"sketch","xyz_m":[1,1,1]},
            {"id":"B","kind":"missing","source":"sketch"},
            {"id":"C","kind":"level","mesh":"Other","source":"sketch","z_m":1}
        ]});
        let result = inspect(&bytes, Some(&cfg)).unwrap();
        assert_eq!(result["geometry_passed"], false);
        assert_eq!(result["summary"]["counts"]["mismatch"], 1);
        assert_eq!(result["summary"]["counts"]["unmeasured"], 2);
        for n in [0, 3, 11, 19, 28, bytes.len() - 1] {
            assert!(inspect(&bytes[..n], None).is_err());
        }
        let end = bytes.len();
        bytes[end - 4..].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(inspect(&bytes, None).is_err());
        recipe["parts"][0]["params"]["subdivisions"] = json!(100000);
        assert!(model(&recipe).is_err());
    }

    #[test]
    fn parametric_surfaces_produce_finite_triangles() {
        let recipe = json!({"metres_per_unit":1,"parts":[
            {"name":"Body","kind":"loft","material":"Marble","params":{"sections":[[0,0,0,1,2],[1,0,0,2,3]]}},
            {"name":"Cap","kind":"cylinder","material":"Marble","params":{"radius":2,"height":1}},
            {"name":"Guard","kind":"railing","material":"WroughtIron","params":{"radius":1.85,"spacing":0.55,"height":0.68,"start_deg":-60,"end_deg":240}},
            {"name":"Band","kind":"sweep","material":"WornBronze","params":{"path":[[-0.45,-0.67,0.68],[0,-0.92,0.48],[0.45,-0.67,0.68]],"radius":0.035,"subdivisions":8}},
            {"name":"Panel","kind":"surface","material":"Masonry","params":{"grid":[[[0,0,1],[1,0,1]],[[0,1,1],[1,1,1]]],"subdivisions":3}},
            {"name":"Relief","kind":"relief","material":"Marble","params":{"size":[1,1],"depth":0.3,"plane":"xz","heights":[[0,0.5],[0.5,1]]}},
            {"name":"Beam","kind":"beam","material":"WornBronze","params":{"a":[0,0,1],"b":[1,0,1],"width":0.1}}
        ]});
        let data = model(&recipe).unwrap();
        assert_eq!(inspect(&data, None).unwrap()["summary"]["scene_objects"], 7);
        assert!(proof_mesh(&data).unwrap().0.iter().all(|x| x.is_finite()));
    }
}
