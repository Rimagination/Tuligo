//! Material batches keep the draw count bounded independently of building count.
use super::*;
use image::{Rgb, RgbImage};
const PALETTE: [(&str, [u8; 3]); 33] = [
    ("Pavement", [192, 188, 175]),
    ("Park", [115, 154, 88]),
    ("Water", [65, 139, 158]),
    ("Road", [82, 88, 94]),
    ("Path", [213, 200, 178]),
    ("Roof", [154, 152, 147]),
    ("Bark", [95, 76, 57]),
    ("Leaves", [62, 117, 70]),
    ("LeavesLight", [103, 146, 71]),
    ("LeavesDark", [46, 99, 74]),
    ("Limestone", [234, 229, 211]),
    ("Concrete", [190, 190, 181]),
    ("Sandstone", [214, 191, 156]),
    ("Brick", [169, 114, 88]),
    ("Glass", [131, 164, 183]),
    ("Slate", [104, 111, 118]),
    ("Limestone piers", [255; 3]),
    ("Precast grid", [255; 3]),
    ("Sandstone trim", [255; 3]),
    ("Brick sash", [255; 3]),
    ("Curtain wall", [255; 3]),
    ("Metal fins", [255; 3]),
    ("Street glazing", [255; 3]),
    ("Roof metal", [174, 173, 164]),
    ("Roof shadow", [77, 79, 79]),
    ("Road paint", [226, 223, 209]),
    ("Stone trim", [210, 201, 180]),
    ("Aluminium fins", [142, 154, 161]),
    ("Bronze frames", [75, 68, 56]),
    ("Sandstone ledges", [186, 151, 115]),
    ("Recessed glazing", [94, 119, 139]),
    ("Smoked glazing", [64, 83, 99]),
    ("Entry hardware", [186, 149, 95]),
];
#[derive(Default)]
struct Batch {
    p: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    color: Vec<[f32; 3]>,
    indices: Vec<u32>,
}
impl Batch {
    // Drape emits individual triangles. Ground UVs depend only on position,
    // so exactly coincident vertices with identical normals can share them.
    fn index_ground(&mut self) {
        debug_assert!(self.uv.is_empty() && self.color.is_empty());
        let mut unique = std::collections::HashMap::with_capacity(self.p.len() / 2);
        let mut count = 0;
        let mut mapping = Vec::with_capacity(self.p.len());
        for i in 0..self.p.len() {
            let p = self.p[i];
            let n = self.normals[i];
            let index = unique
                .entry((p.map(f32::to_bits), n.map(f32::to_bits)))
                .or_insert_with(|| {
                    self.p[count] = p;
                    self.normals[count] = n;
                    count += 1;
                    (count - 1) as u32
                });
            mapping.push(*index);
        }
        for index in &mut self.indices {
            *index = mapping[*index as usize]
        }
        self.p.truncate(count);
        self.normals.truncate(count);
    }
}
#[derive(Clone, Copy, Default)]
pub(super) struct Openings {
    pub lod: [usize; 3],
    pub doors: usize,
}
impl Openings {
    pub fn delta(self, prev: Self) -> Option<Value> {
        let [full, shell, atlas] = std::array::from_fn(|i| self.lod[i] - prev.lod[i]);
        let doors = self.doors - prev.doors;
        (full + shell + atlas > 0).then(|| {
            json!({"full":full,"shell":shell,"atlas":atlas,
            "doors":doors,"windows":full+shell-doors})
        })
    }
}
#[derive(Default)]
pub(super) struct Mesh {
    pub atlas: Option<atlas::Library>,
    pub openings: Openings,
    pub forest: trees::Forest,
    batches: BTreeMap<usize, Batch>,
    pub buildings: Vec<Value>,
    pub trim_pieces: usize,
}
fn gltf(p: V) -> [f32; 3] {
    [p.x as f32, p.z as f32, -p.y as f32]
}
impl Mesh {
    pub fn new(atlas: Option<atlas::Library>) -> Self {
        Self {
            atlas,
            ..Self::default()
        }
    }
    pub fn wall(
        &mut self,
        mat: usize,
        corners: [V; 4],
        uv: [P; 4],
        tint: [f32; 3],
        exposure: [f32; 2],
    ) {
        let size = self.batches.get(&mat).map_or(0, |b| b.p.len());
        self.face(mat, &corners, None);
        let Some(b) = self.batches.get_mut(&mat) else {
            return;
        };
        if b.p.len() == size {
            return;
        }
        for (i, st) in uv.iter().enumerate() {
            b.uv.push(st.as_vec2().to_array());
            b.color
                .push(tint.map(|c| (c * exposure[i / 2]).clamp(0., 1.)));
        }
    }
    pub fn roof_cursor(&self) -> usize {
        self.batches.get(&ROOF).map_or(0, |b| b.indices.len() / 3)
    }
    pub fn face(&mut self, mat: usize, points: &[V], uv: Option<[f64; 2]>) {
        let normal = (points[1] - points[0]).cross(points[2] - points[0]);
        if normal.length_squared() < 1e-14 {
            return;
        }
        let n = gltf(normal.normalize());
        let batch = self.batches.entry(mat).or_default();
        let base = batch.p.len() as u32;
        for &p in points {
            batch.p.push(gltf(p));
            batch.normals.push(n)
        }
        if let Some([u, v]) = uv {
            batch.uv.extend([
                [0., v as f32],
                [u as f32, v as f32],
                [u as f32, 0.],
                [0., 0.],
            ])
        }
        for i in 2..points.len() as u32 {
            batch.indices.extend([base, base + i - 1, base + i])
        }
    }
    pub fn encode(
        self,
        mut extras: Value,
        tiled: bool,
        lod: usize,
        shade: Option<&shadow::Map>,
        street: Option<&street::Library>,
    ) -> Result<(Vec<u8>, usize, [f64; 6])> {
        let mut doc = json!({"asset":{"version":"2.0","generator":"Tuligo Geo","copyright":CREDIT},
            "scene":0,"scenes":[{"nodes":[]}],"nodes":[],"meshes":[],"materials":[],"bufferViews":[],"accessors":[]});
        let mut bytes = vec![];
        let mut triangles = 0;
        let mut textures = Vec::new();
        let mut low = V::splat(f64::INFINITY);
        let mut high = V::splat(f64::NEG_INFINITY);
        const SHADOW_MAP: usize = usize::MAX;
        const WINDOWS: usize = usize::MAX - 1;
        for (i, (mat, mut b)) in self.batches.into_iter().enumerate() {
            let (name, c) = PALETTE[mat];
            let color = c.map(|x| (x as f64 / 255.).powf(2.2));
            let mut material = json!({"name":name,"pbrMetallicRoughness":{
                "baseColorFactor":[color[0],color[1],color[2],1.0],"metallicFactor":0.0,
                "roughnessFactor":if matches!(mat,WATER|14|20..=22) {0.33}else{0.83}}});
            if matches!(mat, 30 | 31) {
                material["pbrMetallicRoughness"]["roughnessFactor"] = json!(0.16);
                material["pbrMetallicRoughness"]["metallicFactor"] = json!(0.28);
            }
            if matches!(mat, 27 | 28 | 32) {
                material["pbrMetallicRoughness"]["metallicFactor"] = json!(0.66);
                material["pbrMetallicRoughness"]["roughnessFactor"] = json!(0.36);
            }
            let mut min = V::splat(f64::INFINITY);
            let mut max = -min;
            for &v in &b.p {
                let p = glam::Vec3::from_array(v).as_dvec3();
                min = min.min(p);
                max = max.max(p)
            }
            low = low.min(V::new(min.x, -max.z, min.y));
            high = high.max(V::new(max.x, -min.z, max.y));
            let mut accessor = |data: &[u8], dim: usize, position: bool| {
                let id = doc["accessors"].as_array().unwrap().len();
                let mut a = json!({"bufferView":id,"componentType":if dim==1{5125}else{5126},"count":data.len()/4/dim,
                    "type":(["","SCALAR","VEC2","VEC3"][dim])});
                if position {
                    a["min"] = json!(min.to_array());
                    a["max"] = json!(max.to_array());
                }
                doc["bufferViews"].as_array_mut().unwrap().push(json!({"buffer":0,"byteOffset":bytes.len(),"byteLength":data.len(),"target":if dim==1{34963}else{34962}}));
                bytes.extend_from_slice(data);
                doc["accessors"].as_array_mut().unwrap().push(a);
                id
            };
            let surface = street.filter(|_| matches!(mat, 0 | ROAD | PATH) && shade.is_none());
            if surface.is_some() {
                b.index_ground();
            }
            let pos = accessor(bytemuck::cast_slice(&b.p), 3, true);
            let normal = accessor(bytemuck::cast_slice(&b.normals), 3, false);
            let idx = accessor(bytemuck::cast_slice(&b.indices), 1, false);
            triangles += b.indices.len() / 3;
            let mut attrs = json!({"POSITION":pos,"NORMAL":normal});
            let ground = matches!(mat, 0..=4 | 25);
            if let Some(map) = shade.filter(|_| ground) {
                b.uv = b.p.iter().map(|&p| map.uv(p)).collect();
            } else if let Some(lib) = surface {
                b.uv = b.p.iter().map(|&p| lib.uv(p, mat)).collect();
                material["pbrMetallicRoughness"]["baseColorFactor"] = json!([1., 1., 1., 1.]);
            }
            if !b.uv.is_empty() {
                if b.uv.len() != b.p.len() {
                    return Err(format!("Missing UVs for {name}"));
                }
                attrs["TEXCOORD_0"] = json!(accessor(bytemuck::cast_slice(&b.uv), 2, false));
                let key = if ground && shade.is_some() {
                    SHADOW_MAP
                } else if surface.is_some() && mat == PATH {
                    0 // Footways and the pavement below share a world-aligned sheet.
                } else if mat >= 16 || surface.is_some() {
                    mat
                } else {
                    WINDOWS
                };
                let mut texture = |channel: usize| {
                    let index = textures
                        .iter()
                        .position(|&m| m == (key, channel))
                        .unwrap_or_else(|| {
                            textures.push((key, channel));
                            textures.len() - 1
                        });
                    json!({"index":index})
                };
                material["pbrMetallicRoughness"]["baseColorTexture"] = texture(0);
                let facade = self.atlas.as_ref().filter(|_| (16..=22).contains(&key));
                if facade.is_some() || surface.is_some() {
                    let pbr = &mut material["pbrMetallicRoughness"];
                    pbr["metallicRoughnessTexture"] = texture(1);
                    pbr["roughnessFactor"] = json!(1.0);
                    pbr["metallicFactor"] = json!(1.0);
                    if surface.is_some() || facade.is_some_and(|a| a.detailed) {
                        material["normalTexture"] = texture(2);
                    }
                }
            }
            if !b.color.is_empty() {
                if b.color.len() != b.p.len() {
                    return Err(format!("Missing colors for {name}"));
                }
                attrs["COLOR_0"] = json!(accessor(bytemuck::cast_slice(&b.color), 3, false));
            }
            doc["materials"].as_array_mut().unwrap().push(material);
            doc["meshes"]
                .as_array_mut()
                .unwrap()
                .push(json!({"primitives":[{"attributes":attrs,"indices":idx,"material":i}]}));
            doc["nodes"]
                .as_array_mut()
                .unwrap()
                .push(json!({"name":name,"mesh":i}));
            doc["scenes"][0]["nodes"]
                .as_array_mut()
                .unwrap()
                .push(json!(i));
        }
        if !textures.is_empty() {
            doc["textures"] = json!([]);
            doc["images"] = json!([]);
        }
        for (i, (key, channel)) in textures.into_iter().enumerate() {
            let mut mime = "image/png";
            let sheet = if let Some(lib) = street.filter(|_| matches!(key, 0 | ROAD)) {
                Some((
                    lib.data(key, channel),
                    street::Library::filename(key, channel),
                ))
            } else {
                self.atlas
                    .as_ref()
                    .filter(|_| (16..=22).contains(&key))
                    .map(|lib| (lib.data(key, channel), atlas::Atlas::filename(key, channel)))
            };
            let tex = if let Some((data, file)) = sheet {
                if tiled {
                    doc["images"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!({"uri":file}));
                    doc["textures"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!({"source":i}));
                    continue;
                }
                if channel != 1 {
                    mime = "image/jpeg";
                }
                data
            } else if key == SHADOW_MAP {
                doc["samplers"] =
                    json!([{"wrapS":33071,"wrapT":33071,"magFilter":9729,"minFilter":9987}]);
                shade.unwrap().png.as_slice()
            } else if key == WINDOWS {
                windows()?
            } else {
                facade::texture(key)?
            };
            bytes.resize(bytes.len().next_multiple_of(4), 0);
            let id = doc["bufferViews"].as_array().unwrap().len();
            doc["bufferViews"]
                .as_array_mut()
                .unwrap()
                .push(json!({"buffer":0,"byteOffset":bytes.len(),"byteLength":tex.len()}));
            bytes.extend_from_slice(&tex);
            doc["images"]
                .as_array_mut()
                .unwrap()
                .push(json!({"mimeType":mime,"bufferView":id}));
            doc["textures"]
                .as_array_mut()
                .unwrap()
                .push(json!({"source":i}));
            if key == SHADOW_MAP {
                doc["textures"][i]["sampler"] = json!(0);
            }
        }
        triangles += self
            .forest
            .encode(&mut doc, &mut bytes, tiled, lod, &mut low, &mut high);
        doc["buffers"] = json!([{"byteLength":bytes.len()}]);
        if let Some(counts) = self.openings.delta(Openings::default()) {
            extras["facade_openings"] = counts;
        }
        if self.trim_pieces > 0 {
            extras["inferred_trim_pieces"] = json!(self.trim_pieces);
        }
        extras["buildings"] = json!(self.buildings);
        doc["extras"] = extras;
        Ok((
            geometry::pack(&doc, &bytes)?,
            triangles,
            [low.x, low.y, low.z, high.x, high.y, high.z],
        ))
    }
}
#[test]
fn shared_ground_preserves_corners_and_hard_normals() {
    let mut m = Mesh::default();
    m.face(ROAD, &[V::ZERO, V::X, V::Y], None);
    m.face(ROAD, &[V::ZERO, V::X, V::Y], None);
    m.face(ROAD, &[V::ZERO, V::X, V::Z], None);
    let b = m.batches.get_mut(&ROAD).unwrap();
    let corners = |b: &Batch| {
        b.indices
            .iter()
            .map(|&i| (b.p[i as usize], b.normals[i as usize]))
            .collect::<Vec<_>>()
    };
    let original = corners(b);
    b.index_ground();
    assert_eq!(b.p.len(), 6);
    assert_eq!(original, corners(b));
}

// One repeated procedural bay. The pattern is a visual inference, not surveyed.
fn windows() -> Result<&'static [u8]> {
    static PNG: std::sync::OnceLock<Result<Vec<u8>>> = std::sync::OnceLock::new();
    PNG.get_or_init(|| {
        let img = RgbImage::from_fn(32, 32, |x, y| {
            Rgb(if !(4..28).contains(&x) || !(4..26).contains(&y) {
                [250, 249, 245]
            } else if y < 6 || !(6..=25).contains(&x) || y >= 24 || x == 15 || x == 16 {
                [112, 119, 126]
            } else if y < 12 {
                [116, 151, 183]
            } else {
                [88, 116, 142]
            })
        });
        let mut buf = std::io::Cursor::new(Vec::new());
        img.write_to(&mut buf, image::ImageOutputFormat::Png)
            .map_err(error)?;
        Ok(buf.into_inner())
    })
    .as_deref()
    .map_err(Clone::clone)
}
