//! A pair of shared tree prototypes. Only transforms are repeated within each tile.
use super::*;
use glam::Vec3;

pub(super) const PNG: [[&[u8]; 3]; 2] = [
    [
        include_bytes!("trees/0-0.png"),
        include_bytes!("trees/0-1.png"),
        include_bytes!("trees/0-2.png"),
    ],
    [
        include_bytes!("trees/1-0.png"),
        include_bytes!("trees/1-1.png"),
        include_bytes!("trees/1-2.png"),
    ],
];
const STEM: [&[u8]; 2] = [
    include_bytes!("trees/0-stem.bin"),
    include_bytes!("trees/1-stem.bin"),
];
const INSTANCING: &str = "EXT_mesh_gpu_instancing";
pub(super) const BARK: [&[u8]; 2] = [
    include_bytes!("trees/0-bark.jpg"),
    include_bytes!("trees/1-bark.jpg"),
];
pub(super) fn bark_filename(model: usize) -> String {
    format!("canopy-{model}-bark.jpg")
}
pub(super) fn filename(model: usize, lod: usize) -> String {
    format!("canopy-{model}-{lod}.png")
}
pub(super) fn model(a: &Feature) -> usize {
    (a.digest[0] & 1) as usize
}

#[derive(Default)]
struct Group {
    ids: Vec<i64>,
    translation: Vec<[f32; 3]>,
    rotation: Vec<[f32; 4]>,
    scale: Vec<[f32; 3]>,
}
#[derive(Default)]
pub(super) struct Forest([Group; 2]);

fn append(array: &mut Value, entry: Value) -> usize {
    if array.is_null() {
        *array = json!([])
    }
    let a = array.as_array_mut().unwrap();
    a.push(entry);
    a.len() - 1
}
fn view(doc: &mut Value, bin: &mut Vec<u8>, data: &[u8]) -> usize {
    bin.resize(bin.len().next_multiple_of(4), 0);
    let id = append(
        &mut doc["bufferViews"],
        json!({"buffer":0,"byteOffset":bin.len(),"byteLength":data.len()}),
    );
    bin.extend_from_slice(data);
    id
}
fn attribute<const N: usize>(doc: &mut Value, bin: &mut Vec<u8>, data: &[[f32; N]]) -> usize
where
    [f32; N]: bytemuck::Pod,
{
    let id = view(doc, bin, bytemuck::cast_slice(data));
    doc["bufferViews"][id]["target"] = json!(34962);
    append(
        &mut doc["accessors"],
        json!({"bufferView":id,"type":format!("VEC{N}"),"componentType":5126,"count":data.len()}),
    )
}
fn positions(doc: &mut Value, bin: &mut Vec<u8>, p: &[[f32; 3]]) -> usize {
    let id = attribute(doc, bin, p);
    let mut low = Vec3::splat(f32::INFINITY);
    let mut high = -low;
    for &v in p {
        let v = Vec3::from_array(v);
        low = low.min(v);
        high = high.max(v);
    }
    doc["accessors"][id]["min"] = json!(low.to_array());
    doc["accessors"][id]["max"] = json!(high.to_array());
    id
}

// Compute angle-weighted normals across each fork.
// A long narrow face must not dominate the lighting at a fork.
fn stem(doc: &mut Value, bin: &mut Vec<u8>, model: usize, wood: usize) -> Value {
    let mut sums = BTreeMap::new();
    let points = stem_points(model);
    for tri in points.chunks_exact(3) {
        for i in 0..3 {
            let p = tri[i];
            let a = tri[(i + 1) % 3] - p;
            let b = tri[(i + 2) % 3] - p;
            let n = a.cross(b);
            let angle = n.length().atan2(a.dot(b));
            *sums
                .entry(p.to_array().map(f32::to_bits))
                .or_insert(Vec3::ZERO) += n.normalize_or_zero() * angle;
        }
    }
    let mut vertices = BTreeMap::new();
    let mut pos = Vec::new();
    let mut normals = Vec::new();
    let mut uv = Vec::new();
    let mut indices = Vec::new();
    for p in points {
        let key = p.to_array().map(f32::to_bits);
        let index = *vertices.entry(key).or_insert_with(|| {
            pos.push(p.to_array());
            normals.push(sums[&key].normalize_or(Vec3::Y).to_array());
            // Continuous grain across forks, including triangles formed by
            // collapsing a seam of the original atlas. Coordinates are local
            // to the prototype so rotation and instancing cannot slide the bark.
            let across = 0.84 * p.x - 0.54 * p.z;
            let depth = 0.54 * p.x + 0.84 * p.z;
            let u = 0.48 + 10. * across + 0.11 * (23. * depth + 7. * p.y).sin();
            let v = 0.78 - 4.1 * p.y + 0.67 * depth + 0.29 * across;
            uv.push([u, v]);
            (pos.len() - 1) as u16
        });
        indices.push(index);
    }
    let id = view(doc, bin, bytemuck::cast_slice(&indices));
    doc["bufferViews"][id]["target"] = json!(34963);
    let idx = append(
        &mut doc["accessors"],
        json!({"bufferView":id,"type":"SCALAR","componentType":5123,"count":indices.len()}),
    );
    json!({"attributes":{"POSITION":positions(doc,bin,&pos),"NORMAL":attribute(doc,bin,&normals),"TEXCOORD_0":attribute(doc,bin,&uv)},"indices":idx,"material":wood})
}

