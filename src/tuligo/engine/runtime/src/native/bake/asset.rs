//! Static scenes are projected in world metres (Z up), then written back
//! in the original node-local GLB coordinates. Atlas seams duplicate only
//! the vertices whose UV differs. Source files are never modified.
use super::*;
use crate::native::geometry::{self, Buffer};
use glam::{DMat3, DMat4, DVec3};
use std::collections::{HashMap, HashSet};

const MAX_FACES: usize = 4_000_000;

fn index(v: &Value) -> Result<usize> {
    v.as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .map(|n| n as usize)
        .ok_or_else(|| "invalid GLB index".into())
}

fn array<'a>(v: &'a Value, key: &str) -> Result<&'a [Value]> {
    match v.get(key) {
        None => Ok(&[]),
        Some(x) => x
            .as_array()
            .map(Vec::as_slice)
            .ok_or_else(|| format!("invalid GLB {key}")),
    }
}

struct Instance {
    node: usize,
    mesh: usize,
    world: DMat4,
}

fn instances(doc: &Value) -> Result<Vec<Instance>> {
    let active = doc.get("scene").map_or(Ok(0), index)?;
    let scene = doc["scenes"]
        .get(active)
        .ok_or("missing active GLB scene")?;
    let mut seen = HashSet::new();
    let mut stack = vec![];
    let mut output = vec![];
    let push = |stack: &mut Vec<(usize, DMat4)>, children: &[Value], world: DMat4| -> Result<()> {
        if stack.len() + children.len() > 100_000 {
            return Err("excessive GLB nodes".into());
        }
        for id in children.iter().rev() {
            stack.push((index(id)?, world));
        }
        Ok(())
    };
    push(&mut stack, array(scene, "nodes")?, DMat4::IDENTITY)?;
    while let Some((id, parent)) = stack.pop() {
        if !seen.insert(id) || seen.len() > 100_000 {
            return Err("cyclic, repeated or excessive GLB nodes".into());
        }
        let n = doc["nodes"].get(id).ok_or("invalid GLB node")?;
        if n.get("skin").is_some()
            || n.get("weights").is_some()
            || n["extensions"].get("EXT_mesh_gpu_instancing").is_some()
        {
            return Err("apply skin, morphs and GPU instancing before baking".into());
        }
        let world = parent * geometry::transform(n)?;
        if !world.as_mat4().is_finite() || !world.inverse().is_finite() {
            return Err("invalid or singular GLB transform".into());
        }
        push(&mut stack, array(n, "children")?, world)?;
        if let Some(v) = n.get("mesh") {
            let mesh = index(v)?;
            if array(&doc["meshes"][mesh], "primitives")?.is_empty() {
                return Err("missing GLB mesh primitives".into());
            }
            output.push(Instance {
                node: id,
                mesh,
                world,
            });
        }
    }
    if output.is_empty() {
        return Err("no static GLB geometry".into());
    }
    Ok(output)
}

