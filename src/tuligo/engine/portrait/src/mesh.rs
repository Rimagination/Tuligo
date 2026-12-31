//! Static, tightly packed GLB meshes written by the Tuligo portrait scaffold.
use crate::{shape::Cage, Result};
use glam::Vec3 as V;
use serde_json::{json, Value};
use std::path::Path;
fn word(d: &[u8]) -> usize {
    u32::from_le_bytes(d[..4].try_into().unwrap()) as usize
}
fn number(v: &Value) -> Result<usize> {
    Ok(v.as_u64().ok_or("expected unsigned index")? as usize)
}
fn vec3(row: &[u8]) -> V {
    let x = |i| f32::from_le_bytes(row[i..i + 4].try_into().unwrap());
    V::new(x(0), x(4), x(8))
}
fn write3(row: &mut [u8], p: V) {
    for (c, x) in row.chunks_exact_mut(4).zip(p.to_array()) {
        c.copy_from_slice(&x.to_le_bytes())
    }
}

struct Model {
    doc: Value,
    views: Vec<Vec<u8>>,
}
impl Model {
    fn load(path: &Path) -> Result<Self> {
        let raw = std::fs::read(path)?;
        if raw.len() < 28
            || !raw.starts_with(b"glTF\x02\x00\x00\x00")
            || word(&raw[8..]) != raw.len()
        {
            return Err("invalid GLB".into());
        }
        let end = 20 + word(&raw[12..]);
        if end + 8 > raw.len() || &raw[16..20] != b"JSON" || &raw[end + 4..end + 8] != b"BIN\0" {
            return Err("missing JSON/BIN".into());
        }
        let doc: Value = serde_json::from_slice(&raw[20..end])?;
        let blob = &raw[end + 8..];
        let mut views = vec![];
        for v in doc["bufferViews"].as_array().ok_or("no views")? {
            if v.get("byteStride").is_some() || v["buffer"] != 0 {
                return Err("expected tightly packed GLB".into());
            }
            let start = number(&v["byteOffset"])?;
            let len = number(&v["byteLength"])?;
            views.push(
                blob.get(start..start.saturating_add(len))
                    .ok_or("view out of range")?
                    .to_vec(),
            );
        }
        Ok(Self { doc, views })
    }
    fn accessor(&self, id: usize, kind: &str) -> Result<usize> {
        let a = &self.doc["accessors"][id];
        let vi = number(&a["bufferView"])?;
        let count = number(&a["count"])?;
        let size = match kind {
            "VEC2" => 8,
            "VEC3" => 12,
            "VEC4" => 16,
            "SCALAR" => 4,
            _ => return Err("unexpected attribute".into()),
        };
        if a["type"] != kind
            || a["componentType"] != if kind == "SCALAR" { 5125 } else { 5126 }
            || a["byteOffset"].as_u64().unwrap_or(0) != 0
            || a.get("sparse").is_some()
            || vi >= self.views.len()
            || count == 0
            || count.checked_mul(size) != Some(self.views[vi].len())
        {
            return Err(
                "use a fresh Tuligo portrait base with float attributes and u32 indices".into(),
            );
        }
        Ok(vi)
    }
    fn write(mut self, path: &Path) -> Result<()> {
        let mut n = 0;
        for (i, view) in self.views.iter_mut().enumerate() {
            let v = &mut self.doc["bufferViews"][i];
            v["byteLength"] = json!(view.len());
            v["byteOffset"] = json!(n);
            view.resize((view.len() + 3) & !3, 0);
            n += view.len();
        }
        self.doc["buffers"][0]["byteLength"] = json!(n);
        let mut s = serde_json::to_vec(&self.doc)?;
        s.resize((s.len() + 3) & !3, b' ');
        let mut out = Vec::with_capacity(n + s.len() + 28);
        for w in [
            0x46546c67u32,
            2,
            (n + s.len() + 28) as u32,
            s.len() as u32,
            0x4e4f534a,
        ] {
            out.extend(w.to_le_bytes())
        }
        out.extend(s);
        out.extend((n as u32).to_le_bytes());
        out.extend(b"BIN\0");
        for v in self.views {
            out.extend(v)
        }
        std::fs::write(path, out)?;
        Ok(())
    }
    fn process(&mut self, cage: &Cage, lite: bool) -> Result<()> {
        let meshes = self.doc["meshes"].as_array().ok_or("no meshes")?.clone();
        let (mut before, mut after, mut edited) = (0, 0, 0);
        for m in &meshes {
            let name = m["name"].as_str().ok_or("missing mesh name")?;
            let pr = &m["primitives"][0];
            let attr = &pr["attributes"];
            let pid = number(&attr["POSITION"])?;
            let pv = self.accessor(pid, "VEC3")?;
            let iid = number(&pr["indices"])?;
            let iv = self.accessor(iid, "SCALAR")?;
            let count = self.views[pv].len() / 12;
            let mut indices: Vec<usize> = self.views[iv].chunks_exact(4).map(word).collect();
            if indices.len() % 3 != 0 || indices.iter().any(|&i| i >= count) {
                return Err("bad triangle indices".into());
            }
            before += indices.len() / 3;
            if name.starts_with("Face_") || name.starts_with("Neck_") {
                edited += 1;
                let nv = self.accessor(number(&attr["NORMAL"])?, "VEC3")?;
                let tv = attr
                    .get("TANGENT")
                    .map(|v| self.accessor(number(v)?, "VEC4"))
                    .transpose()?;
                if self.views[nv].len() != 12 * count
                    || tv.is_some_and(|v| self.views[v].len() != 16 * count)
                {
                    return Err("bad vertex stream".into());
                }
                for i in 0..count {
                    let off = i * 12;
                    let original = vec3(&self.views[pv][off..]);
                    let normal = vec3(&self.views[nv][off..]);
                    let tangent = tv.map(|id| vec3(&self.views[id][16 * i..]));
                    let (p, n, t) = cage.deform(original, normal, tangent);
                    if !p.is_finite() || !n.is_finite() || t.is_some_and(|v| !v.is_finite()) {
                        return Err("invalid deformation".into());
                    }
                    write3(&mut self.views[pv][off..off + 12], p);
                    write3(&mut self.views[nv][off..off + 12], n);
                    if let (Some(id), Some(t)) = (tv, t) {
                        write3(&mut self.views[id][16 * i..16 * i + 12], t)
                    }
                }
            }
            if lite && (name.starts_with("Loose_strands_") || name.starts_with("Hairline_")) {
                // Thin, independent two-column strips. Retain root, tip and visible
                // bends on BOTH edges. Never collapse across a clump or UV seam.
                let (keep, new_indices) = simplify(&self.views[pv], &indices, 0.00018)?;
                for (key, id) in attr.as_object().ok_or("attributes")? {
                    let dim = match key.as_str() {
                        "POSITION" | "NORMAL" => "VEC3",
                        "TANGENT" => "VEC4",
                        "TEXCOORD_0" => "VEC2",
                        _ => return Err("unexpected stream".into()),
                    };
                    let id = number(id)?;
                    let v = self.accessor(id, dim)?;
                    if number(&self.doc["accessors"][id]["count"])? != count {
                        return Err("mismatched stream length".into());
                    }
                    let width = self.views[v].len() / count;
                    let mut buf = Vec::with_capacity(width * keep.len());
                    for k in &keep {
                        buf.extend(&self.views[v][k * width..(k + 1) * width])
                    }
                    self.views[v] = buf;
                    self.doc["accessors"][id]["count"] = json!(keep.len());
                }
                indices = new_indices;
            }
            let (mut lo, mut hi) = (V::splat(f32::MAX), V::splat(f32::MIN));
            for v in self.views[pv].chunks_exact(12).map(vec3) {
                lo = lo.min(v);
                hi = hi.max(v)
            }
            self.doc["accessors"][pid]["min"] = json!(lo.to_array());
            self.doc["accessors"][pid]["max"] = json!(hi.to_array());
            after += indices.len() / 3;
            if lite && indices.iter().all(|&i| i < 65535) {
                self.doc["accessors"][iid]["componentType"] = json!(5123);
                self.doc["accessors"][iid]["count"] = json!(indices.len());
                self.views[iv] = indices
                    .iter()
                    .flat_map(|&i| (i as u16).to_le_bytes())
                    .collect();
            }
        }
        if edited != 2 {
            return Err("missing calibrated Face/Neck pair".into());
        }
        println!("{before} -> {after} triangles");
        Ok(())
    }
}

