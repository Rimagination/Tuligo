//! Resident static glTF document. An edit is an absolute revision of the original nodes.
use crate::gpu::bytes;
use crate::model::{self, Draw, Groups, Paints};
use serde_json::{json, Value};
use std::{collections::HashMap, fs, io::Write, ops::Range, path::Path};

pub struct Span {
    pub key: String,
    pub dst: usize,
    pub src: Range<usize>,
}
pub struct Patch {
    pub groups: Groups,
    pub spans: Vec<Span>,
}
pub struct Source {
    raw: Vec<u8>,
    off: usize,
    doc: Value,
    originals: HashMap<usize, Value>,
    names: HashMap<String, Option<usize>>,
    draws: Vec<Draw>,
    // All primitives of one node are contiguous within each material.
    layout: HashMap<usize, HashMap<String, Range<usize>>>,
    shadow: Option<Groups>,
    check: bool,
    pub initial_mesh_s: f64,
}

fn xyz(spec: &Value, key: &str, default: f64) -> [f64; 3] {
    let Some(a) = spec.get(key) else {
        return [default; 3];
    };
    let a = a.as_array().expect("Expected three numeric coordinates");
    assert_eq!(a.len(), 3, "Expected three coordinates for {key}");
    std::array::from_fn(|i| a[i].as_f64().expect("Non-numeric transform"))
}

fn transform(node: &mut Value, spec: &Value) {
    assert!(
        node.get("matrix").is_none(),
        "Use a TRS node, not a baked matrix"
    );
    let fields = spec.as_object().expect("Expected transform object");
    assert!(
        !fields.is_empty()
            && fields
                .keys()
                .all(|s| matches!(s.as_str(), "scale" | "offset_m" | "rotation_deg")),
        "Use scale, offset_m or rotation_deg"
    );
    if fields.contains_key("rotation_deg") {
        // Absolute delta from the source, around the node's own origin in parent
        // coordinates. X then Y then Z in Tuligo's Z-up frame, mapped to glTF.
        let [x, y, z] = xyz(spec, "rotation_deg", 0.).map(f64::to_radians);
        let base = glam::DQuat::from_array(model::array(&node["rotation"], [0., 0., 0., 1.]));
        let delta = glam::DQuat::from_rotation_y(z)
            * glam::DQuat::from_rotation_z(-y)
            * glam::DQuat::from_rotation_x(x);
        let q = (delta * base).normalize();
        assert!(q.is_finite(), "Invalid orientation");
        node["rotation"] = json!(q.to_array());
    }
    if fields.contains_key("scale") {
        let [x, y, z] = xyz(spec, "scale", 1.);
        let base = xyz(node, "scale", 1.);
        let scale = [base[0] * x, base[1] * z, base[2] * y];
        assert!(
            [x, y, z].iter().all(|&v| v > 0.)
                && scale
                    .iter()
                    .all(|&v| (v as f32).is_finite() && v as f32 != 0.),
            "Invalid scale"
        );
        node["scale"] = json!(scale);
    }
    if fields.contains_key("offset_m") {
        let [x, y, z] = xyz(spec, "offset_m", 0.);
        let base = xyz(node, "translation", 0.);
        let t = [base[0] + x, base[1] + z, base[2] - y];
        assert!(t.iter().all(|&v| (v as f32).is_finite()), "Invalid offset");
        node["translation"] = json!(t);
    }
}
impl Source {
    pub fn single_span(&self, id: usize) -> Option<(&str, Range<usize>)> {
        let spans = self.layout.get(&id)?;
        if spans.len() != 1 {
            return None;
        }
        let (key, range) = spans.iter().next()?;
        Some((key, range.clone()))
    }
    pub fn geometry(&self) -> (&Value, &[u8], &[Draw]) {
        (&self.doc, &self.raw[self.off..], &self.draws)
    }

