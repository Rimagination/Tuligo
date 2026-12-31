//! Run the already issued design commands. Check every reassembled GLB coordinate and index.
use glam::{DQuat, DVec3, Vec2, Vec3};
use rayon::prelude::*;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};
#[derive(Default, Clone)]
pub struct Mesh {
    pub v: Vec<Vec3>,
    pub n: Vec<Vec3>,
    pub uv: Vec<Vec2>,
    pub f: Vec<u32>,
}
impl Mesh {
    pub fn flat(&mut self, x: Vec3, y: Vec3, z: Vec3, uv: [Vec2; 3]) {
        let i = self.v.len() as u32;
        let n = (y - x).cross(z - x).normalize_or(Vec3::Z);
        self.v.extend([x, y, z]);
        self.n.extend([n; 3]);
        self.uv.extend(uv);
        self.f.extend([i, i + 1, i + 2]);
    }
    pub fn tri(&mut self, x: Vec3, y: Vec3, z: Vec3) {
        self.flat(x, y, z, [Vec2::ZERO; 3]);
    }
    pub fn quad(&mut self, x: Vec3, y: Vec3, z: Vec3, t: Vec3) {
        self.tri(x, y, z);
        self.tri(x, z, t);
    }
}
pub fn num(v: &Value) -> usize {
    v.as_u64().unwrap_or(0) as usize
}
fn size(b: &[u8]) -> usize {
    u32::from_le_bytes(b[..4].try_into().unwrap()) as usize
}
pub fn array<const N: usize>(j: &Value, def: [f64; N]) -> [f64; N] {
    std::array::from_fn(|i| j[i].as_f64().unwrap_or(def[i]))
}
pub fn split(b: &[u8]) -> (Value, usize) {
    assert_eq!(&b[..4], b"glTF");
    let end = 20 + size(&b[12..]);
    (serde_json::from_slice(&b[20..end]).unwrap(), end + 8)
}
pub fn range(d: &Value, i: &Value) -> (usize, usize, usize) {
    let a = &d["accessors"][num(i)];
    let v = &d["bufferViews"][num(&a["bufferView"])];
    (
        num(&v["byteOffset"]) + num(&a["byteOffset"]),
        num(&a["count"]),
        num(&a["componentType"]),
    )
}
pub fn xyz(d: &Value, b: &[u8], i: &Value) -> Vec<Vec3> {
    let (o, n, t) = range(d, i);
    assert_eq!(t, 5126);
    let a = &d["accessors"][num(i)];
    assert!(a["sparse"].is_null() && a["type"] == "VEC3");
    let stride = d["bufferViews"][num(&a["bufferView"])]["byteStride"]
        .as_u64()
        .unwrap_or(12) as usize;
    if stride != 12 {
        return (0..n)
            .map(|k| {
                Vec3::from_array(std::array::from_fn(|j| {
                    let a = o + k * stride + j * 4;
                    f32::from_le_bytes(b[a..a + 4].try_into().unwrap())
                }))
            })
            .collect();
    }
    bytemuck::cast_slice::<u8, [f32; 3]>(&b[o..o + n * 12])
        .iter()
        .map(|p| Vec3::from_array(*p))
        .collect()
}
fn uv0(d: &Value, b: &[u8], i: &Value) -> Vec<Vec2> {
    assert!(i.is_u64(), "Embedded materials require TEXCOORD_0");
    let (o, n, t) = range(d, i);
    let a = &d["accessors"][num(i)];
    assert!(t == 5126 && a["sparse"].is_null() && a["type"] == "VEC2");
    let stride = d["bufferViews"][num(&a["bufferView"])]["byteStride"]
        .as_u64()
        .unwrap_or(8) as usize;
    (0..n)
        .map(|k| {
            let p = o + k * stride;
            let uv = Vec2::from_array(std::array::from_fn(|j| {
                let a = p + j * 4;
                f32::from_le_bytes(b[a..a + 4].try_into().unwrap())
            }));
            assert!(uv.is_finite());
            uv
        })
        .collect()
}

