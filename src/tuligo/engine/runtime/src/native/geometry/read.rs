//! Checked, non-recursive traversal for both reports and the CPU proof renderer.
use super::*;

pub(super) struct Node {
    pub name: String,
    pub bounds: Bounds,
    pub triangles: usize,
    pub extras: Value,
}
#[derive(Default)]
pub(super) struct Scene {
    pub nodes: Vec<Node>,
    pub ports: HashMap<String, V>,
    pub triangles: usize,
}

fn index(v: &Value) -> Result<usize> {
    v.as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .map(|n| n as usize)
        .ok_or_else(|| "invalid GLB index or length".into())
}
fn get<'a>(list: &'a Value, id: &Value) -> Result<&'a Value> {
    list.get(index(id)?)
        .ok_or_else(|| "GLB index out of range".into())
}
fn offset(v: &Value) -> Result<usize> {
    v.get("byteOffset").map_or(Ok(0), index)
}
fn uint(bytes: &[u8], at: usize) -> Result<usize> {
    Ok(u32::from_le_bytes(
        bytes
            .get(at..at + 4)
            .ok_or("truncated GLB")?
            .try_into()
            .unwrap(),
    ) as usize)
}
pub(super) fn document(glb: &[u8]) -> Result<(Value, &[u8])> {
    let Buffer { doc, bytes } = Buffer::parse(glb)?;
    Ok((doc, bytes))
}
pub(in crate::native) fn animated_document(glb: &[u8]) -> Result<(Value, &[u8])> {
    let Buffer { doc, bytes } = Buffer::parse_glb(glb, true)?;
    Ok((doc, bytes))
}
pub(in crate::native) struct Buffer<'a> {
    pub(in crate::native) doc: Value,
    pub(in crate::native) bytes: &'a [u8],
}
pub(in crate::native) struct Accessor<'a> {
    pub(in crate::native) bytes: &'a [u8],
    stride: usize,
    pub(in crate::native) count: usize,
    component: usize,
}
impl<'a> Buffer<'a> {
    pub(in crate::native) fn parse(glb: &'a [u8]) -> Result<Self> {
        Self::parse_glb(glb, false)
    }
    fn parse_glb(glb: &'a [u8], allow_skin: bool) -> Result<Self> {
        if glb.get(..4) != Some(b"glTF")
            || uint(glb, 4)? != 2
            || uint(glb, 8)? != glb.len()
            || glb.get(16..20) != Some(b"JSON")
        {
            return Err("expected GLB 2.0".into());
        }
        let end = 20 + uint(glb, 12)?;
        if end % 4 != 0
            || glb.get(end + 4..end + 8) != Some(b"BIN\0")
            || end + 8 + uint(glb, end)? != glb.len()
        {
            return Err("expected single embedded GLB buffer".into());
        }
        let doc: Value = serde_json::from_slice(&glb[20..end]).map_err(|e| e.to_string())?;
        let buffers = list(&doc["buffers"], 1)?;
        if doc["asset"]["version"] != "2.0" || buffers.len() != 1 || buffers[0].get("uri").is_some()
        {
            return Err("expected embedded GLB 2.0".into());
        }
        if ["skins", "animations", "extensionsRequired"]
            .iter()
            .filter(|&&k| !allow_skin || k == "extensionsRequired")
            .any(|k| {
                doc.get(k)
                    .is_some_and(|v| !v.as_array().is_some_and(Vec::is_empty))
            })
        {
            return Err("bake a static mesh without required extensions first".into());
        }
        let len = index(&buffers[0]["byteLength"])?;
        let bytes = glb[end + 8..].get(..len).ok_or("truncated GLB buffer")?;
        Ok(Self { doc, bytes })
    }
    pub(in crate::native) fn accessor(&self, id: &Value, dim: usize) -> Result<Accessor<'a>> {
        let acc = get(&self.doc["accessors"], id)?;
        let view = get(&self.doc["bufferViews"], &acc["bufferView"])?;
        if acc.get("sparse").is_some()
            || acc.get("normalized").is_some_and(|v| v != false)
            || view.get("buffer").is_some_and(|x| x != 0)
        {
            return Err("unsupported sparse, normalized or external accessor".into());
        }
        let component = index(&acc["componentType"])?;
        let size = match (dim, component, acc["type"].as_str()) {
            (1, 5121, Some("SCALAR")) => 1,
            (1, 5123, Some("SCALAR")) => 2,
            (1, 5125, Some("SCALAR")) => 4,
            (0, 5126, Some("SCALAR")) => 4, // Float attribute, distinct from index streams.
            (4, 5126, Some("VEC4")) => 16,
            (3, 5126, Some("VEC3")) => 12,
            (2, 5126, Some("VEC2")) => 8,
            _ => return Err("unsupported GLB accessor type".into()),
        };
        let count = index(&acc["count"])?;
        let stride = view.get("byteStride").map_or(Ok(size), index)?;
        let start = offset(view)?;
        let len = index(&view["byteLength"])?;
        let bytes = self
            .bytes
            .get(start..start + len)
            .and_then(|v| v.get(offset(acc).ok()?..))
            .ok_or("invalid accessor offset")?;
        if count == 0 || stride < size || stride > 252 || (count - 1) * stride + size > bytes.len()
        {
            return Err("accessor outside buffer view".into());
        }
        Ok(Accessor {
            bytes,
            stride,
            count,
            component,
        })
    }
}
impl Accessor<'_> {
    fn slice(&self, i: usize) -> &[u8] {
        &self.bytes[i * self.stride..]
    }
    pub(in crate::native) fn id(&self, i: usize) -> usize {
        let x = self.slice(i);
        match self.component {
            5121 => x[0] as usize,
            5123 => u16::from_le_bytes(x[..2].try_into().unwrap()) as usize,
            _ => u32::from_le_bytes(x[..4].try_into().unwrap()) as usize,
        }
    }
    pub(in crate::native) fn values<const N: usize>(&self, i: usize) -> [f32; N] {
        let data = self.slice(i);
        std::array::from_fn(|k| f32::from_le_bytes(data[k * 4..k * 4 + 4].try_into().unwrap()))
    }
    fn point(&self, i: usize) -> V {
        V::from_array(self.values(i).map(f64::from))
    }
}

