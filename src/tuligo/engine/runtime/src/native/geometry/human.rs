//! Fitted adult template. Positions are metres, +X forward, +Z up.
//! The same vertex order is used to emit the static mesh and transfer skin weights.
use super::*;
use std::{collections::BTreeMap, io::Read, sync::OnceLock};

const HEIGHT: f64 = 1.78;
const CROWN: f64 = 1.78;

struct Template {
    points: Vec<V>,
    faces: Vec<[usize; 3]>,
    regions: Vec<String>,
    weights: Vec<Value>,
    fingers: BTreeMap<String, V>,
}
fn template() -> &'static Template {
    static DATA: OnceLock<Template> = OnceLock::new();
    DATA.get_or_init(|| {
        let mut raw = Vec::new();
        flate2::read::ZlibDecoder::new(&include_bytes!("hm08.zlib")[..])
            .read_to_end(&mut raw)
            .expect("embedded hm08 data");
        let mut data: Value = serde_json::from_slice(&raw).expect("embedded hm08 JSON");
        let vecs = |k: &str| {
            data[k]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| point(v).unwrap())
                .collect()
        };
        Template {
            points: vecs("points"),
            faces: serde_json::from_value(data["faces"].take()).unwrap(),
            regions: serde_json::from_value(data["zones"].take()).unwrap(),
            weights: serde_json::from_value(data["weights"].take()).unwrap(),
            fingers: data["fingers"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.clone(), point(v).unwrap()))
                .collect(),
        }
    })
}
fn walk() -> Result<Value> {
    serde_json::from_slice(include_bytes!("../walk.json")).map_err(|e| e.to_string())
}
pub(in crate::native) fn example() -> Result<Value> {
    let mut job = walk()?;
    job["model"] = json!({"metres_per_unit":1,"human":{"outfit":"suit","height_m":1.78,"heads":7.12,"build":1.0,"accessories":false,"gloves":true,"background":true}});
    job["rig"] = json!({"human":true});
    Ok(job)
}