pub(super) fn stem_points(model: usize) -> &'static [Vec3] {
    static POINTS: std::sync::OnceLock<[Vec<Vec3>; 2]> = std::sync::OnceLock::new();
    &POINTS.get_or_init(|| {
        STEM.map(|data| {
            data.chunks_exact(12)
                .map(|v| {
                    Vec3::from_array(std::array::from_fn(|i| {
                        f32::from_le_bytes(v[i * 4..i * 4 + 4].try_into().unwrap())
                    }))
                })
                .collect()
        })
    })[model]
}

pub(super) fn transform(a: &Feature, height: f32) -> ([f32; 4], [f32; 3]) {
    let half_angle = a.digest[1] as f32 * std::f32::consts::PI / 256.;
    let (s, c) = half_angle.sin_cos();
    let width = height * ([0.73, 0.56][model(a)] + 0.2 * a.digest[2] as f32 / 255.);
    ([0., s, 0., c], [width, height, width])
}
fn prototype(
    doc: &mut Value,
    bin: &mut Vec<u8>,
    model: usize,
    lod: usize,
    tiled: bool,
) -> (usize, usize) {
    let image = if tiled {
        json!({"uri":filename(model,lod)})
    } else {
        json!({"mimeType":"image/png","bufferView":view(doc,bin,PNG[model][lod])})
    };
    let source = append(&mut doc["images"], image);
    let texture = append(&mut doc["textures"], json!({"source":source}));
    let leaves = append(
        &mut doc["materials"],
        json!({"name":format!("Canopy {model}"),
        "doubleSided":true,"alphaMode":"MASK","alphaCutoff":0.28,"extensions":{"KHR_materials_unlit":{}},
        "pbrMetallicRoughness":{"baseColorTexture":{"index":texture},"metallicFactor":0.0}}),
    );
    let cards = crown::layout(model, lod);
    let columns = crown::columns(lod);
    let rows = (cards.len() as u32).div_ceil(columns);
    let mut p = Vec::new();
    let mut uv = Vec::new();
    for (i, c) in cards.iter().enumerate() {
        for (x, y) in [(0., 0.), (1., 0.), (1., 1.), (0., 0.), (1., 1.), (0., 1.)] {
            p.push((c.origin + x * c.right + y * c.down).to_array());
            uv.push([
                ((i as u32 % columns) as f32 + x) / columns as f32,
                ((i as u32 / columns) as f32 + y) / rows as f32,
            ]);
        }
    }
    let mut n = p.len() / 3;
    let mut primitives = vec![
        json!({"attributes":{"POSITION":positions(doc,bin,&p),"TEXCOORD_0":attribute(doc,bin,&uv)},"material":leaves}),
    ];
    if lod == 0 {
        let bark = if tiled {
            json!({"uri":bark_filename(model)})
        } else {
            json!({"mimeType":"image/jpeg","bufferView":view(doc,bin,BARK[model])})
        };
        let bark_source = append(&mut doc["images"], bark);
        let sampler = append(&mut doc["samplers"], json!({"wrapS":33648,"wrapT":33648}));
        let bark_texture = append(
            &mut doc["textures"],
            json!({"source":bark_source,"sampler":sampler}),
        );
        let wood = append(
            &mut doc["materials"],
            json!({"name":"Stem",
                "pbrMetallicRoughness":{"baseColorTexture":{"index":bark_texture},"metallicFactor":0.0,"roughnessFactor":0.95},
                "emissiveTexture":{"index":bark_texture},"emissiveFactor":[0.24,0.26,0.28]}),
        );
        n += STEM[model].len() / 36;
        primitives.push(stem(doc, bin, model, wood));
    }
    let mesh = append(
        &mut doc["meshes"],
        json!({"name":format!("island_tree_0{}",model+1),"primitives":primitives}),
    );
    (mesh, n)
}