fn material(m: &Value, i: usize, selected: &[String]) -> Result<Material> {
    let name = m["name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| format!("material_{i}"));
    let p = &m["pbrMetallicRoughness"];
    let factor = |v: &Value| -> Result<f32> {
        if v.is_null() {
            return Ok(1.);
        }
        v.as_f64()
            .filter(|x| (0.0..=1.0).contains(x))
            .map(|x| x as f32)
            .ok_or_else(|| format!("invalid factor for {name}"))
    };
    if p.get("baseColorFactor").is_some() && array(p, "baseColorFactor")?.len() != 4 {
        return Err(format!("invalid baseColorFactor for {name}"));
    }
    let c = &p["baseColorFactor"];
    let color = Vec3::new(factor(&c[0])?, factor(&c[1])?, factor(&c[2])?);
    let rough = factor(&p["roughnessFactor"])?;
    let metal = factor(&p["metallicFactor"])?;
    Ok(Material {
        selected: selected.is_empty() || selected.contains(&name),
        name,
        color,
        rough,
        metal,
    })
}
fn engineering(v: DVec3) -> Vec3 {
    Vec3::new(v.x as f32, -v.z as f32, v.y as f32)
}

/// A group is a primitive *instance*, not a mesh. Distinct placements can
/// have different occlusion, even when they share the same source geometry.
pub(super) fn decode(data: &[u8], selected: &[String]) -> Result<(Vec<Tri>, Vec<Material>)> {
    let buf = Buffer::parse(data)?;
    let doc = &buf.doc;
    if array(doc, "images")?.iter().any(|v| v.get("uri").is_some()) {
        return Err("embed all GLB textures before baking".into());
    }
    let mut mats = array(doc, "materials")?
        .iter()
        .enumerate()
        .map(|(i, m)| material(m, i, selected))
        .collect::<Result<Vec<_>>>()?;
    let default = mats.len();
    let mut tris = Vec::new();
    let mut used = HashSet::new();
    let mut group = 0;
    for inst in instances(doc)? {
        let normal_matrix = DMat3::from_mat4(inst.world).inverse().transpose();
        let parity = inst.world.determinant().signum() as f32;
        for prim in array(&doc["meshes"][inst.mesh], "primitives")? {
            if prim.get("mode").is_some_and(|v| v != 4)
                || prim.get("targets").is_some()
                || prim.get("extensions").is_some()
            {
                return Err("expected uncompressed static GLB triangles".into());
            }
            let mat = match prim.get("material") {
                Some(v) => {
                    let i = index(v)?;
                    if i >= default {
                        return Err("GLB material index out of range".into());
                    }
                    i
                }
                None => {
                    if mats.len() == default {
                        mats.push(material(&Value::Null, default, selected)?);
                    }
                    default
                }
            };
            if mats[mat].selected {
                if doc["materials"][mat]
                    .get("alphaMode")
                    .is_some_and(|mode| mode != "OPAQUE")
                {
                    return Err(format!(
                        "bake opaque surfaces only; exclude {}",
                        mats[mat].name
                    ));
                }
                used.insert(mat);
            }
            let attrs = &prim["attributes"];
            let pos = buf.accessor(&attrs["POSITION"], 3)?;
            let normals = attrs
                .get("NORMAL")
                .map(|v| buf.accessor(v, 3))
                .transpose()?;
            let uv = attrs
                .get("TEXCOORD_0")
                .map(|v| buf.accessor(v, 2))
                .transpose()?;
            if normals.as_ref().is_some_and(|a| a.count != pos.count)
                || uv.as_ref().is_some_and(|a| a.count != pos.count)
            {
                return Err("GLB normal or UV count mismatch".into());
            }
            let idx = prim
                .get("indices")
                .map(|v| buf.accessor(v, 1))
                .transpose()?;
            let count = idx.as_ref().map_or(pos.count, |a| a.count);
            if count % 3 != 0 || tris.len() + count / 3 > MAX_FACES {
                return Err("invalid or excessive GLB triangle count for baking".into());
            }
            tris.reserve(count / 3);
            for start in (0..count).step_by(3) {
                let ids =
                    [start, start + 1, start + 2].map(|k| idx.as_ref().map_or(k, |a| a.id(k)));
                if ids.iter().any(|&i| i >= pos.count) {
                    return Err("bake index outside POSITION".into());
                }
                let p = ids.map(|i| {
                    engineering(
                        inst.world
                            .transform_point3(Vec3::from_array(pos.values(i)).as_dvec3()),
                    )
                });
                let face = (p[1] - p[0]).cross(p[2] - p[0]) * parity;
                if !p.iter().all(|v| v.is_finite()) || !face.is_finite() {
                    return Err("invalid GLB position".into());
                }
                let fallback = face.normalize_or_zero();
                let n = ids.map(|i| {
                    normals.as_ref().map_or(fallback, |a| {
                        engineering(normal_matrix * Vec3::from_array(a.values(i)).as_dvec3())
                    })
                });
                let uv = uv
                    .as_ref()
                    .map(|a| ids.map(|i| Vec2::from_array(a.values(i))));
                if !n.iter().all(|v| v.is_finite())
                    || uv.is_some_and(|s| s.iter().any(|v| !v.is_finite()))
                {
                    return Err("nonfinite GLB normals or UVs".into());
                }
                tris.push(Tri {
                    p,
                    n: n.map(|v| v.normalize_or(fallback)),
                    uv,
                    mat,
                    group,
                });
            }
            group += 1;
        }
    }
    for name in selected {
        if !used.iter().any(|&i| &mats[i].name == name) {
            return Err(format!("unused or unknown bake material {name}"));
        }
    }
    if used.is_empty() {
        return Err("empty bake material selection".into());
    }
    // Unused slots can remain in source GLBs (including previous atlases).
    // They have no projected surface and must not request texture decoding.
    for (i, m) in mats.iter_mut().enumerate() {
        m.selected = used.contains(&i);
    }
    Ok((tris, mats))
}
// Preserve embedded images, unaffected primitives and inactive resources
// verbatim. New mesh data and textures occupy aligned buffer views.
struct Writer {
    doc: Value,
    bin: Vec<u8>,
}

impl Writer {
    fn push(&mut self, key: &str, value: Value) -> Result<Value> {
        if self.doc.get(key).is_none() {
            self.doc[key] = json!([]);
        }
        let rows = self.doc[key]
            .as_array_mut()
            .ok_or_else(|| format!("invalid GLB {key}"))?;
        let id = json!(rows.len());
        rows.push(value);
        Ok(id)
    }
    fn view(&mut self, data: &[u8]) -> Result<Value> {
        let offset = self.bin.len().next_multiple_of(4);
        if data.is_empty() || offset + data.len() > u32::MAX as usize {
            return Err("invalid baked GLB buffer size".into());
        }
        self.bin.resize(offset, 0);
        self.bin.extend_from_slice(data);
        self.push(
            "bufferViews",
            json!({"buffer":0,"byteOffset":offset,"byteLength":data.len()}),
        )
    }
    fn stream(&mut self, data: &[u8], dim: usize, component: u32) -> Result<Value> {
        let view = self.view(data)?;
        let count = data.len() / (dim * 4);
        let ty = ["", "SCALAR", "VEC2", "VEC3", "VEC4"][dim];
        self.push(
            "accessors",
            json!({"bufferView":view,"componentType":component,"count":count,"type":ty}),
        )
    }
    fn atlas(&mut self, maps: [&[u8]; 3]) -> Result<Value> {
        let sampler = self.push(
            "samplers",
            json!({"wrapS":33071,"wrapT":33071,"minFilter":9729,"magFilter":9729}),
        )?;
        let mut ids = vec![];
        for map in maps {
            if !map.starts_with(b"\x89PNG\r\n\x1a\n") {
                return Err("baked maps must be PNG".into());
            }
            let view = self.view(map)?;
            let source = self.push("images", json!({"bufferView":view,"mimeType":"image/png"}))?;
            ids.push(self.push("textures", json!({"sampler":sampler,"source":source}))?);
        }
        let mut name = "TuligoAtlas".to_owned();
        let labels: HashSet<_> = array(&self.doc, "materials")?
            .iter()
            .filter_map(|m| m["name"].as_str())
            .collect();
        while labels.contains(name.as_str()) {
            name.push('_');
        }
        self.push("materials",json!({"name":name,"doubleSided":true,
            "pbrMetallicRoughness":{"baseColorFactor":[1,1,1,1],"roughnessFactor":1,"metallicFactor":1,
                "baseColorTexture":{"index":ids[0]},"metallicRoughnessTexture":{"index":ids[1]}},
            "normalTexture":{"index":ids[2]},"extras":{"tuligo_baked":true}}))
    }

    fn remap(
        &mut self,
        buf: &Buffer<'_>,
        prim: &mut Value,
        uv: &[[Vec2; 3]],
        material: &Value,
    ) -> Result<()> {
        let attrs = &prim["attributes"];
        let positions = buf.accessor(&attrs["POSITION"], 3)?;
        let idx = prim
            .get("indices")
            .map(|v| buf.accessor(v, 1))
            .transpose()?;
        let count = idx.as_ref().map_or(positions.count, |a| a.count);
        if count != uv.len() * 3 {
            return Err("atlas primitive triangle count mismatch".into());
        }
        // For continuous charts, the old index and attribute streams are
        // still correct. Append only UV0. Limit scratch space to used-size
        // meshes; a huge sparsely indexed primitive is compacted below.
        if positions.count <= count {
            let mut flat = vec![[f32::NAN; 2]; positions.count];
            let mut split = false;
            for (k, t) in uv.iter().flatten().enumerate() {
                let i = idx.as_ref().map_or(k, |a| a.id(k));
                if i >= positions.count {
                    return Err("bake index outside POSITION".into());
                }
                if !t.is_finite() || t.min_element() < 0. || t.max_element() > 1. {
                    return Err("atlas outside unit square".into());
                }
                if !flat[i][0].is_nan() && flat[i] != t.to_array() {
                    split = true;
                    break;
                }
                flat[i] = t.to_array();
            }
            if !split && flat.iter().all(|v| v[0].is_finite()) {
                let fields = prim["attributes"]
                    .as_object_mut()
                    .ok_or("invalid primitive attributes")?;
                fields.remove("COLOR_0");
                fields.remove("TANGENT");
                fields.insert(
                    "TEXCOORD_0".into(),
                    self.stream(bytemuck::cast_slice(&flat), 2, 5126)?,
                );
                prim["material"] = material.clone();
                return Ok(());
            }
        }
        let mut seen = HashMap::new();
        let mut from = Vec::new();
        let mut coords = Vec::new();
        let mut indices = Vec::with_capacity(count);
        for (k, t) in uv.iter().flatten().enumerate() {
            if !t.is_finite() || t.min_element() < 0. || t.max_element() > 1. {
                return Err("atlas outside unit square".into());
            }
            let i = idx.as_ref().map_or(k, |a| a.id(k));
            if i >= positions.count {
                return Err("bake index outside POSITION".into());
            }
            let id = *seen
                .entry((i, t.x.to_bits(), t.y.to_bits()))
                .or_insert_with(|| {
                    let id = from.len() as u32;
                    from.push(i);
                    coords.push(t.to_array());
                    id
                });
            indices.push(id.to_le());
        }
        drop(seen);
        let mut out = json!({});
        for (name, id) in attrs.as_object().ok_or("invalid GLB attributes")? {
            // The atlas owns albedo. UV0 changes also invalidate tangents.
            if matches!(name.as_str(), "TEXCOORD_0" | "TANGENT" | "COLOR_0") {
                continue;
            }
            let dim = match name.as_str() {
                "POSITION" | "NORMAL" => 3,
                "TEXCOORD_1" => 2,
                "_TULIGO_PART" => 1,
                _ => return Err(format!("unsupported baked vertex attribute {name}")),
            };
            let a = buf.accessor(id, if dim == 1 { 0 } else { dim })?;
            if a.count != positions.count {
                return Err(format!("invalid {name} count"));
            }
            let mut values = Vec::with_capacity(from.len() * dim);
            let mut lo = Vec3::splat(f32::INFINITY);
            let mut hi = -lo;
            for &i in &from {
                match dim {
                    1 => values.extend(a.values::<1>(i)),
                    2 => values.extend(a.values::<2>(i)),
                    _ => {
                        let p = Vec3::from_array(a.values(i));
                        lo = lo.min(p);
                        hi = hi.max(p);
                        values.extend(p.to_array());
                    }
                }
            }
            if !values.iter().all(|x| x.is_finite()) {
                return Err(format!("nonfinite {name}"));
            }
            let stream = self.stream(bytemuck::cast_slice(&values), dim, 5126)?;
            if name == "POSITION" {
                let row = &mut self.doc["accessors"][index(&stream)?];
                row["min"] = json!(lo.to_array());
                row["max"] = json!(hi.to_array());
            }
            out[name] = stream;
        }
        out["TEXCOORD_0"] = self.stream(bytemuck::cast_slice(&coords), 2, 5126)?;
        prim["attributes"] = out;
        prim["indices"] = self.stream(bytemuck::cast_slice(&indices), 1, 5125)?;
        prim["material"] = material.clone();
        if let Some(extras) = prim.get_mut("extras").and_then(Value::as_object_mut) {
            extras.remove("tuligo_surface");
        }
        Ok(())
    }
}

pub(super) fn encode(
    data: &[u8],
    tris: &[Tri],
    uv: &[[Vec2; 3]],
    maps: [&[u8]; 3],
) -> Result<Vec<u8>> {
    if tris.is_empty() || tris.len() != uv.len() {
        return Err("expected one atlas triangle per scene triangle".into());
    }
    let buf = Buffer::parse(data)?;
    let mut w = Writer {
        doc: buf.doc.clone(),
        bin: buf.bytes.to_vec(),
    };
    let atlas = w.atlas(maps)?;
    let mut groups = tris.chunk_by(|a, b| a.group == b.group).enumerate();
    let mut cursor = 0;
    let mut baked = HashSet::new();
    let mut meshes = HashSet::new();
    for inst in instances(&buf.doc)? {
        let mut mesh = buf.doc["meshes"][inst.mesh].clone();
        let mut changed = false;
        for prim in mesh["primitives"]
            .as_array_mut()
            .ok_or("invalid GLB mesh")?
        {
            let (id, faces) = groups.next().ok_or("incomplete atlas")?;
            if faces[0].group != id {
                return Err("atlas group order changed".into());
            }
            let coords = &uv[cursor..cursor + faces.len()];
            cursor += faces.len();
            if coords.iter().flatten().all(|p| *p == Vec2::ZERO) {
                continue;
            }
            if let Some(id) = prim.get("material") {
                baked.insert(index(id)?);
            }
            w.remap(&buf, prim, coords, &atlas)?;
            changed = true;
        }
        if changed {
            if meshes.insert(inst.mesh) {
                w.doc["meshes"][inst.mesh] = mesh;
            } else {
                // Each instance sees the same geometry in a different
                // world location. Its UV charts must remain independent.
                let mesh_id = w.push("meshes", mesh)?;
                w.doc["nodes"][inst.node]["mesh"] = mesh_id;
            }
        }
    }
    if meshes.is_empty() || cursor != tris.len() {
        return Err("no selected charts or invalid bake groups".into());
    }
    // Automatic gradient binding cannot refer to superseded slots.
    for i in baked {
        if let Some(obj) = w.doc["materials"][i]
            .get_mut("extras")
            .and_then(Value::as_object_mut)
        {
            obj.remove("tuligo_ramp");
            obj.remove("tuligo_baked");
        }
    }
    // UV seams change vertex counts and topological adjacency.
    if let Some(extras) = w.doc.get_mut("extras").and_then(Value::as_object_mut) {
        extras.remove("tuligo_fusion");
    }
    w.doc["buffers"][0]["byteLength"] = json!(w.bin.len());
    let out = geometry::pack(&w.doc, &w.bin)?;
    geometry::inspect(&out, None)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageEncoder;

    fn square() -> (Value, Vec<u8>) {
        let mut bytes = Vec::new();
        for v in [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::X + Vec3::Y] {
            for f in v.to_array() {
                bytes.extend(f.to_le_bytes());
            }
        }
        bytes.extend([0u8, 1, 2, 1, 3, 2]);
        let doc = json!({"asset":{"version":"2.0"},"scene":0,
            "scenes":[{"nodes":[0]}],"nodes":[
                {"name":"parent","children":[1,2],"translation":[1,2,3]},
                {"name":"left","mesh":0},{"name":"right","mesh":0,"translation":[4,0,0],"scale":[2,1,1]}],
            "meshes":[{"primitives":[
                {"attributes":{"POSITION":0},"indices":1,"material":0},
                {"attributes":{"POSITION":0},"indices":1,"material":1}
            ]}],
            "materials":[{"name":"panel","extras":{"tuligo_ramp":true},"pbrMetallicRoughness":{"baseColorFactor":[0.5,0.4,0.3,1],"roughnessFactor":0.7,"metallicFactor":0.2}},{"name":"holder"}],
            "accessors":[{"bufferView":0,"type":"VEC3","componentType":5126,"count":4,"min":[0,0,0],"max":[1,1,0]},
                {"bufferView":1,"type":"SCALAR","componentType":5121,"count":6}],
            "bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":48},{"buffer":0,"byteOffset":48,"byteLength":6}],
            "buffers":[{"byteLength":bytes.len()}]});
        (doc, bytes)
    }

    fn png() -> Vec<u8> {
        let mut b = Vec::new();
        image::codecs::png::PngEncoder::new(&mut b)
            .write_image(&[50, 100, 150], 1, 1, image::ColorType::Rgb8)
            .unwrap();
        b
    }

    #[test]
    fn nested_instances_split_uv_seams_and_keep_unselected_primitives() {
        let (doc, bin) = square();
        let glb = geometry::pack(&doc, &bin).unwrap();
        let (tris, mats) = decode(&glb, &["panel".into()]).unwrap();
        assert_eq!(tris.len(), 8);
        assert_eq!(tris[0].p[0], Vec3::new(1., -3., 2.));
        assert_eq!(tris[4].p[1], Vec3::new(7., -3., 2.));
        assert_eq!(tris[0].n, [Vec3::NEG_Y; 3]);
        assert!(mats[0].selected && !mats[1].selected);
        assert_eq!(mats[0].rough, 0.7);
        assert_eq!(mats[0].metal, 0.2);
        assert_eq!(mats[0].color, Vec3::new(0.5, 0.4, 0.3));
        let mut uv = vec![[Vec2::ZERO; 3]; 8];
        for k in [0, 1, 4, 5] {
            let offset = Vec2::new(k as f32 * 0.16, 0.);
            uv[k] = [Vec2::ZERO, Vec2::X * 0.1, Vec2::Y * 0.1].map(|p| p + offset);
        }
        let image = png();
        let out = encode(&glb, &tris, &uv, [image.as_slice(); 3]).unwrap();
        let buf = Buffer::parse(&out).unwrap();
        assert_ne!(buf.doc["nodes"][1]["mesh"], buf.doc["nodes"][2]["mesh"]);
        assert_eq!(buf.doc["materials"][2]["extras"]["tuligo_baked"], true);
        assert!(buf.doc["materials"][0]["extras"]
            .get("tuligo_ramp")
            .is_none());
        assert_eq!(
            buf.doc["meshes"][1]["primitives"][1],
            doc["meshes"][0]["primitives"][1]
        );
        let (rebuilt, _) = decode(&out, &["TuligoAtlas".into()]).unwrap();
        for (i, face) in rebuilt.iter().enumerate() {
            assert_eq!(face.p, tris[i].p);
            if i % 4 < 2 {
                assert_eq!(face.uv, Some(uv[i]));
            } else {
                assert_eq!(face.uv, None);
            }
        }
        let maps = crate::pbr::embedded_sources("TuligoAtlas", &buf.doc, buf.bytes).unwrap();
        for map in maps {
            assert_eq!(map.unwrap().bytes, image);
        }
    }

    #[test]
    fn continuous_uv_reuses_geometry_and_skips_stale_slots() {
        let (doc, bin) = square();
        let glb = geometry::pack(&doc, &bin).unwrap();
        let (tris, _) = decode(&glb, &[]).unwrap();
        let uv: Vec<_> = tris
            .iter()
            .enumerate()
            .map(|(i, _)| {
                let chart = (i / 2) as f32;
                let tri = if i % 2 == 0 {
                    [Vec2::ZERO, Vec2::X, Vec2::Y]
                } else {
                    [Vec2::X, Vec2::ONE, Vec2::Y]
                };
                tri.map(|v| Vec2::new((chart + v.x) * 0.25, v.y))
            })
            .collect();
        let image = png();
        let out = encode(&glb, &tris, &uv, [image.as_slice(); 3]).unwrap();
        let buf = Buffer::parse(&out).unwrap();
        let p = &buf.doc["meshes"][0]["primitives"][0];
        assert_eq!(p["indices"], 1);
        assert_eq!(p["attributes"]["POSITION"], 0);
        let (rebuilt, mats) = decode(&out, &[]).unwrap();
        assert_eq!(mats.iter().filter(|m| m.selected).count(), 1);
        for (i, t) in rebuilt.iter().enumerate() {
            assert_eq!(t.uv, Some(uv[i]));
        }
    }

    #[test]
    fn reject_cycles_bad_indices_and_unmatched_slots() {
        let (mut doc, mut raw) = square();
        let clean = geometry::pack(&doc, &raw).unwrap();
        assert!(decode(&clean, &["missing".into()]).is_err());
        raw[49] = 255;
        assert!(decode(&geometry::pack(&doc, &raw).unwrap(), &[]).is_err());
        raw[49] = 1;
        doc["nodes"][1]["children"] = json!([0]);
        assert!(decode(&geometry::pack(&doc, &raw).unwrap(), &[]).is_err());
    }
}