pub(in crate::native) fn transform(node: &Value) -> Result<DMat4> {
    if let Some(m) = node.get("matrix") {
        let raw = array(m)?;
        if raw[3] != 0.
            || raw[7] != 0.
            || raw[11] != 0.
            || raw[15] != 1.
            || ["scale", "rotation", "translation"]
                .iter()
                .any(|k| node.get(k).is_some())
        {
            return Err("invalid GLB node matrix".into());
        }
        return Ok(DMat4::from_cols_array(&raw));
    }
    let q = if let Some(v) = node.get("rotation") {
        let q = DQuat::from_array(array(v)?);
        if (q.length_squared() - 1.).abs() > 1e-4 {
            return Err("invalid rotation quaternion".into());
        }
        q.normalize()
    } else {
        DQuat::IDENTITY
    };
    Ok(DMat4::from_scale_rotation_translation(
        vector(node, "scale", V::ONE)?,
        q,
        vector(node, "translation", V::ZERO)?,
    ))
}

#[derive(Clone, Copy, Default)]
struct ProofMaterial {
    rgb: [f32; 3],
    id: f32,
    ramp: Option<ramp::Preview>,
}
#[derive(Default)]
pub(super) struct Proof {
    // The fit rasterizer only needs positions, but should still run the
    // renderer's attribute validation on the exported file.
    positions: Option<Vec<[f32; 3]>>,
    pub vertices: Vec<f32>,
    pub materials: Vec<Value>,
    by_material: HashMap<Option<usize>, ProofMaterial>,
}
impl Proof {
    pub(super) fn positions(glb: &[u8]) -> Result<Vec<[f32; 3]>> {
        let mut out = Self {
            positions: Some(Vec::new()),
            ..Self::default()
        };
        scene(glb, Some(&mut out))?;
        Ok(out.positions.unwrap())
    }
    fn material(&mut self, doc: &Value, p: &Value) -> Result<ProofMaterial> {
        let key = p.get("material").map(index).transpose()?;
        if let Some(&entry) = self.by_material.get(&key) {
            return Ok(entry);
        }
        let id = self.materials.len() as f32;
        let mat = if let Some(i) = p.get("material") {
            get(&doc["materials"], i)?
        } else {
            &Value::Null
        };
        let pbr = &mat["pbrMetallicRoughness"];
        let (rgb, metal, rough) = if mat.is_null() {
            ([0.62, 0.66, 0.70], 0., 0.7)
        } else {
            let [r, g, b, _] = pbr.get("baseColorFactor").map_or(Ok([1.; 4]), array)?;
            (
                [r as f32, g as f32, b as f32],
                scalar(pbr, "metallicFactor", 1.)?,
                scalar(pbr, "roughnessFactor", 1.)?,
            )
        };
        let extras = &mat["extras"];
        let ramp = ramp::Preview::read(extras)?;
        let (metal, rough) = if ramp.is_some() {
            (number(&extras["metal"])?, number(&extras["rough"])?)
        } else {
            (metal, rough)
        };
        if !(0.0..=1.0).contains(&metal)
            || !(0.0..=1.0).contains(&rough)
            || rgb.iter().any(|x| !(0.0..=1.0).contains(x))
        {
            return Err("invalid preview material".into());
        }
        self.materials.push(json!({"name":mat["name"].as_str().unwrap_or(""),"metal":metal,"rough":rough,"strength":1.0}));
        let material = ProofMaterial { rgb, id, ramp };
        self.by_material.insert(key, material);
        Ok(material)
    }
}