#[derive(Clone, Copy, Debug)]
pub(in crate::native) struct Fit {
    pub scale: f64,
    breadth: f64,
    head: f64,
    suit: bool,
    accessories: bool,
    gloves: bool,
    background: bool,
}
impl Fit {
    pub(in crate::native) fn parse(spec: &Value) -> Result<Self> {
        fields(
            spec,
            &[
                "height_m",
                "heads",
                "build",
                "outfit",
                "gloves",
                "accessories",
                "background",
            ],
        )?;
        let range = |k: &str, default: f64, lo: f64, hi: f64| -> Result<f64> {
            let x = scalar(spec, k, default)?;
            if (lo..=hi).contains(&x) {
                Ok(x)
            } else {
                Err(format!("Expected {k} in {lo}..{hi}"))
            }
        };
        let flag = |k: &str, default: bool| {
            spec.get(k)
                .map_or(Some(default), Value::as_bool)
                .ok_or_else(|| format!("Expected boolean {k}"))
        };
        let suit = match spec.get("outfit").map_or(Some("suit"), Value::as_str) {
            Some("suit") => true,
            Some("sport") => false,
            _ => return Err("Choose suit or sport".into()),
        };
        Ok(Self {
            scale: range("height_m", HEIGHT, 1.45, 2.12)? / HEIGHT,
            breadth: range("build", 1., 0.86, 1.18)?,
            head: 7.12 / range("heads", 7.12, 6.65, 8.05)?,
            suit,
            accessories: flag("accessories", false)?,
            gloves: flag("gloves", suit)?,
            background: flag("background", false)?,
        })
    }
    fn head_point(&self, p: V) -> V {
        (V::Z * CROWN + (p - V::Z * CROWN) * self.head) * self.scale
    }
    fn body(&self, p: V) -> V {
        let t = ((p.z - 1.45) / 0.09).clamp(0., 1.);
        let shoulder = ((p.z - 0.59) / 0.18).clamp(0., 1.);
        let width = 1. + (self.breadth - 1.) * shoulder;
        let depth = 1. + (width - 1.) * (1. - ((p.y.abs() - 0.12) / 0.068).clamp(0., 1.));
        let trunk = V::new(p.x * depth, p.y * width, p.z) * self.scale;
        trunk.lerp(self.head_point(p), t * t * (3. - 2. * t))
    }
    // Joint fitting follows the same width and crown anchors as the mesh.
    pub(in crate::native) fn pivot(&self, name: &str, p: V) -> V {
        if name == "head" {
            self.head_point(p)
        } else if name.starts_with("upper_arm.")
            || name.starts_with("forearm.")
            || name.starts_with("hand.")
        {
            V::new(p.x, p.y * self.breadth, p.z) * self.scale
        } else {
            p * self.scale
        }
    }
    pub(in crate::native) fn fingers(&self) -> impl Iterator<Item = (String, String, V)> + '_ {
        template().fingers.iter().map(|(name, p)| {
            let (digit, rest) = name.split_once('-').unwrap();
            let (level, side) = rest.split_once('.').unwrap();
            let parent = match level {
                "1" => format!("hand.{side}"),
                "2" => format!("{digit}-1.{side}"),
                _ => format!("{digit}-2.{side}"),
            };
            (name.clone(), parent, self.body(*p))
        })
    }
    fn visible(&self, name: &str) -> bool {
        !self.suit || matches!(name, "Face" | "Lips" | "Hair" | "Hand.L" | "Hand.R")
    }
    fn regions(&self) -> BTreeMap<String, Region> {
        let data = template();
        let mut regions = BTreeMap::<String, Region>::new();
        for (&tri, zone) in data.faces.iter().zip(&data.regions) {
            if !self.visible(zone) {
                continue;
            }
            let r = regions.entry(zone.clone()).or_default();
            let indices = tri.map(|v| r.index(v));
            r.triangles.extend(indices);
        }
        regions
    }
    fn apparel(&self) -> Result<(Value, Value)> {
        let mut job = walk()?;
        let mut model = job["model"].take();
        let mut rig = job["rig"].take();
        let mut keep = HashSet::new();
        model["parts"].as_array_mut().unwrap().retain(|part| {
            let name = part["name"].as_str().unwrap();
            if rig["bindings"].get(name).is_none() {
                return self.background;
            }
            let keep_part = match name.split(['.', '-']).next().unwrap() {
                "Neck" | "Face" | "Nose" | "Mouth" | "Hair" | "Palm" | "Thumb" => false,
                _ if ["Ear", "Temple", "Finger"]
                    .iter()
                    .any(|k| name.starts_with(k)) =>
                {
                    false
                }
                _ if accessory(name) => self.accessories,
                _ => self.suit,
            };
            if keep_part {
                keep.insert(name.to_owned());
            }
            keep_part
        });
        rig["bindings"]
            .as_object_mut()
            .unwrap()
            .retain(|k, _| keep.contains(k));
        Ok((model, rig))
    }
    pub(in crate::native) fn fit_gait(&self, gait: &mut Value) -> Result<()> {
        if !gait.is_object() {
            return Err("Expected a gait object".into());
        }
        if !self.suit {
            let t = template();
            let feet = self.regions();
            let profile: Vec<_> = feet["Foot.L"]
                .original
                .iter()
                .map(|&i| [t.points[i].x, t.points[i].z])
                .collect();
            gait["sole_profile"] = json!(profile);
        }
        Ok(())
    }
    pub(in crate::native) fn rig(&self, gait: bool) -> Result<Value> {
        let (_, mut rig) = self.apparel()?;
        if !gait {
            rig.as_object_mut().unwrap().remove("soles");
        } else if !self.suit {
            rig["soles"] = json!({"L":["Foot.L"],"R":["Foot.R"],"tolerance_m":0.001});
        }
        for (zone, r) in self.regions() {
            let rows: Vec<_> = r
                .original
                .iter()
                .map(|&id| &template().weights[id])
                .collect();
            rig["bindings"][zone] = json!({"weights":rows});
        }
        rig["bindings"]["Eye.*"] = json!("head");
        rig["bindings"]["Brow.*"] = json!("head");
        for spec in rig["bindings"].as_object_mut().unwrap().values_mut() {
            if let Some(d) = spec["blend_m"].as_f64() {
                spec["blend_m"] = json!(d * self.scale);
            }
        }
        Ok(rig)
    }
}
fn accessory(name: &str) -> bool {
    [
        "Whisker", "Glasses", "Rim", "Tint", "Bridge", "Brim", "Homburg", "Ribbon",
    ]
    .iter()
    .any(|k| name.starts_with(k))
}
#[derive(Default)]
struct Region {
    original: Vec<usize>,
    local: HashMap<usize, u32>,
    triangles: Vec<u32>,
}
impl Region {
    fn index(&mut self, i: usize) -> u32 {
        *self.local.entry(i).or_insert_with(|| {
            self.original.push(i);
            (self.original.len() - 1) as u32
        })
    }
}

