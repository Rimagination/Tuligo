use super::*;
use geometry::Buffer;
fn array<'a>(v: &'a Value, key: &str) -> Result<&'a [Value]> {
    v[key]
        .as_array()
        .filter(|a| !a.is_empty())
        .map(Vec::as_slice)
        .ok_or_else(|| format!("expected {key} array"))
}
pub(super) fn decode(buf: &Buffer<'_>) -> Result<Vec<Mesh>> {
    let mut result = vec![];
    let doc = &buf.doc;
    if doc
        .get("extensionsUsed")
        .is_some_and(|v| !v.as_array().is_some_and(Vec::is_empty))
        || doc.get("extensions").is_some()
    {
        return Err("bake mesh and material extensions before editing".into());
    }
    let mut vertices = 0;
    let mut triangles = 0;
    for mesh in array(doc, "meshes")? {
        for p in array(mesh, "primitives")? {
            if p.get("mode").is_some_and(|v| v != 4)
                || p.get("targets").is_some()
                || p.get("extensions").is_some()
            {
                return Err("expected static triangle primitives without extensions".into());
            }
            if let Some(id) = p.get("material") {
                if id
                    .as_u64()
                    .and_then(|k| doc["materials"].get(k as usize))
                    .is_none()
                {
                    return Err("invalid material index".into());
                }
            }
            let attrs = &p["attributes"];
            let positions = buf.accessor(&attrs["POSITION"], 3)?;
            let indices = p.get("indices").map(|i| buf.accessor(i, 1)).transpose()?;
            let count = indices.as_ref().map_or(positions.count, |v| v.count);
            vertices += positions.count;
            triangles += count / 3;
            if vertices > 4_000_000 || triangles > 6_000_000 || count % 3 != 0 {
                return Err("invalid or excessive geometry for mesh editing".into());
            }
            let mut m = Mesh::default();
            m.points.reserve_exact(positions.count);
            for i in 0..positions.count {
                let v = V::from_array(positions.values(i).map(f64::from));
                if !v.is_finite() {
                    return Err("nonfinite position".into());
                }
                m.points.push(v);
            }
            for (name, id) in attrs.as_object().ok_or("missing attributes")? {
                let dim = match name.as_str() {
                    "POSITION" => continue,
                    "NORMAL" => 3,
                    "TANGENT" => 4,
                    "_TULIGO_PART" => 1,
                    "TEXCOORD_0" | "TEXCOORD_1" => 2,
                    "COLOR_0" => match doc["accessors"]
                        [id.as_u64().ok_or("invalid color accessor")? as usize]["type"]
                        .as_str()
                    {
                        Some("VEC3") => 3,
                        Some("VEC4") => 4,
                        _ => return Err("unsupported COLOR_0".into()),
                    },
                    _ => return Err(format!("unsupported mesh attribute {name}")),
                };
                let stream = buf.accessor(id, if dim == 1 { 0 } else { dim })?;
                if stream.count != positions.count {
                    return Err("attribute count mismatch".into());
                }
                let mut data = Vec::with_capacity(dim * stream.count);
                for i in 0..stream.count {
                    match dim {
                        1 => data.extend(stream.values::<1>(i)),
                        2 => data.extend(stream.values::<2>(i)),
                        3 => data.extend(stream.values::<3>(i)),
                        _ => data.extend(stream.values::<4>(i)),
                    }
                }
                if !data.iter().all(|x| x.is_finite()) {
                    return Err("nonfinite attribute".into());
                }
                m.attrs.insert(name.clone(), Stream { dim, data });
            }
            m.faces.reserve_exact(count / 3);
            for i in (0..count).step_by(3) {
                let f = [i, i + 1, i + 2].map(|k| indices.as_ref().map_or(k, |a| a.id(k)) as u32);
                if f.iter().any(|&v| v as usize >= positions.count) {
                    return Err("invalid triangle index".into());
                }
                m.faces.push(f);
            }
            result.push(m);
        }
    }
    Ok(result)
}

#[derive(Default)]
struct Writer {
    bytes: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}
