//! Bind in metre/Z-up space. All exported data are ordinary glTF Y-up channels.
use super::*;
use geometry::human::Fit;
use glam::{DMat4 as M, DQuat as Q, DVec3 as V, EulerRot};
use glb::{id, list, File};
type Frame = BTreeMap<String, M>;
fn joint_parent(name: &str) -> Option<String> {
    let (key, suffix) = name.split_once('.').map_or((name, ""), |(a, b)| (a, b));
    match key {
        "pelvis" => None,
        "spine" | "thigh" => Some("pelvis".into()),
        "chest" => Some("spine".into()),
        "neck" | "upper_arm" => Some("chest".into()),
        "head" => Some("neck".into()),
        "forearm" => Some(format!("upper_arm.{suffix}")),
        "hand" => Some(format!("forearm.{suffix}")),
        "shin" => Some(format!("thigh.{suffix}")),
        "foot" => Some(format!("shin.{suffix}")),
        _ => None,
    }
}
fn xyz(v: &Value) -> Result<V> {
    let a: [f64; 3] = serde_json::from_value(v.clone()).map_err(error)?;
    let p = V::from_array(a);
    if p.as_vec3().is_finite() {
        Ok(p)
    } else {
        Err("Non-finite joint value".into())
    }
}
fn gltf(m: M) -> M {
    let swap = M::from_cols(
        V::X.extend(0.),
        (-V::Z).extend(0.),
        V::Y.extend(0.),
        glam::DVec4::W,
    );
    swap * m * swap.transpose()
}
struct Skeleton {
    names: Vec<String>,
    parents: Vec<Option<usize>>,
    rest: Vec<M>,
    frames: Vec<Vec<M>>,
    report: Value,
}
impl Skeleton {
    fn solve(config: &Value, video: &Value, keys: &[Value], fit: Option<Fit>) -> Result<Self> {
        let fps = id(&video["fps"])?;
        let count = keys.len();
        let mut parent = BTreeMap::new();
        let (mut rest, motion, mut report) = if let Some(bones) = config.get("bones") {
            if video.get("gait").is_some() {
                return Err("Automatic gait uses the standard biped skeleton".into());
            }
            let mut rest = Frame::new();
            for (name, spec) in bones.as_object().ok_or("Expected bones by name")? {
                fields(spec, &["parent", "pivot_m"])?;
                if let Some(p) = spec.get("parent") {
                    parent.insert(
                        name.clone(),
                        p.as_str().ok_or("Expected parent name")?.to_string(),
                    );
                }
                rest.insert(name.clone(), M::from_translation(xyz(&spec["pivot_m"])?));
            }
            (rest, vec![], Value::Null)
        } else {
            let automatic = video.get("gait");
            if fit.is_some()
                && [
                    "shin",
                    "thigh",
                    "ankle_height",
                    "heel",
                    "toe",
                    "sole_profile",
                ]
                .iter()
                .any(|k| video["gait"].get(k).is_some())
            {
                return Err("The human template sets leg lengths and foot geometry. Set height_m on the model".into());
            }
            let mut gait = automatic.cloned().unwrap_or_else(|| json!({}));
            if let Some(f) = fit {
                f.fit_gait(&mut gait)?;
            }
            let walk = gait::solve(&gait, fps, if automatic.is_some() { count } else { 2 })?;
            for name in walk.rest.keys() {
                if let Some(p) = joint_parent(name) {
                    parent.insert(name.clone(), p);
                }
            }
            if automatic.is_some() {
                (walk.rest, walk.poses, walk.report)
            } else {
                (walk.rest, vec![], Value::Null)
            }
        };
        let original = rest.clone();
        let mut origin = V::ZERO;
        if let Some(profile) = fit {
            for (name, m) in &mut rest {
                *m = M::from_translation(profile.pivot(name, m.w_axis.truncate()));
            }
            for (name, p, pivot) in profile.fingers() {
                parent.insert(name.clone(), p);
                rest.insert(name, M::from_translation(pivot));
            }
            if !report.is_null() {
                origin = xyz(&report["origin_m"])?;
                scale_metrics(&mut report, profile.scale, origin.z);
                report["bones"] = json!(rest.len());
            }
        }
        if !(1..=256).contains(&rest.len())
            || rest.len() * count > 1_000_000
            || rest.keys().any(|s| s.is_empty())
        {
            return Err("Use 1..256 named bones and at most one million joint samples".into());
        }
        let mut names = Vec::new();
        while names.len() < rest.len() {
            let name = rest
                .keys()
                .find(|&n| !names.contains(n) && parent.get(n).is_none_or(|p| names.contains(p)))
                .ok_or("Cycle or missing parent in skeleton")?;
            names.push(name.clone());
        }
        let parents: Vec<_> = names
            .iter()
            .map(|name| {
                parent
                    .get(name)
                    .and_then(|p| names.iter().position(|v| v == p))
            })
            .collect();
        let mut frames = Vec::with_capacity(count);
        for (f, k) in keys.iter().enumerate() {
            let pose = motion.get(f).unwrap_or(&rest);
            let edits = k["joints"].as_object().ok_or("Expected joint map")?;
            if let Some(key) = edits.keys().find(|key| !rest.contains_key(*key)) {
                return Err(format!("Unknown joint {key}"));
            }
            let mut result = Vec::new();
            for (i, name) in names.iter().enumerate() {
                // Finger joints inherit the live wrist and have their own local
                // edits. No per-frame copies of the expanded rest pose are needed.
                let mut local = if let Some(p) = parents[i] {
                    let parent = &names[p];
                    let bind = rest[parent].inverse() * rest[name];
                    if motion.is_empty() || !pose.contains_key(name) {
                        bind
                    } else {
                        let mut local = pose[parent].inverse() * pose[name];
                        if let Some(profile) = fit {
                            let old = original[parent].inverse() * original[name];
                            local.w_axis =
                                bind.w_axis + (local.w_axis - old.w_axis) * profile.scale;
                        }
                        local
                    }
                } else {
                    let mut root = pose[name];
                    if let Some(profile) = fit.filter(|_| !motion.is_empty()) {
                        root.w_axis =
                            (origin + (root.w_axis.truncate() - origin) * profile.scale).extend(1.);
                    }
                    root
                };
                if let Some(edit) = edits.get(name) {
                    fields(edit, &["rotation_deg", "offset_m"])?;
                    let r = edit
                        .get("rotation_deg")
                        .map(xyz)
                        .transpose()?
                        .unwrap_or_default()
                        * std::f64::consts::PI
                        / 180.;
                    let t = edit
                        .get("offset_m")
                        .map(xyz)
                        .transpose()?
                        .unwrap_or_default();
                    local = M::from_translation(t)
                        * local
                        * M::from_quat(Q::from_euler(EulerRot::ZYX, r.z, r.y, r.x));
                }
                if !local.as_mat4().is_finite() {
                    return Err("Invalid joint pose".into());
                }
                result.push(local);
            }
            frames.push(result)
        }
        let rest = names.iter().map(|s| rest[s]).collect();
        Ok(Self {
            names,
            parents,
            rest,
            frames,
            report,
        })
    }
    fn index(&self, key: &str) -> Result<usize> {
        self.names
            .iter()
            .position(|s| s == key)
            .ok_or_else(|| format!("Unknown bone {key}"))
    }
    fn attach(&self, asset: &mut File, fps: usize) -> Result<()> {
        let nodes = asset.doc["nodes"].as_array_mut().unwrap();
        let start = nodes.len();
        let mut roots = Vec::new();
        for (i, name) in self.names.iter().enumerate() {
            if nodes.iter().any(|v| v["name"] == name.as_str()) {
                return Err(format!("Bone name {name} collides with a scene node"));
            }
            let mut m = self.rest[i];
            if let Some(p) = self.parents[i] {
                m = self.rest[p].inverse() * m
            } else {
                roots.push(start + i);
            }
            let mut node = json!({"name":name,"translation":gltf(m).w_axis.truncate().to_array()});
            let kids: Vec<_> = (0..self.names.len())
                .filter(|&k| self.parents[k] == Some(i))
                .map(|k| start + k)
                .collect();
            if !kids.is_empty() {
                node["children"] = json!(kids);
            }
            nodes.push(node);
        }
        let scene = asset.doc["scene"].as_u64().unwrap_or(0) as usize;
        asset.doc["scenes"][scene]["nodes"]
            .as_array_mut()
            .ok_or("Missing root nodes")?
            .extend(roots.iter().map(|i| json!(i)));
        let inverse: Vec<_> = self
            .rest
            .iter()
            .map(|&m| gltf(m.inverse()).as_mat4().to_cols_array())
            .collect();
        let ib = asset.append("MAT4", 5126, &inverse).0;
        asset.doc["skins"] = json!([{"name":"Tuligo","joints":(start..start+self.names.len()).collect::<Vec<_>>(),"inverseBindMatrices":ib}]);
        if roots.len() == 1 {
            asset.doc["skins"][0]["skeleton"] = json!(roots[0])
        }
        let times: Vec<_> = (0..self.frames.len())
            .map(|f| f as f32 / fps as f32)
            .collect();
        let time = asset.append("SCALAR", 5126, &times).0;
        asset.doc["accessors"][time]["min"] = json!([0.]);
        asset.doc["accessors"][time]["max"] = json!([times.last().unwrap()]);
        let mut samplers = Vec::new();
        let mut channels = Vec::new();
        for i in 0..self.names.len() {
            let mut rotations = Vec::new();
            let mut translations = Vec::new();
            let mut last = Q::IDENTITY;
            for f in &self.frames {
                let (_, mut q, p) = gltf(f[i]).to_scale_rotation_translation();
                if q.dot(last) < 0. {
                    q = -q
                }
                rotations.push(q.normalize().as_quat().to_array());
                translations.push(p.as_vec3().to_array());
                last = q;
            }
            for (path, output) in [
                ("translation", asset.append("VEC3", 5126, &translations).0),
                ("rotation", asset.append("VEC4", 5126, &rotations).0),
            ] {
                channels
                    .push(json!({"sampler":samplers.len(),"target":{"node":start+i,"path":path}}));
                samplers.push(json!({"input":time,"output":output,"interpolation":"LINEAR"}));
            }
        }
        asset.doc["animations"] = json!([{"name":"Take","samplers":samplers,"channels":channels}]);
        Ok(())
    }
}
struct Weights {
    ids: [u16; 4],
    values: [f32; 4],
}
impl Weights {
    fn new(items: &[(usize, f64)]) -> Result<Self> {
        let mut w = Self {
            ids: [0; 4],
            values: [0.; 4],
        };
        let sum: f64 = items.iter().map(|x| x.1).sum();
        if !(1..=4).contains(&items.len()) || !sum.is_finite() || sum <= 0. {
            return Err("Expected one to four positive weights".into());
        }
        for (k, &(j, v)) in items.iter().enumerate() {
            if v < 0. {
                return Err("Negative skin weight".into());
            }
            w.ids[k] = j as u16;
            w.values[k] = (v / sum) as f32;
        }
        Ok(w)
    }
}
fn bind(spec: &Value, sk: &Skeleton, points: &[[f32; 3]]) -> Result<Vec<Weights>> {
    if let Some(name) = spec.as_str() {
        let j = sk.index(name)?;
        return points.iter().map(|_| Weights::new(&[(j, 1.)])).collect();
    }
    fields(spec, &["chain", "blend_m", "weights", "auto", "falloff_m"])?;
    if ["chain", "weights", "auto"]
        .iter()
        .filter(|k| spec.get(**k).is_some())
        .count()
        != 1
    {
        return Err("Choose chain, auto or explicit weights".into());
    }
    if let Some(rows) = spec.get("weights") {
        let rows = list(rows)?;
        if rows.len() != points.len() {
            return Err("Supply one weight map per vertex".into());
        }
        return rows
            .iter()
            .map(|row| {
                let mut values = Vec::new();
                for (name, v) in row.as_object().ok_or("Expected a weight map")? {
                    values.push((sk.index(name)?, v.as_f64().ok_or("Non-numeric weight")?))
                }
                Weights::new(&values)
            })
            .collect();
    }
    let position = |i: usize| sk.rest[i].w_axis.truncate();
    let names = |key: &str| -> Result<Vec<usize>> {
        list(&spec[key])?
            .iter()
            .map(|v| sk.index(v.as_str().ok_or("Expected bone name")?))
            .collect()
    };
    let param = |k: &str, default: f64| -> Result<f64> {
        spec.get(k).map_or(Ok(default), |v| {
            v.as_f64()
                .filter(|x| *x >= 1e-5)
                .ok_or(format!("Invalid {k}"))
        })
    };
    let zup = |p: &[f32; 3]| V::new(p[0] as f64, -(p[2] as f64), p[1] as f64);
    if spec.get("chain").is_some() {
        let chain = names("chain")?;
        if chain.windows(2).any(|p| {
            sk.parents[p[1]] != Some(p[0]) || position(p[1]).distance(position(p[0])) < 1e-6
        }) {
            return Err("Use connected bones in parent-to-child order".into());
        }
        let radius = param("blend_m", 0.07)?;
        return points
            .iter()
            .map(|p| {
                let p = zup(p);
                for pair in chain.windows(2) {
                    let [a, b] = [pair[0], pair[1]];
                    let t = (p - position(b)).dot((position(b) - position(a)).normalize()) / radius;
                    if t <= -1. {
                        return Weights::new(&[(a, 1.)]);
                    }
                    if t < 1. {
                        let s = 0.5 + t * 0.5;
                        let w = s * s * (3. - 2. * s);
                        return Weights::new(&[(a, 1. - w), (b, w)]);
                    }
                }
                Weights::new(&[(*chain.last().unwrap(), 1.)])
            })
            .collect();
    }
    let set = if spec["auto"] == true {
        (0..sk.names.len()).collect()
    } else {
        names("auto")?
    };
    let falloff = param("falloff_m", 0.045)?;
    let mut segments = Vec::new();
    for i in set {
        let a = position(i);
        let mut ends: Vec<V> = sk
            .parents
            .iter()
            .enumerate()
            .filter(|(_, p)| **p == Some(i))
            .map(|(k, _)| position(k))
            .collect();
        if ends.is_empty() {
            ends.push(a)
        }
        segments.push((i, a, ends));
    }
    let mut near = Vec::new();
    points
        .iter()
        .map(|p| {
            let p = zup(p);
            near.clear();
            for (i, a, ends) in &segments {
                let d = ends
                    .iter()
                    .map(|&b| {
                        let ab = b - *a;
                        let t = (p - *a).dot(ab) / ab.length_squared().max(1e-12);
                        p.distance_squared(*a + ab * t.clamp(0., 1.))
                    })
                    .fold(f64::INFINITY, f64::min);
                near.push((*i, d))
            }
            near.sort_unstable_by(|a, b| a.1.total_cmp(&b.1));
            near.truncate(4);
            let min = near[0].1;
            for (_, d) in &mut near {
                *d = ((-*d + min) / (2. * falloff * falloff)).exp()
            }
            Weights::new(&near)
        })
        .collect()
}
pub(super) fn export(
    bytes: &[u8],
    config: &Value,
    video: &Value,
    keys: &[Value],
    fit: Option<Fit>,
) -> Result<(Vec<u8>, Value)> {
    geometry::inspect(bytes, None)?;
    fields(config, &["bindings", "bones", "soles", "bind_uv_m"])?;
    let uv_m = config
        .get("bind_uv_m")
        .map(|x| {
            x.as_f64()
                .filter(|d| (0.001..=100.).contains(d))
                .ok_or("Use bind_uv_m in 0.001..100 metres")
        })
        .transpose()?;
    let sk = Skeleton::solve(config, video, keys, fit)?;
    let mut asset = File::read(bytes)?;
    let bindings = config["bindings"]
        .as_object()
        .filter(|m| !m.is_empty())
        .ok_or("Specify rig.bindings by node name")?;
    let mut matched = std::collections::HashSet::new();
    let mut vertices = 0;
    let mut blended = 0;
    let nodes = list(&asset.doc["nodes"])?.to_vec();
    let (parents, _) = glb::tree(&nodes)?;
    let scene = asset.doc["scene"].as_u64().unwrap_or(0) as usize;
    let mut parts = 0;
    for root in list(&asset.doc["scenes"][scene]["nodes"])?.to_vec() {
        let i = id(&root)?;
        let node = &nodes[i];
        let Some(name) = node["name"].as_str() else {
            continue;
        };
        let options: Vec<_> = bindings
            .iter()
            .filter(|(key, _)| {
                key.as_str() == name
                    || key
                        .strip_suffix('*')
                        .is_some_and(|prefix| name.starts_with(prefix))
            })
            .collect();
        if options.is_empty() {
            continue;
        }
        let (pattern, spec) = options
            .iter()
            .find(|(k, _)| k.as_str() == name)
            .copied()
            .or_else(|| (options.len() == 1).then_some(options[0]))
            .ok_or_else(|| format!("Overlapping rig patterns for {name}"))?;
        matched.insert(pattern);
        let mi = id(&node["mesh"])?;
        if parents[i].is_some()
            || node.get("children").is_some()
            || nodes.iter().filter(|n| n["mesh"] == mi).count() != 1
        {
            return Err(format!(
                "Bind {name} as a unique root mesh without child nodes"
            ));
        }
        let m = geometry::transform(node)?.as_mat4();
        if m.determinant() <= 1e-12 {
            return Err(format!("Bad bind matrix for {name}"));
        }
        let normal = m.inverse().transpose();
        let mut primitives = list(&asset.doc["meshes"][mi]["primitives"])?.to_vec();
        for p in &mut primitives {
            let a = &mut p["attributes"];
            let mut pos = asset.read_vec::<3>(&a["POSITION"], "VEC3", "positions")?;
            let mut normals = asset.read_vec::<3>(&a["NORMAL"], "VEC3", "normals")?;
            if normals.len() != pos.len() {
                return Err("Skin needs one normal per vertex".into());
            }
            for v in &mut pos {
                *v = m.transform_point3(Vec3::from(*v)).to_array()
            }
            for n in &mut normals {
                *n = normal
                    .transform_vector3(Vec3::from(*n))
                    .normalize_or_zero()
                    .to_array()
            }
            let weights = bind(spec, &sk, &pos).map_err(|e| format!("Binding {name}: {e}"))?;
            let ids: Vec<_> = weights.iter().map(|v| v.ids).collect();
            let w: Vec<_> = weights.iter().map(|v| v.values).collect();
            vertices += pos.len();
            blended += w
                .iter()
                .filter(|row| row.iter().filter(|&&v| v > 0.001).count() > 1)
                .count();
            a["JOINTS_0"] = asset.append("VEC4", 5123, &ids).0.into();
            a["WEIGHTS_0"] = asset.append("VEC4", 5126, &w).0.into();
            // Freeze a fabric projection in bind space. Authored UVs take precedence.
            if let Some(period) = uv_m.filter(|_| a.get("TEXCOORD_0").is_none()) {
                let tex: Vec<_> = pos
                    .iter()
                    .map(|v| {
                        [
                            (0.8 * v[0] - 0.6 * v[2]) / period as f32,
                            -v[1] / period as f32,
                        ]
                    })
                    .collect();
                a["TEXCOORD_0"] = asset.append("VEC2", 5126, &tex).0.into();
            }
            if m != Mat4::IDENTITY {
                a["POSITION"] = asset.vectors("POSITION", &pos).0.into();
                a["NORMAL"] = asset.vectors("NORMAL", &normals).0.into();
                a.as_object_mut().unwrap().remove("TANGENT");
            }
        }
        asset.doc["meshes"][mi]["primitives"] = Value::Array(primitives);
        let n = asset.doc["nodes"][i].as_object_mut().unwrap();
        for key in ["matrix", "translation", "rotation", "scale"] {
            n.remove(key);
        }
        n.insert("skin".into(), json!(0));
        parts += 1;
    }
    if let Some(name) = bindings.keys().find(|key| !matched.contains(key)) {
        return Err(format!("Unmatched rig binding {name}"));
    }
    sk.attach(&mut asset, id(&video["fps"])?)?;
    Ok((
        asset.pack()?,
        json!({"bones":sk.names,"bound_nodes":parts,"vertices":vertices,"blended_vertices":blended,"gait":sk.report}),
    ))
}

// The source gait is authored at 1.78 m. Playback retains timing and scales
// strides and distances with the character about the requested world origin.
fn scale_metrics(report: &mut Value, s: f64, ground: f64) {
    for k in [
        "step_m",
        "speed_mps",
        "max_leg_length_error_m",
        "max_slip_m",
        "max_penetration_m",
        "max_planted_gap_m",
        "max_clearance_m",
        "max_ik_drop_m",
    ] {
        if let Some(v) = report[k].as_f64() {
            report[k] = json!(v * s)
        }
    }
    if let Some(heights) = report["pelvis_z_range_m"].as_array_mut() {
        for h in heights {
            if let Some(z) = h.as_f64() {
                *h = json!(ground + (z - ground) * s)
            }
        }
    }
    if let Some(strikes) = report["strikes"].as_array_mut() {
        for pair in strikes {
            if let Some(x) = pair[1].as_f64() {
                pair[1] = json!(x * s)
            }
        }
    }
}