impl Forest {
    pub fn add(&mut self, a: &Feature, enu: V, height: f32) {
        let k = model(a);
        let g = &mut self.0[k];
        let (rotation, scale) = transform(a, height);
        g.translation
            .push([enu.x as f32, enu.z as f32, -enu.y as f32]);
        g.rotation.push(rotation);
        g.scale.push(scale);
        g.ids.push(a.id);
    }
    pub fn encode(
        &self,
        doc: &mut Value,
        bin: &mut Vec<u8>,
        tiled: bool,
        lod: usize,
        low: &mut V,
        high: &mut V,
    ) -> usize {
        let mut triangles = 0;
        for (model, g) in self.0.iter().enumerate() {
            if g.ids.is_empty() {
                continue;
            }
            let (mesh, n) = prototype(doc, bin, model, lod, tiled);
            triangles += n * g.ids.len();
            doc["extensionsUsed"] = json!(["KHR_materials_unlit"]);
            for (i, &[x, y, z]) in g.translation.iter().enumerate() {
                // Conservative horizontal envelope for every yaw, including the leaning trunk.
                let origin = V::new(x as f64, -z as f64, y as f64);
                let r = g.scale[i][0] as f64 * 1.2;
                *low = low.min(origin - V::new(r, r, 0.026 * g.scale[i][1] as f64));
                *high = high.max(origin + V::new(r, r, g.scale[i][1] as f64));
            }
            if tiled {
                doc["extensionsUsed"] = json!(["KHR_materials_unlit", INSTANCING]);
                doc["extensionsRequired"] = json!([INSTANCING]);
                let attrs = json!({"TRANSLATION":attribute(doc,bin,&g.translation),"ROTATION":attribute(doc,bin,&g.rotation),"SCALE":attribute(doc,bin,&g.scale)});
                let id = append(
                    &mut doc["nodes"],
                    json!({"name":format!("Trees {model}"),"mesh":mesh,
                    "extensions":{(INSTANCING):{"attributes":attrs}},"extras":{"osm_ids":g.ids}}),
                );
                append(&mut doc["scenes"][0]["nodes"], json!(id));
            } else {
                // Plain GLB stays portable: named nodes share meshes and embedded images.
                for (i, osm) in g.ids.iter().enumerate() {
                    let id = append(
                        &mut doc["nodes"],
                        json!({"name":format!("Tree {osm}"),"mesh":mesh,
                        "translation":g.translation[i],"rotation":g.rotation[i],"scale":g.scale[i]}),
                    );
                    append(&mut doc["scenes"][0]["nodes"], json!(id));
                }
            }
        }
        triangles
    }
}

#[test]
fn baked_stems_are_closed_and_connected() {
    use std::collections::{HashMap, HashSet};
    for data in STEM {
        assert_eq!(data.len() % 36, 0);
        let mut edges = HashSet::new();
        let mut adjacent = HashMap::new();
        for tri in data.chunks_exact(36) {
            let vertices: Vec<_> = tri.chunks_exact(12).collect();
            for j in 0..3 {
                let (a, b) = (vertices[j], vertices[(j + 1) % 3]);
                assert_ne!(a, b);
                assert!(
                    edges.insert((a, b)),
                    "overlapping or misoriented stem faces"
                );
                adjacent.entry(a).or_insert_with(Vec::new).push(b);
            }
        }
        assert!(
            edges.iter().all(|&(a, b)| edges.contains(&(b, a))),
            "open stem edge"
        );
        let mut stack = vec![&data[..12]];
        let mut seen = HashSet::new();
        while let Some(v) = stack.pop() {
            if seen.insert(v) {
                stack.extend(adjacent[v].iter().copied());
            }
        }
        assert_eq!(seen.len(), adjacent.len(), "detached stem fragment");
    }
}