#[test]
fn reads_interleaved_author_uvs() {
    let d = json!({"accessors":[{"bufferView":0,"type":"VEC2","count":2,"componentType":5126,"byteOffset":4}],
                   "bufferViews":[{"byteStride":12,"byteOffset":4}]});
    let b = [0f32, 1., 0.25, 0.75, 2., 0.5, 0.];
    assert_eq!(
        uv0(&d, bytemuck::cast_slice(&b), &json!(0)),
        vec![Vec2::new(0.25, 0.75), Vec2::new(0.5, 0.)]
    );
}

pub fn idx(d: &Value, b: &[u8], i: &Value) -> Vec<u32> {
    let (o, n, t) = range(d, i);
    match t {
        5125 => bytemuck::cast_slice(&b[o..o + n * 4]).to_vec(),
        5123 => bytemuck::cast_slice::<_, u16>(&b[o..o + n * 2])
            .iter()
            .map(|&v| v as u32)
            .collect(),
        5121 => b[o..o + n].iter().map(|&v| v as u32).collect(),
        _ => panic!("Index type {t}"),
    }
}
type Pieces = HashMap<(String, String), (Vec<Vec3>, Vec<u32>)>;
pub fn inputs() -> PathBuf {
    std::env::var_os("PLANT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("inputs"))
}
pub fn generate() -> Value {
    let t = Instant::now();
    let src = inputs().join("sculta");
    fs::create_dir_all("cache/parts").unwrap();
    let index: Vec<[String; 3]> =
        serde_json::from_slice(&fs::read(src.join("index.json")).unwrap()).unwrap();
    let cfg = &crate::settings::shot()["engineering"];
    let jobs = index.len().div_ceil(num(&cfg["batch"]));
    let results = rayon::ThreadPoolBuilder::new()
        .num_threads(5)
        .build()
        .unwrap()
        .install(|| {
            (0..jobs)
                .into_par_iter()
                .map(|batch| {
                    let file = PathBuf::from(format!("cache/parts/module_{batch:04}.glb"));
                    let run = Command::new("sculta")
                        .args(["eval", "--scene", "--out"])
                        .arg(&file)
                        .arg(src.join(format!("module_{batch:04}.sculta")))
                        .output()
                        .unwrap();
                    assert!(
                        run.status.success(),
                        "{}",
                        String::from_utf8_lossy(&run.stderr)
                    );
                    let bytes = fs::read(&file).unwrap();
                    let (j, offset) = split(&bytes);
                    let b = &bytes[offset..];
                    let m: Vec<_> = j["meshes"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|mesh| {
                            let p = &mesh["primitives"][0];
                            (
                                xyz(&j, b, &p["attributes"]["POSITION"]),
                                idx(&j, b, &p["indices"]),
                            )
                        })
                        .collect();
                    j["nodes"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|node| {
                            let key: usize = node["name"].as_str().unwrap()[1..].parse().unwrap();
                            let (v, f) = &m[num(&node["mesh"])];
                            let s = DVec3::from_array(array(&node["scale"], [1.; 3]));
                            let q = DQuat::from_array(array(&node["rotation"], [0., 0., 0., 1.]))
                                .normalize();
                            let pos = DVec3::from_array(array(&node["translation"], [0.; 3]));
                            let vs: Vec<_> = v
                                .iter()
                                .map(|x| (q * (x.as_dvec3() * s) + pos).as_vec3())
                                .collect();
                            (key, vs, f.clone())
                        })
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>()
        });
    let solid_s = t.elapsed().as_secs_f64();
    let mut objects = Pieces::new();
    let mut seen = vec![false; index.len()];
    let mut order = HashMap::new();
    for (i, key) in index.iter().enumerate() {
        order.entry(key).or_insert(i);
    }
    let mut rows = results.into_iter().flatten().collect::<Vec<_>>();
    rows.sort_by_key(|row| order[&index[row.0]]);
    for (k, v, f) in rows {
        assert!(!seen[k]);
        seen[k] = true;
        let [name, mat, _] = index[k].clone();
        let (acc, ix) = objects.entry((name, mat)).or_default();
        let i = acc.len() as u32;
        acc.extend(v);
        ix.extend(f.iter().map(|x| x + i));
    }
    assert!(seen.iter().all(|b| *b));
    // Preserve the specified fixed CAD surface groups and the original metadata / glTF storage layout.
    let mut file = fs::read(inputs().join("Plant.glb")).unwrap();
    let (j, off) = split(&file);
    let b = &mut file[off..];
    let mut maxerr = 0f32;
    let mut count = 0;
    let mut cad = vec![];
    let mut tris = 0;
    for node in j["nodes"].as_array().unwrap() {
        let name = node["name"].as_str().unwrap().to_owned();
        count += 1;
        for p in j["meshes"][num(&node["mesh"])]["primitives"]
            .as_array()
            .unwrap()
        {
            let mat = j["materials"][num(&p["material"])]["name"]
                .as_str()
                .unwrap()
                .to_owned();
            let (pi, n, _) = range(&j, &p["attributes"]["POSITION"]);
            let (fi, nf, _) = range(&j, &p["indices"]);
            tris += nf / 3;
            if let Some((vs, faces)) = objects.remove(&(name.clone(), mat.clone())) {
                assert_eq!(n, vs.len(), "{name}");
                assert_eq!(nf, faces.len());
                assert_eq!(bytemuck::cast_slice::<_, u32>(&b[fi..fi + 4 * nf]), faces);
                let old = bytemuck::cast_slice_mut::<u8, [f32; 3]>(&mut b[pi..pi + 12 * n]);
                for (id, (x, v)) in old.iter_mut().zip(vs).enumerate() {
                    assert!(v.is_finite());
                    let delta = (Vec3::from_array(*x) - v).abs().max_element();
                    if delta > 0.001 && delta > maxerr + 0.1 {
                        println!("{name} {mat} {id} {x:?} != {v:?}");
                    }
                    maxerr = maxerr.max(delta);
                    *x = v.to_array();
                }
                b[fi..fi + 4 * nf].copy_from_slice(bytemuck::cast_slice(&faces));
            } else {
                cad.push(format!("{name}.{mat}"));
            }
        }
    }
    assert!(
        maxerr < cfg["max_axis_m"].as_f64().unwrap() as f32
            && count == num(&cfg["groups"])
            && cad.len() == num(&cfg["preserved"])
            && objects.is_empty(),
        "bad design: err={maxerr} CAD={cad:?} pending={}",
        objects.len()
    );
    fs::write("Plant.glb", file).unwrap();
    let rec = json!({"sculta_eval_and_read_s":solid_s,"assembly_total_s":t.elapsed().as_secs_f64(),"solid_parts":index.len(),"batches":jobs,"objects":count,"max_axis_difference_m":maxerr,"cad_preserved":cad,"triangles":tris,"indices_unchanged":true});
    println!("Verified {rec}");
    fs::write(
        "cache/engineering.json",
        serde_json::to_vec_pretty(&rec).unwrap(),
    )
    .unwrap();
    rec
}

pub type Draw = (usize, glam::Mat4, usize);
pub type Groups = HashMap<String, Mesh>;
pub type Paints = HashMap<String, crate::garden::Paint>;

pub fn draw_nodes(j: &Value) -> Vec<Draw> {
    use glam::{Mat4, Quat};
    fn walk(
        j: &Value,
        i: usize,
        parent: Mat4,
        out: &mut Vec<(usize, Mat4, usize)>,
        seen: &mut [bool],
    ) {
        assert!(!seen[i], "Repeated node or cycle");
        seen[i] = true;
        let node = &j["nodes"][i];
        assert!(
            node["skin"].is_null() && node["extensions"]["EXT_mesh_gpu_instancing"].is_null(),
            "Bake skinned or extension instances into nodes first"
        );
        let local = if node["matrix"].is_array() {
            Mat4::from_cols_array(&array(&node["matrix"], [0.; 16]).map(|x| x as f32))
        } else {
            let v =
                |key: &str, k: f64| Vec3::from_array(array(&node[key], [k; 3]).map(|x| x as f32));
            Mat4::from_scale_rotation_translation(
                v("scale", 1.),
                Quat::from_array(array(&node["rotation"], [0., 0., 0., 1.]).map(|x| x as f32)),
                v("translation", 0.),
            )
        };
        let world = parent * local;
        if let Some(id) = node["mesh"].as_u64() {
            out.push((id as usize, world, i))
        }
        if let Some(kids) = node["children"].as_array() {
            for child in kids {
                walk(j, num(child), world, out, seen);
            }
        }
    }
    let mut seen = vec![false; j["nodes"].as_array().unwrap().len()];
    let mut out = vec![];
    for root in j["scenes"][num(&j["scene"])]["nodes"].as_array().unwrap() {
        walk(j, num(root), Mat4::IDENTITY, &mut out, &mut seen);
    }
    assert!(!out.is_empty());
    out
}
pub fn plant(path: &Path, paints: &mut Paints) -> Groups {
    plant_bytes(fs::read(path).unwrap(), paints)
}

pub(crate) fn plant_bytes(bin: Vec<u8>, paints: &mut Paints) -> Groups {
    let (j, off) = split(&bin);
    let mut groups = Groups::new();
    append(
        &j,
        &bin[off..],
        &draw_nodes(&j),
        paints,
        &mut groups,
        |_, _, _, _| {},
    );
    groups
}

// A GLB with millions of indexed triangles can expand to hundreds of MB
// when split into flat normals and UVs. Stage only one material at a time.
// The layout pass uses the same aliases, node overrides and primitive order.
pub struct Stream {
    bin: Vec<u8>,
    doc: Value,
    offset: usize,
    draws: Vec<Draw>,
    pub sizes: HashMap<String, usize>,
}

impl Stream {
    pub fn document(&self) -> (&Value, &[u8]) {
        (&self.doc, &self.bin[self.offset..])
    }
    pub(crate) fn from_bytes(bin: Vec<u8>, paints: &mut Paints) -> Self {
        let (doc, offset) = split(&bin);
        let draws = draw_nodes(&doc);
        let mut sizes = HashMap::new();
        append_selected(
            &doc,
            &bin[offset..],
            &draws,
            paints,
            &mut Groups::new(),
            |key, count| {
                *sizes.entry(key.to_owned()).or_default() += count;
                false
            },
            |_, _, _, _| {},
        );
        Self {
            bin,
            doc,
            offset,
            draws,
            sizes,
        }
    }

    pub fn expand(&self, name: &str) -> Mesh {
        let size = self.sizes[name];
        let mut groups = Groups::new();
        groups.insert(
            name.to_owned(),
            Mesh {
                v: Vec::with_capacity(size),
                n: Vec::with_capacity(size),
                uv: Vec::with_capacity(size),
                f: Vec::with_capacity(size),
            },
        );
        append_selected(
            &self.doc,
            &self.bin[self.offset..],
            &self.draws,
            &mut Paints::new(),
            &mut groups,
            |key, _| key == name,
            |_, _, _, _| {},
        );
        let mesh = groups.remove(name).unwrap();
        assert_eq!(mesh.v.len(), size);
        mesh
    }
}

// Smooth only shared vertex indices in one primitive. Never merge coincident
// vertices across material seams or average normals across a sharp crease.
// GLB shares vertices to keep the mesh watertight. Split the shading
// normals only in the render buffer, so an adjacent wall cannot round a
// sharp edge. Both CPU proofs and Waterframe use the same corner rule.
pub(crate) fn crease_normals(ids: &[u32], n: usize, point: impl Fn(usize) -> Vec3) -> Vec<Vec3> {
    let mut head = vec![u32::MAX; n];
    let mut prev = Vec::with_capacity(ids.len());
    let mut faces = Vec::with_capacity(ids.len() / 3);
    for (i, tri) in ids.chunks_exact(3).enumerate() {
        let [a, b, c] = [0, 1, 2].map(|j| point(i * 3 + j));
        let area = (b - a).cross(c - a);
        faces.push((area, area.normalize_or_zero()));
        for &v in tri {
            let h = &mut head[v as usize];
            prev.push(*h);
            *h = prev.len() as u32 - 1;
        }
    }
    let limit = 30f32.to_radians().cos();
    ids.iter()
        .enumerate()
        .map(|(i, &v)| {
            let normal = faces[i / 3].1;
            let mut sum = Vec3::ZERO;
            let mut k = head[v as usize];
            // Unusually large fans stay flat instead of quadratic work.
            for _ in 0..64 {
                if k == u32::MAX {
                    return sum.normalize_or(normal);
                }
                let (area, n) = faces[k as usize / 3];
                if n.dot(normal) >= limit {
                    sum += area;
                }
                k = prev[k as usize];
            }
            normal
        })
        .collect()
}

#[test]
fn feature_corners_are_sharp_without_splitting_topology() {
    let p = [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z];
    let ids = [0, 1, 2, 0, 2, 3];
    let n = crease_normals(&ids, 4, |i| p[ids[i] as usize]);
    assert_eq!(n, [Vec3::Z, Vec3::Z, Vec3::Z, Vec3::X, Vec3::X, Vec3::X]);
}

fn smooth(normals: &mut [Vec3], indices: &[u32], n: usize, degrees: f32) {
    assert!(degrees > 0. && degrees <= 90.);
    let limit = degrees.to_radians().cos();
    let mut sums = vec![Vec3::ZERO; n];
    for (&index, &normal) in indices.iter().zip(normals.iter()) {
        sums[index as usize] += normal;
    }
    for (index, normal) in indices.iter().zip(normals.iter_mut()) {
        let avg = sums[*index as usize].normalize_or(*normal);
        if avg.dot(*normal) >= limit {
            *normal = avg;
        }
    }
}

#[test]
fn normals_preserve_sharp_edges_and_separate_indices() {
    let mut n = [
        Vec3::X,
        Vec3::Y,
        Vec3::X,
        Vec3::new(1., 0.2, 0.).normalize(),
        Vec3::Z,
    ];
    smooth(&mut n, &[0, 0, 1, 1, 2], 3, 25.);
    assert_eq!(n[0], Vec3::X);
    assert_eq!(n[1], Vec3::Y);
    assert_eq!(n[2], n[3]);
    assert!(n[2].y > 0.);
    assert_eq!(n[4], Vec3::Z);
}

// Both the cold and incremental paths use the same position, UV and normal arithmetic.
pub fn append(
    j: &Value,
    binary: &[u8],
    draws: &[Draw],
    paints: &mut Paints,
    groups: &mut Groups,
    record: impl FnMut(usize, &str, usize, usize),
) {
    append_selected(j, binary, draws, paints, groups, |_, _| true, record)
}

fn append_selected(
    j: &Value,
    binary: &[u8],
    draws: &[Draw],
    paints: &mut Paints,
    groups: &mut Groups,
    mut selected: impl FnMut(&str, usize) -> bool,
    mut record: impl FnMut(usize, &str, usize, usize),
) {
    assert!(
        j["animations"].is_null()
            && j["buffers"].as_array().unwrap().len() == 1
            && j["buffers"][0]["uri"].is_null(),
        "Expected a single static embedded binary"
    );
    for &(id, world, node_id) in draws {
        let m = &j["meshes"][id];
        for p in m["primitives"].as_array().unwrap() {
            assert!(
                p["mode"].as_u64().unwrap_or(4) == 4 && p["targets"].is_null(),
                "Expected static triangles"
            );
            let mat = if let Some(i) = p["material"].as_u64() {
                &j["materials"][i as usize]
            } else {
                &Value::Null
            };
            let generated = format!("material_{}", p["material"]);
            let src = mat["name"].as_str().unwrap_or(&generated);
            let key = crate::settings::look()["aliases"][src]
                .as_str()
                .unwrap_or(src);
            let node = j["nodes"][node_id]["name"].as_str().unwrap_or("");
            let key = crate::settings::look()["node_materials"][node]
                .as_str()
                .unwrap_or(key);
            let key = crate::settings::look()["surface_overrides"][node][key]
                .as_str()
                .unwrap_or(key);
            let desc = &mat["pbrMetallicRoughness"];
            let gltf = crate::settings::look()["glb_materials"] == true;
            let color =
                array(&desc["baseColorFactor"], [if gltf { 1. } else { 0.5 }; 3]).map(|x| x as f32);
            paints.entry(key.into()).or_insert((
                color,
                desc["roughnessFactor"]
                    .as_f64()
                    .unwrap_or(if gltf { 1. } else { 0.65 }) as f32,
                desc["metallicFactor"]
                    .as_f64()
                    .unwrap_or(if gltf { 1. } else { 0. }) as f32,
                u32::MAX,
            ));
            let pos = &p["attributes"]["POSITION"];
            let index = if p["indices"].is_null() {
                pos
            } else {
                &p["indices"]
            };
            if !selected(key, num(&j["accessors"][num(index)]["count"])) {
                continue;
            }
            let model = groups.entry(key.to_string()).or_default();
            let start = model.v.len();
            let mut v = xyz(j, binary, pos);
            if world != glam::Mat4::IDENTITY {
                for pt in &mut v {
                    *pt = world.transform_point3(*pt);
                }
            }
            let faces = if p["indices"].is_null() {
                (0..v.len() as u32).collect()
            } else {
                idx(j, binary, &p["indices"])
            };
            assert_eq!(faces.len() % 3, 0);
            let binding = &crate::pbr::bindings()[key];
            let embedded = binding["asset"] == "glb:uv0" || binding["projection"] == "uv0";
            let texcoords = embedded.then(|| {
                assert_eq!(src, key, "Embedded PBR needs the original material name");
                let uv = uv0(j, binary, &p["attributes"]["TEXCOORD_0"]);
                assert_eq!(uv.len(), v.len());
                uv
            });
            let projection = if embedded {
                None
            } else {
                crate::pbr::projection(key, node, &v)
            };
            // Use a different horizontal slice for each piece. Keep the splash line tied to grade.
            let damp = crate::settings::look()["pbr"][key]["grade_m"]
                .as_f64()
                .map(|grade| {
                    let h = node
                        .bytes()
                        .fold(2166136261u32, |s, b| (s ^ b as u32).wrapping_mul(16777619));
                    (
                        (h.wrapping_mul(0x9e3779b9) >> 8) as f32 / 16777216.,
                        grade as f32,
                    )
                });
            for face in faces.chunks_exact(3) {
                let [x, y, z] = [0, 1, 2].map(|i| {
                    let p = v[face[i] as usize];
                    Vec3::new(p.x, -p.z, p.y)
                });
                if let Some(uv) = &texcoords {
                    model.flat(x, y, z, [0, 1, 2].map(|i| uv[face[i] as usize]));
                    continue;
                }
                let n = (y - x).cross(z - x).abs();
                let (size, cylinder) = projection.unwrap_or((
                    match key {
                        "tar" => 8.4,
                        "stone" => 3.2,
                        "turf" => 13.65,
                        "rc" => 9.6,
                        _ => 7.7,
                    },
                    None,
                ));
                let mut uv = [x, y, z].map(|w| {
                    if n.z > n.x.max(n.y) {
                        Vec2::new(w.x, w.y) / size
                    } else if let Some((origin, repeats)) = cylinder {
                        crate::pbr::unwrap(w, x, origin, repeats, size)
                    } else {
                        Vec2::new(if n.x > n.y { w.y } else { w.x }, w.z) / size
                    }
                });
                if let Some((offset, grade)) = damp {
                    if n.z <= n.x.max(n.y) {
                        for tex in &mut uv {
                            tex.x += offset;
                            tex.y += 0.073 - grade / size;
                        }
                    } else {
                        for tex in &mut uv {
                            tex.y = 0.28 + tex.y * 0.17;
                        }
                    }
                }
                model.flat(x, y, z, uv);
            }
            // Procedural skins also supply shared normals without a texture set.
            // Preserve explicit smoothing overrides on ordinary materials.
            let degrees = crate::settings::look()["materials"][key]["smooth_deg"].as_f64();
            let skin = (p["extras"]["tuligo_smooth"] == true
                || p["extras"]["tuligo_surface"].is_array())
                && degrees.is_none();
            if p["extras"]["tuligo_crease"] == true && degrees.is_none() {
                let normals = crease_normals(&faces, v.len(), |i| model.v[start + i]);
                model.n[start..].copy_from_slice(&normals);
            } else if (embedded || skin || (gltf && degrees.is_none()))
                && p["attributes"]["NORMAL"].is_u64()
            {
                let normals = xyz(j, binary, &p["attributes"]["NORMAL"]);
                let inv = world.inverse().transpose();
                for (out, index) in model.n[start..].iter_mut().zip(&faces) {
                    let n = inv.transform_vector3(normals[*index as usize]).normalize();
                    assert!(n.is_finite());
                    *out = Vec3::new(n.x, -n.z, n.y);
                }
            } else if let Some(degrees) = degrees {
                smooth(&mut model.n[start..], &faces, v.len(), degrees as f32);
            }
            record(node_id, key, start, model.v.len());
        }
    }
}