fn simplify(pos: &[u8], ix: &[usize], tol: f32) -> Result<(Vec<usize>, Vec<usize>)> {
    let mut keep = vec![];
    let mut tri = vec![];
    let mut start = 0;
    let mut last = 0;
    if ix.len() % 6 != 0 {
        return Err("incomplete strip".into());
    }
    for (k, chunk) in ix.chunks_exact(6).enumerate() {
        let i = chunk[0];
        if chunk != [i, i + 2, i + 1, i + 1, i + 2, i + 3] || i != last {
            return Err("unexpected ribbon topology".into());
        }
        last = i + 2;
        if ix.get(6 * k + 6) == Some(&last) {
            continue;
        }
        let end = last;
        let mut marks = vec![start, end];
        let mut stack = vec![(start, end)];
        while let Some((a, b)) = stack.pop() {
            let mut err = tol * tol;
            let mut mid = 0;
            for j in (a + 2..b).step_by(2) {
                let center = |i: usize| (vec3(&pos[i * 12..]) + vec3(&pos[(i + 1) * 12..])) * 0.5;
                let chord = center(b) - center(a);
                let u = ((center(j) - center(a)).dot(chord) / chord.length_squared().max(1e-18))
                    .clamp(0., 1.);
                for c in 0..2 {
                    let at = |id: usize| vec3(&pos[(id + c) * 12..]);
                    let diff = at(j).distance_squared(at(a).lerp(at(b), u));
                    if diff > err {
                        err = diff;
                        mid = j
                    }
                }
            }
            if mid > 0 {
                marks.push(mid);
                stack.extend([(a, mid), (mid, b)])
            }
        }
        marks.sort_unstable();
        for j in marks {
            let n = keep.len();
            keep.extend([j, j + 1]);
            if j != end {
                tri.extend([n, n + 2, n + 1, n + 1, n + 2, n + 3])
            }
        }
        start = end + 2;
        last = start;
    }
    Ok((keep, tri))
}