impl Writer {
    fn view(&mut self, start: usize) -> Value {
        let i = self.views.len();
        self.views
            .push(json!({"buffer":0,"byteOffset":start,"byteLength":self.bytes.len()-start}));
        self.bytes.resize(self.bytes.len().next_multiple_of(4), 0);
        json!(i)
    }
    fn stream(&mut self, start: usize, dim: usize, component: usize) -> Value {
        let i = self.accessors.len();
        let count = (self.bytes.len() - start) / 4 / dim;
        let view = self.view(start);
        let ty = ["", "SCALAR", "VEC2", "VEC3", "VEC4"][dim];
        self.accessors
            .push(json!({"bufferView":view,"componentType":component,"count":count,"type":ty}));
        json!(i)
    }
    fn append(&mut self, values: &[f32]) {
        for &x in values {
            self.bytes.extend(x.to_le_bytes());
        }
    }
    fn primitive(&mut self, p: &mut Value, m: &Mesh) {
        let active = m.active();
        let mut remap = vec![0u32; active.len()];
        let mut count = 0;
        let mut lo = V::splat(f64::INFINITY);
        let mut hi = -lo;
        let start = self.bytes.len();
        for (i, &v) in m.points.iter().enumerate() {
            if !active[i] {
                continue;
            }
            remap[i] = count;
            count += 1;
            lo = lo.min(v);
            hi = hi.max(v);
            self.append(&v.as_vec3().to_array());
        }
        let attrs = &mut p["attributes"];
        attrs["POSITION"] = self.stream(start, 3, 5126);
        let pos = self.accessors.last_mut().unwrap();
        pos["min"] = json!(lo.to_array());
        pos["max"] = json!(hi.to_array());
        // Respect authored normals, only correcting directions opposed to
        // repaired winding. Flip tangent handedness with the normal.
        let mut reverse = vec![false; active.len()];
        if let Some(normals) = m.attrs.get("NORMAL") {
            let mut sums = vec![V::ZERO; active.len()];
            for &f in &m.faces {
                let n = m.normal(f);
                for v in f {
                    sums[v as usize] += n;
                }
            }
            for (i, s) in sums.into_iter().enumerate() {
                let v = normals.at(i as u32);
                reverse[i] = s.dot(V::new(v[0] as f64, v[1] as f64, v[2] as f64)) < 0.;
            }
        }
        for (name, stream) in &m.attrs {
            let start = self.bytes.len();
            for (i, &keep) in active.iter().enumerate() {
                if !keep {
                    continue;
                }
                let v = stream.at(i as u32);
                if reverse[i] && name == "NORMAL" {
                    self.append(&[-v[0], -v[1], -v[2]]);
                } else if reverse[i] && name == "TANGENT" {
                    self.append(&[v[0], v[1], v[2], -v[3]]);
                } else {
                    self.append(v);
                }
            }
            attrs[name] = self.stream(start, stream.dim, 5126);
        }
        let start = self.bytes.len();
        for &v in m.faces.iter().flatten() {
            self.bytes.extend(remap[v as usize].to_le_bytes());
        }
        p["indices"] = self.stream(start, 1, 5125);
        if let Some(extras) = p.get_mut("extras").and_then(Value::as_object_mut) {
            extras.remove("tuligo_surface");
        }
    }
}

fn index(v: &Value) -> Result<usize> {
    v.as_u64()
        .and_then(|v| u32::try_from(v).ok())
        .map(|v| v as usize)
        .ok_or_else(|| "invalid buffer view".into())
}
pub(super) fn encode(buf: &Buffer<'_>, meshes: &[Mesh]) -> Result<Vec<u8>> {
    encode_iter(buf, meshes.iter())
}
pub(super) fn encode_iter<'m>(
    buf: &Buffer<'_>,
    meshes: impl Iterator<Item = &'m Mesh>,
) -> Result<Vec<u8>> {
    let mut w = Writer::default();
    let mut doc = buf.doc.clone();
    let mut it = meshes;
    for mesh in doc["meshes"].as_array_mut().unwrap() {
        for p in mesh["primitives"].as_array_mut().unwrap() {
            w.primitive(p, it.next().unwrap());
        }
    }
    if let Some(images) = doc.get_mut("images") {
        let mut copied = HashMap::new();
        for image in images.as_array_mut().ok_or("invalid image list")? {
            if image.get("uri").is_some() {
                return Err("embed GLB images before editing".into());
            }
            let id = index(&image["bufferView"])?;
            let view = &buf.doc["bufferViews"][id];
            if view["buffer"] != 0 {
                return Err("expected embedded image".into());
            }
            let off = view.get("byteOffset").map_or(Ok(0), index)?;
            let len = index(&view["byteLength"])?;
            let pixels = buf.bytes.get(off..off + len).ok_or("invalid image view")?;
            image["bufferView"] = copied
                .entry(id)
                .or_insert_with(|| {
                    let start = w.bytes.len();
                    w.bytes.extend(pixels);
                    w.view(start)
                })
                .clone();
        }
    }
    if let Some(extras) = doc.get_mut("extras").and_then(Value::as_object_mut) {
        extras.remove("tuligo_contacts");
        extras.remove("tuligo_fusion");
    }
    doc["accessors"] = Value::Array(w.accessors);
    doc["bufferViews"] = Value::Array(w.views);
    doc["buffers"][0]["byteLength"] = json!(w.bytes.len());
    let data = geometry::pack(&doc, &w.bytes)?;
    geometry::inspect(&data, None)?;
    Ok(data)
}