    pub fn open(path: &Path, check: bool) -> Self {
        let raw = fs::read(path).unwrap();
        let (doc, off) = model::split(&raw);
        assert_eq!(&raw[off - 4..off], b"BIN\0");
        let draws = model::draw_nodes(&doc);
        let mut names = HashMap::new();
        for (i, n) in doc["nodes"].as_array().unwrap().iter().enumerate() {
            if let Some(name) = n["name"].as_str().filter(|s| !s.is_empty()) {
                names
                    .entry(name.to_owned())
                    .and_modify(|v| *v = None)
                    .or_insert(Some(i));
            }
        }
        Self {
            raw,
            off,
            doc,
            draws,
            names,
            originals: HashMap::new(),
            layout: HashMap::new(),
            shadow: None,
            check,
            initial_mesh_s: 0.,
        }
    }
    pub fn apply(&mut self, edits: &Value) -> Vec<Draw> {
        for (i, original) in self.originals.drain() {
            self.doc["nodes"][i] = original;
        }
        for (name, spec) in edits.as_object().expect("Expected node map") {
            let i = self
                .names
                .get(name)
                .copied()
                .flatten()
                .unwrap_or_else(|| panic!("Unknown or ambiguous node {name}"));
            assert!(
                self.draws.iter().any(|d| d.2 == i),
                "Expected visible mesh node {name}"
            );
            let node = &mut self.doc["nodes"][i];
            self.originals.insert(i, node.clone());
            transform(node, spec);
        }
        let next = model::draw_nodes(&self.doc);
        let mut dirty = Vec::new();
        for (a, b) in self.draws.iter().zip(&next) {
            assert_eq!((a.0, a.2), (b.0, b.2));
            assert!(b.1.is_finite(), "Nonfinite world transform");
            if a.1.to_cols_array().map(f32::to_bits) != b.1.to_cols_array().map(f32::to_bits) {
                dirty.push(*b);
            }
        }
        self.draws = next;
        dirty
    }
    pub fn pose(&mut self, take: &crate::native::rig::Player, frame: usize, dirty: &mut Vec<Draw>) {
        take.deform(frame, &mut self.raw[self.off..])
            .expect("Failed to skin mesh");
        for &node in take.nodes() {
            dirty.push(
                *self
                    .draws
                    .iter()
                    .find(|d| d.2 == node)
                    .expect("Missing rigged mesh"),
            );
        }
    }
    // Private frame protocol. Only Tuligo's own dense, fixed-topology surfaces
    // enter this path. The original GLB on disk remains the rest mesh.
    pub fn update_sheets(&mut self, names: &[String], mut data: &[u8], dirty: &mut Vec<Draw>) {
        for name in names {
            let id = self.names[name].expect("Ambiguous sheet name");
            let draw = self.draws.iter().find(|d| d.2 == id).unwrap();
            let p = &self.doc["meshes"][draw.0]["primitives"][0];
            assert!(p["extras"]["tuligo_surface"].is_array());
            for key in ["POSITION", "NORMAL"] {
                let a = &self.doc["accessors"][p["attributes"][key].as_u64().unwrap() as usize];
                assert_eq!(a["type"], "VEC3");
                assert_eq!(a["componentType"], 5126);
                let view = &self.doc["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
                let start = self.off + view["byteOffset"].as_u64().unwrap() as usize;
                let len = a["count"].as_u64().unwrap() as usize * 12;
                assert_eq!(view["byteLength"], len);
                self.raw[start..start + len].copy_from_slice(&data[..len]);
                data = &data[len..];
            }
            dirty.push(*draw);
        }
        assert!(data.is_empty(), "Unexpected trailing surface vertices");
    }
    pub fn save(&self, path: &Path) {
        let mut out = fs::File::create_new(path).unwrap();
        if self.originals.is_empty() {
            out.write_all(&self.raw).unwrap();
            return;
        }
        let mut header = serde_json::to_vec(&self.doc).unwrap();
        header.resize(header.len().next_multiple_of(4), b' ');
        // Preserve every byte of the binary chunk, including textures, indices and padding.
        let tail = &self.raw[self.off - 8..];
        let len = u32::try_from(20 + header.len() + tail.len()).expect("GLB exceeds 4 GiB");
        for part in [
            &self.raw[..8],
            &len.to_le_bytes(),
            &(header.len() as u32).to_le_bytes(),
            b"JSON",
            &header,
            tail,
        ] {
            out.write_all(part).unwrap();
        }
    }
    pub fn initial(&mut self, paints: &mut Paints) -> Groups {
        let begin = std::time::Instant::now();
        let mut groups = Groups::new();
        let layout = &mut self.layout;
        model::append(
            &self.doc,
            &self.raw[self.off..],
            &self.draws,
            paints,
            &mut groups,
            |id, k, start, end| {
                let r = layout
                    .entry(id)
                    .or_default()
                    .entry(k.into())
                    .or_insert(start..start);
                assert_eq!(r.end, start);
                r.end = end;
            },
        );
        self.initial_mesh_s = begin.elapsed().as_secs_f64();
        if self.check {
            self.shadow = Some(groups.clone());
        }
        groups
    }
    pub fn patch(&mut self, dirty: &[Draw]) -> Patch {
        let mut groups = Groups::new();
        let mut spans = Vec::new();
        let mut written = HashMap::<(usize, String), usize>::new();
        model::append(
            &self.doc,
            &self.raw[self.off..],
            dirty,
            &mut Paints::new(),
            &mut groups,
            |id, k, start, end| {
                let range = &self.layout[&id][k];
                let used = written.entry((id, k.into())).or_default();
                let dst = range.start + *used;
                *used += end - start;
                assert!(range.start + *used <= range.end);
                if start < end {
                    spans.push(Span {
                        key: k.into(),
                        dst,
                        src: start..end,
                    });
                }
            },
        );
        for &(_, _, id) in dirty {
            for (k, range) in &self.layout[&id] {
                assert_eq!(
                    written[&(id, k.clone())],
                    range.len(),
                    "Topology change in {k}"
                );
            }
        }
        if let Some(shadow) = &mut self.shadow {
            for s in &spans {
                let src = &groups[&s.key];
                let dst = shadow.get_mut(&s.key).unwrap();
                let r = s.dst..s.dst + s.src.len();
                dst.v[r.clone()].copy_from_slice(&src.v[s.src.clone()]);
                dst.n[r.clone()].copy_from_slice(&src.n[s.src.clone()]);
                dst.uv[r].copy_from_slice(&src.uv[s.src.clone()]);
            }
        }
        Patch { groups, spans }
    }
    pub fn verify(&self, path: &Path) {
        let saved = self.shadow.as_ref().expect("No mesh mirror");
        let cold = model::plant(path, &mut Paints::new());
        assert_eq!(cold.len(), saved.len());
        for (name, m) in cold {
            let t = &saved[&name];
            assert!(
                bytes(&m.v) == bytes(&t.v)
                    && bytes(&m.n) == bytes(&t.n)
                    && bytes(&m.uv) == bytes(&t.uv)
                    && m.f == t.f,
                "Mesh parity failure: {name}"
            );
        }
    }
}

#[test]
fn rotate_about_local_origin_in_z_up() {
    let mut node = json!({"translation":[1.,2.,3.]});
    transform(&mut node, &json!({"rotation_deg":[0,0,90]}));
    let q = glam::DQuat::from_array(model::array(&node["rotation"], [0.; 4]));
    assert!((q * glam::DVec3::X + glam::DVec3::Z).length() < 1e-10);
    assert_eq!(node["translation"], json!([1., 2., 3.]));
}
#[test]
fn relative_scale_and_z_up_translation() {
    let mut node = json!({"translation":[1,2,3],"scale":[2,3,4]});
    transform(&mut node, &json!({"offset_m":[3,4,5],"scale":[2,3,4]}));
    assert_eq!(node["translation"], json!([4., 7., -1.]));
    assert_eq!(node["scale"], json!([4., 12., 12.]));
}
#[test]
#[should_panic(expected = "Invalid scale")]
fn collapsing_geometry_is_not_supported() {
    transform(&mut json!({}), &json!({"scale":[0,1,1]}));
}