#[test]
fn strip_simplification_preserves_separate_roots_tips_and_bends() {
    let mut pos = vec![];
    for (i, h) in [0., 0., 0., 0., 1., 0.].into_iter().enumerate() {
        for y in [0., 1.] {
            let p = V::new(i as f32, y, h);
            pos.extend(p.to_array().into_iter().flat_map(f32::to_le_bytes));
        }
    }
    let indices: Vec<_> = [0, 2, 6, 8]
        .into_iter()
        .flat_map(|i| [i, i + 2, i + 1, i + 1, i + 2, i + 3])
        .collect();
    let (keep, tri) = simplify(&pos, &indices, 0.1).unwrap();
    assert_eq!(keep, vec![0, 1, 4, 5, 6, 7, 8, 9, 10, 11]);
    assert_eq!(tri.len(), 18);
    assert!(tri[..6].iter().all(|&i| i < 4));
    assert!(tri[6..].iter().all(|&i| i >= 4));
}
pub fn apply(input: &Path, profile: &Path, out: &Path, gain: f32, lite: bool) -> Result<()> {
    if input == out || profile == out {
        return Err("use a new output path".into());
    }
    let start = std::time::Instant::now();
    let cage = Cage::new(&serde_json::from_slice(&std::fs::read(profile)?)?, gain)?;
    let mut model = Model::load(input)?;
    model.process(&cage, lite)?;
    let core = start.elapsed();
    model.write(out)?;
    println!(
        "read and deform {:.2} ms, total {:.2} ms",
        core.as_secs_f64() * 1000.,
        start.elapsed().as_secs_f64() * 1000.
    );
    Ok(())
}