fn engineering(v: V) -> V {
    V::new(v.x, -v.z, v.y)
}
pub(super) fn scene(glb: &[u8], proof: Option<&mut Proof>) -> Result<Scene> {
    traverse(glb, proof, None)
}
pub(super) fn traverse(
    glb: &[u8],
    mut proof: Option<&mut Proof>,
    mut surfaces: Option<&mut Vec<Vec<[V; 3]>>>,
) -> Result<Scene> {
    let buffer = Buffer::parse(glb)?;
    let doc = &buffer.doc;
    let active = doc.get("scene").map_or(Ok(0), index)?;
    let mut stack = Vec::new();
    let mut seen = HashSet::new();
    let mut out = Scene::default();
    let roots = list(&doc["scenes"][active]["nodes"], 1)?;
    if roots.len() > 100_000 {
        return Err("excessive scene roots".into());
    }
    for root in roots.iter().rev() {
        stack.push((index(root)?, DMat4::IDENTITY));
    }
    while let Some((i, parent)) = stack.pop() {
        let node = doc["nodes"].get(i).ok_or("invalid scene node")?;
        if !seen.insert(i) || seen.len() > 100_000 {
            return Err("cyclic, duplicate or excessive scene nodes".into());
        }
        if node.get("skin").is_some() || node["extensions"].get("EXT_mesh_gpu_instancing").is_some()
        {
            return Err("bake skins and instances first".into());
        }
        let name = node["name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("node_{i}"));
        let m = parent * transform(node)?;
        if !m.is_finite() || !m.as_mat4().is_finite() {
            return Err("nonfinite world matrix".into());
        }
        if out
            .ports
            .insert(name.clone(), engineering(m.w_axis.truncate()))
            .is_some()
        {
            return Err(format!("duplicate node {name}"));
        }
        if let Some(children) = node.get("children") {
            let children = list(children, 0)?;
            if stack.len() + children.len() > 100_000 {
                return Err("excessive scene nodes".into());
            }
            for child in children.iter().rev() {
                stack.push((index(child)?, m));
            }
        }
        let Some(mesh_id) = node.get("mesh") else {
            continue;
        };
        let mesh = get(&doc["meshes"], mesh_id)?;
        let mut bounds = Bounds::new();
        let before = out.triangles;
        let mut triangles = Vec::new();
        for p in list(&mesh["primitives"], 1)? {
            if p.get("mode").is_some_and(|v| v != 4) || p.get("targets").is_some() {
                return Err("expected static triangle primitive".into());
            }
            let attrs = &p["attributes"];
            let pos = buffer.accessor(&attrs["POSITION"], 3)?;
            let idx = p
                .get("indices")
                .map(|id| buffer.accessor(id, 1))
                .transpose()?;
            let count = idx.as_ref().map_or(pos.count, |a| a.count);
            out.triangles += count / 3;
            if count % 3 != 0 || out.triangles > MAX_TRIANGLES {
                return Err("invalid or excessive triangle count".into());
            }
            if surfaces.is_some() && (out.triangles > 2_000_000 || out.nodes.len() >= 4096) {
                return Err(
                    "Split assembly inspection into at most 4096 parts and 2M triangles".into(),
                );
            }
            let attr = |key: &str, dim: usize| -> Result<Option<Accessor<'_>>> {
                if proof.is_none() {
                    return Ok(None);
                }
                let a = attrs
                    .get(key)
                    .map(|v| buffer.accessor(v, dim))
                    .transpose()?;
                if a.as_ref().is_some_and(|x| x.count != pos.count) {
                    return Err("mismatched vertex attributes".into());
                }
                Ok(a)
            };
            let normal = attr("NORMAL", 3)?;
            let uv = attr("TEXCOORD_0", 2)?;
            let normal_matrix = if normal.is_some() {
                if m.determinant() == 0. {
                    return Err("singular normal transform".into());
                }
                glam::DMat3::from_mat4(m).inverse().transpose()
            } else {
                glam::DMat3::IDENTITY
            };
            let material = if let Some(proof) = proof.as_deref_mut() {
                proof.material(doc, p)?
            } else {
                ProofMaterial::default()
            };
            let corners = proof
                .as_deref()
                .filter(|pr| pr.positions.is_none() && p["extras"]["tuligo_crease"] == true)
                .map(|pr| pr.vertices.len());
            for start in (0..count).step_by(3) {
                let ids =
                    [start, start + 1, start + 2].map(|k| idx.as_ref().map_or(k, |a| a.id(k)));
                if ids.iter().any(|&k| k >= pos.count) {
                    return Err("triangle index outside POSITION".into());
                }
                let tri = ids.map(|k| engineering(m.transform_point3(pos.point(k))));
                for v in tri {
                    if !v.as_vec3().is_finite() {
                        return Err("non-finite vertex".into());
                    }
                    bounds.extend(v);
                }
                if surfaces.is_some() {
                    triangles.push(tri);
                }
                if let Some(proof) = proof.as_deref_mut() {
                    let face = (tri[1] - tri[0]).cross(tri[2] - tri[0]).normalize_or_zero();
                    for (i, k) in ids.into_iter().enumerate() {
                        let n = normal.as_ref().map_or(face, |a| {
                            engineering(normal_matrix * a.point(k)).normalize_or(face)
                        });
                        let st = uv.as_ref().map_or([0.; 2], |a| a.values(k));
                        if !n.is_finite() || !st.iter().all(|x| x.is_finite()) {
                            return Err("invalid vertex attributes".into());
                        }
                        if let Some(positions) = &mut proof.positions {
                            positions.push(tri[i].as_vec3().to_array());
                            continue;
                        }
                        proof.vertices.extend(tri[i].as_vec3().to_array());
                        proof.vertices.extend(n.as_vec3().to_array());
                        proof.vertices.extend(st);
                        proof
                            .vertices
                            .extend(material.ramp.map_or(material.rgb, |r| r.sample(st)));
                        proof.vertices.push(material.id);
                    }
                }
            }
            if let (Some(base), Some(proof)) = (corners, proof.as_deref_mut()) {
                let ids: Vec<_> = (0..count)
                    .map(|i| idx.as_ref().map_or(i, |a| a.id(i)) as u32)
                    .collect();
                let data = &mut proof.vertices[base..];
                let normals = crate::model::crease_normals(&ids, pos.count, |i| {
                    glam::Vec3::from_slice(&data[i * 12..])
                });
                for (row, n) in data.chunks_exact_mut(12).zip(normals) {
                    row[3..6].copy_from_slice(&n.to_array());
                }
            }
        }
        if let Some(dst) = surfaces.as_deref_mut() {
            dst.push(triangles);
        }
        out.nodes.push(Node {
            name,
            bounds,
            triangles: out.triangles - before,
            extras: node["extras"].clone(),
        });
    }
    if out.nodes.is_empty() {
        return Err("GLB contains no geometry".into());
    }
    Ok(out)
}