// Trace from the front of the template to place brows on the curved forehead.
fn front(y: f64, z: f64) -> f64 {
    let t = template();
    let mut near = 0_f64;
    for f in &t.faces {
        if t.points[f[0]].z < 1.60 {
            continue;
        }
        {
            let [a, b, c] = f.map(|i| t.points[i]);
            let u = b - a;
            let v = c - a;
            let w = V::new(0., y, z) - a;
            let det = u.cross(v).x;
            if det.abs() < 1e-14 {
                continue;
            }
            let s = w.cross(v).x / det;
            let r = u.cross(w).x / det;
            if s >= 0. && r >= 0. && s + r <= 1. {
                near = near.max((a + s * u + r * v).x);
            }
        }
    }
    near
}
fn details() -> Vec<Value> {
    let mut parts = Vec::new();
    for (side, s) in [("L", -1.), ("R", 1.)] {
        let y = s * 0.0323;
        let z = 1.651;
        for (label, mat, center, radii) in [
            ("White", "Sclera", [0.0698, y, z], [0.0153, 0.0156, 0.0153]),
            (
                "Limbus",
                "Limbus",
                [0.0831, y, z],
                [0.0025, 0.00635, 0.00635],
            ),
            ("Iris", "Iris", [0.0837, y, z], [0.0021, 0.0058, 0.0058]),
            ("Pupil", "Pupil", [0.0852, y, z], [0.0008, 0.00265, 0.00265]),
            (
                "Glint",
                "Glint",
                [0.0856, y - 0.0016, z + 0.00185],
                [0.00056; 3],
            ),
        ] {
            let (segments, steps) = match label {
                "White" => (36, 8),
                "Glint" => (12, 3),
                _ => (28, 6),
            };
            parts.push(
                json!({"name":format!("Eye.{label}.{side}"),"kind":"oval","material":mat,
                "origin":center,"params":{"radii":radii,"segments":segments,"steps":steps}}),
            );
        }
        let mut path = Vec::new();
        for j in 0..=18 {
            let a = j as f64 / 18.;
            let y = s * (0.011 + a * 0.046);
            let z = 1.668 + 0.005 * (a * std::f64::consts::PI).sin() - 0.001 * a;
            let r = if j == 0 || j == 18 {
                0.
            } else {
                0.0029 * (1. - a.powi(2))
            };
            path.push([front(y, z) + 0.00018, y, z, r * 0.58, r]);
        }
        parts.push(
            json!({"name":format!("Brow.{side}"),"kind":"organic","material":"Hair",
            "params":{"axis":"path","sections":path,"profile":"bspline","segments":10,"steps":2}}),
        );
    }
    parts
}

pub(super) fn model(recipe: &Value) -> Result<Vec<u8>> {
    fields(recipe, &["human", "metres_per_unit", "materials"])?;
    if number(&recipe["metres_per_unit"])? != 1. {
        return Err("Expected metre units".into());
    }
    let fit = Fit::parse(&recipe["human"])?;
    let (mut base, rig) = fit.apparel()?;
    static DETAILS: OnceLock<Vec<Value>> = OnceLock::new();
    base["parts"]
        .as_array_mut()
        .unwrap()
        .extend_from_slice(DETAILS.get_or_init(details));
    for (name, color, r) in [
        ("Sclera", [0.68, 0.62, 0.55], 0.26),
        ("Limbus", [0.012, 0.014, 0.016], 0.22),
        ("Iris", [0.076, 0.122, 0.105], 0.22),
        ("Pupil", [0.004, 0.003, 0.002], 0.14),
        ("Glint", [0.95, 0.95, 0.95], 0.06),
        ("Lips", [0.43, 0.163, 0.093], 0.48),
    ] {
        base["materials"][name] = json!({"color":color,"roughness":r});
    }
    if let Some(m) = recipe.get("materials") {
        for (k, v) in m.as_object().ok_or("Expected named materials")? {
            if base["materials"].get(k).is_none() {
                return Err(format!("Unknown character material {k}"));
            }
            base["materials"][k] = v.clone();
        }
    }
    let mut out = assemble(&base)?;
    for node in &mut out.nodes {
        let name = string(node, "name")?;
        let detail = name.starts_with("Eye.") || name.starts_with("Brow.");
        if !detail && rig["bindings"].get(name).is_none() {
            continue;
        }
        let origin = vector(node, "translation", V::ZERO)?;
        let head = accessory(name) || detail;
        let mut scale = V::splat(fit.scale);
        let mut shift = V::ZERO;
        if head {
            scale *= fit.head;
            shift.y = CROWN * fit.scale * (1. - fit.head);
            if ["Glasses", "Tint", "Rim", "Bridge", "Whisker"]
                .iter()
                .any(|s| name.starts_with(s))
            {
                shift.x = 0.011 * fit.head * fit.scale;
            }
        } else if !matches!(
            name.split('.').next(),
            Some("Trouser" | "PantSeam" | "Heel" | "Outsole" | "Welt" | "Oxford")
        ) && !name.starts_with("Lace")
        {
            scale.z *= fit.breadth;
            if !name.starts_with("Sleeve") && !name.starts_with("Cuff") {
                scale.x *= fit.breadth;
            }
        }
        node["scale"] = json!(scale.to_array());
        node["translation"] = json!((origin * scale + shift).to_array());
    }
    let t = template();
    let points: Vec<_> = t.points.iter().map(|&p| fit.body(p)).collect();
    // Accumulate on the connected body before material and garment splits.
    let mut normals = vec![V::ZERO; points.len()];
    for &[a, b, c] in &t.faces {
        let normal = (points[b] - points[a]).cross(points[c] - points[a]);
        for v in [a, b, c] {
            normals[v] += normal;
        }
    }
    for normal in &mut normals {
        *normal = normal.try_normalize().ok_or("Singular body normal")?;
    }
    let mut materials = HashMap::new();
    for (name, r) in fit.regions() {
        let mat = match name.as_str() {
            "Hair" => "Hair",
            "Lips" => "Lips",
            "Top" => "Suit",
            "Tights" => "Flannel",
            "Hand.L" | "Hand.R" if fit.gloves => "Gloves",
            _ => "Skin",
        };
        let idx = if let Some(&v) = materials.get(mat) {
            v
        } else {
            let id = out.materials.len();
            out.materials.push(material(mat, &base["materials"][mat])?);
            materials.insert(mat, id);
            id
        };
        let mesh = shapes::Mesh {
            points: r.original.iter().map(|&i| points[i]).collect(),
            indices: r.triangles,
        };
        let ns: Vec<_> = r.original.iter().map(|&i| normals[i]).collect();
        let id = out.mesh(&mesh, &name, idx, &ns)?;
        out.meshes[id]["primitives"][0]["extras"] = json!({"tuligo_smooth":true});
        out.nodes.push(
            json!({"name":name,"mesh":id,"extras":{"aec_id":name,"aec_class":"human",
            "aec_source":"MakeHuman II hm08, fitted in Tuligo","aec_state":"derived"}}),
        );
    }
    out.extras = json!({"tuligo_human":{"template":"hm08-1","parameters":recipe["human"]}});
    out.finish()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn adult_sizes_and_connected_surface() {
        for (height, build, heads) in [(1.45, 0.86, 6.65), (1.78, 1., 7.12), (2.12, 1.18, 8.05)] {
            let form = json!({"height_m":height,"outfit":"sport","build":build,"heads":heads});
            let fit = Fit::parse(&form).unwrap();
            let regions = fit.regions();
            assert_eq!(
                regions
                    .values()
                    .map(|v| v.triangles.len() / 3)
                    .sum::<usize>(),
                template().faces.len()
            );
            for k in ["Hand.L", "Hand.R", "Foot.L", "Foot.R", "Lips", "Face"] {
                assert!(!regions[k].original.is_empty());
            }
            let data = model(&json!({"metres_per_unit":1,"human":form})).unwrap();
            let report = inspect(&data, None).unwrap();
            assert!((report["bounds"]["size_m"][2].as_f64().unwrap() - height).abs() < 1e-5);
        }
        for bad in [
            json!({"height_m":0}),
            json!({"head":8}),
            json!({"outfit":"?"}),
            json!({"build":true}),
        ] {
            assert!(Fit::parse(&bad).is_err());
        }
    }
}
