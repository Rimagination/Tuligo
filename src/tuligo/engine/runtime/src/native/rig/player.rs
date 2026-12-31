//! TRS sampler shared by an exported actor, a baked pose and the resident renderer.
//! Only skeleton transforms vary in memory. No full meshes are written per frame.
use super::*;
use glam::{Mat3, Quat, Vec4};
use glb::{get, id, list, tree, File};
use std::collections::HashSet;

struct SkinMesh {
    node: usize,
    offset: [usize; 2],
    accessor: usize,
    rest: Vec<Vec3>,
    normals: Vec<Vec3>,
    joints: Vec<[usize; 4]>,
    weights: Vec<[f32; 4]>,
}
impl SkinMesh {
    fn position(&self, i: usize, bones: &[Mat4]) -> Vec3 {
        let mut p = Vec3::ZERO;
        for (&j, &w) in self.joints[i].iter().zip(&self.weights[i]) {
            if w > 0. {
                p += w * bones[j].transform_point3(self.rest[i]);
            }
        }
        p
    }
}
type Frames = Vec<Vec<Mat4>>;
pub(crate) struct Player {
    meshes: Vec<SkinMesh>,
    frames: Frames,
    pub(super) indices: Vec<usize>,
}
pub(super) fn tuple(v: &Value) -> Result<Vec3> {
    let a: [f32; 3] = serde_json::from_value(v.clone()).map_err(error)?;
    Ok(Vec3::from(a))
}
pub(super) fn translate(shot: &mut Value, d: Vec3) -> Result<()> {
    for k in ["eye_m", "target_m"] {
        shot[k] = json!((tuple(&shot[k])? + d).to_array());
    }
    Ok(())
}
fn follow(
    spec: &Value,
    nodes: &[Value],
    world: &Frames,
    poses: &mut [Value],
    fps: usize,
) -> Result<()> {
    fields(spec, &["name", "axes", "lag_s"])?;
    let idx = nodes
        .iter()
        .position(|n| n["name"].is_string() && n["name"] == spec["name"])
        .ok_or("Unknown camera follow bone")?;
    let mask = spec
        .get("axes")
        .map(tuple)
        .transpose()?
        .unwrap_or(Vec3::new(1., 1., 0.));
    let tau = spec.get("lag_s").map_or(Ok(0.), |v| {
        v.as_f64()
            .filter(|t| *t >= 0.)
            .ok_or("Expected nonnegative lag_s")
    })? as f32;
    let alpha = if tau > 0. {
        1. - (-1. / (fps as f32 * tau)).exp()
    } else {
        1.
    };
    let mut delta = Vec3::ZERO;
    for (i, v) in poses.iter_mut().enumerate() {
        let d = world[i][idx].w_axis - world[0][idx].w_axis;
        if let Some(prev) = v["shot"].get_mut("motion_from") {
            translate(prev, delta)?
        }
        delta = delta.lerp(Vec3::new(d.x, -d.z, d.y) * mask, alpha);
        translate(&mut v["shot"], delta)?;
    }
    Ok(())
}
fn transforms(asset: &File, clip: &Value, frames: usize, fps: usize) -> Result<Frames> {
    let nodes = list(&asset.doc["nodes"])?;
    let (parents, order) = tree(nodes)?;
    if frames == 0 || fps == 0 || frames > 100_000 || nodes.len() * frames > 2_500_000 {
        return Err("Limit skeleton playback to 2.5M node samples".into());
    }
    fields(clip, &["index", "start_s", "speed", "loop"])?;
    let index = clip.get("index").map_or(Ok(0), id)?;
    let anim = asset.doc["animations"]
        .get(index)
        .ok_or("Missing animation index")?;
    let speed = clip.get("speed").map_or(Ok(1.), |v| {
        v.as_f64()
            .filter(|s| *s > 0. && *s <= 100.)
            .ok_or("Expected positive playback speed <=100")
    })?;
    let start = clip.get("start_s").map_or(Ok(0.), |v| {
        v.as_f64()
            .filter(|s| *s >= 0. && *s < 1e7)
            .ok_or("Invalid start_s")
    })?;
    let looping = clip
        .get("loop")
        .map_or(Ok(false), |v| v.as_bool().ok_or("Expected boolean loop"))?;
    let mut tracks = Vec::new();
    let mut duration = 0f32;
    let mut used = HashSet::new();
    for channel in list(&anim["channels"])? {
        let i = id(&channel["target"]["node"])?;
        let key = channel["target"]["path"]
            .as_str()
            .ok_or("Missing channel")?;
        if i >= nodes.len() || nodes[i].get("matrix").is_some() || !used.insert((i, key)) {
            return Err("Invalid or duplicate TRS target".into());
        }
        let sampler = get(&anim["samplers"], &channel["sampler"])?;
        let step = match sampler.get("interpolation").map(Value::as_str) {
            None | Some(Some("LINEAR")) => false,
            Some(Some("STEP")) => true,
            _ => return Err("Use STEP or LINEAR animation interpolation".into()),
        };
        let times = asset.read_vec::<1>(&sampler["input"], "SCALAR", "time")?;
        if times[0][0] < 0. || times.windows(2).any(|p| p[0][0] >= p[1][0]) {
            return Err("Expected increasing nonnegative animation times".into());
        }
        duration = duration.max(times.last().unwrap()[0]);
        let v = match key {
            "translation" | "scale" => asset
                .read_vec::<3>(&sampler["output"], "VEC3", key)?
                .into_iter()
                .map(|a| Vec3::from(a).extend(0.))
                .collect::<Vec<_>>(),
            "rotation" => asset
                .read_vec::<4>(&sampler["output"], "VEC4", key)?
                .into_iter()
                .map(|a| Vec4::from(a))
                .collect(),
            _ => return Err("Only skeletal TRS channels are supported".into()),
        };
        if v.len() != times.len()
            || key == "rotation" && v.iter().any(|q| (q.length_squared() - 1.).abs() > 0.002)
        {
            return Err("Invalid TRS keyframes".into());
        }
        tracks.push((i, key, step, times, v));
    }
    let mut dynamic = vec![false; nodes.len()];
    for &i in &order {
        dynamic[i] = parents[i].is_some_and(|p| dynamic[p]) || used.iter().any(|&(j, _)| i == j);
        if dynamic[i] && nodes[i].get("mesh").is_some() && nodes[i].get("skin").is_none() {
            return Err("Use skin weights on all meshes affected by animation".into());
        }
    }
    let rest: Vec<_> = nodes
        .iter()
        .map(|node| geometry::transform(node).map(|m| m.as_mat4()))
        .collect::<Result<_>>()?;
    if rest
        .iter()
        .any(|m| !m.is_finite() || m.determinant().abs() < 1e-12)
    {
        return Err("Invalid rest matrix".into());
    }
    let initial: Vec<_> = rest
        .iter()
        .map(|m| m.to_scale_rotation_translation())
        .collect();
    let mut result = Vec::with_capacity(frames);
    for f in 0..frames {
        let mut time = (start + f as f64 * speed / fps as f64) as f32;
        if looping && duration > 0. {
            time %= duration
        }
        let mut tr = initial.clone();
        for (i, key, step, times, data) in &tracks {
            let mut k = times.partition_point(|e| e[0] <= time);
            if k < times.len() && (times[k][0] - time).abs() < 1e-6 {
                k += 1
            }
            let a = k.saturating_sub(1);
            let b = k.min(times.len() - 1);
            let t = if *step || a == b {
                0.
            } else {
                ((time - times[a][0]) / (times[b][0] - times[a][0])).clamp(0., 1.)
            };
            match *key {
                "translation" => tr[*i].2 = data[a].lerp(data[b], t).truncate(),
                "scale" => tr[*i].0 = data[a].lerp(data[b], t).truncate(),
                _ => {
                    tr[*i].1 = Quat::from_vec4(data[a])
                        .normalize()
                        .slerp(Quat::from_vec4(data[b]).normalize(), t)
                        .normalize()
                }
            }
        }
        let mut global = rest.clone();
        for &i in &order {
            let (s, q, p) = tr[i];
            if nodes[i].get("matrix").is_none() {
                global[i] = Mat4::from_scale_rotation_translation(s, q, p)
            }
            if let Some(parent) = parents[i] {
                global[i] = global[parent] * global[i];
            }
            if !global[i].is_finite() || global[i].determinant().abs() < 1e-12 {
                return Err("Singular animated transform".into());
            }
        }
        result.push(global);
    }
    Ok(result)
}

impl Player {
    pub(super) fn decode(
        bytes: &[u8],
        control: &Value,
        poses: &mut [Value],
    ) -> Result<(Self, File)> {
        let mut asset = File::read(bytes)?;
        let fps = id(&control["fps"])?;
        let count = id(&control["frames"])?;
        let mut worlds = transforms(&asset, &control["animation"], count, fps)?;
        let mut nodes = list(&asset.doc["nodes"])?.to_vec();
        if !poses.is_empty() {
            if let Some(f) = control.get("follow_bone") {
                follow(f, &nodes, &worlds, poses, fps)?
            }
        }
        let skins = list(&asset.doc["skins"])?;
        if skins.len() != 1 {
            return Err("One glTF skin per character scene is supported".into());
        }
        let skin = &skins[0];
        let bones: Vec<_> = list(&skin["joints"])?
            .iter()
            .map(id)
            .collect::<Result<_>>()?;
        if bones.len() > 512
            || bones.iter().any(|&i| i >= nodes.len())
            || bones.iter().collect::<HashSet<_>>().len() != bones.len()
        {
            return Err("Invalid joint list".into());
        }
        let inverse = if let Some(ib) = skin.get("inverseBindMatrices") {
            asset
                .read_vec::<16>(ib, "MAT4", "bind")?
                .into_iter()
                .map(|m| Mat4::from_cols_array(&m))
                .collect()
        } else {
            vec![Mat4::IDENTITY; bones.len()]
        };
        if inverse.len() != bones.len() || inverse.iter().any(|m| m.determinant().abs() < 1e-12) {
            return Err("Invalid inverse bind transforms".into());
        }
        let mut frames = Vec::with_capacity(count);
        for world in worlds.drain(..) {
            frames.push(
                bones
                    .iter()
                    .zip(&inverse)
                    .map(|(&i, m)| world[i] * *m)
                    .collect(),
            )
        }
        let scene = asset.doc["scene"].as_u64().unwrap_or(0) as usize;
        let mut roots = list(&asset.doc["scenes"][scene]["nodes"])?.to_vec();
        let mut meshes = Vec::new();
        let mut indices = Vec::new();
        let mut total = 0;
        for i in 0..nodes.len() {
            let n = &nodes[i];
            if n.get("skin").is_none() {
                continue;
            }
            if n["skin"] != 0 || n.get("children").is_some() || bones.contains(&i) {
                return Err("Expected leaf mesh nodes bound to skin 0".into());
            }
            let mi = id(&n["mesh"])?;
            if nodes.iter().filter(|v| v["mesh"] == mi).count() != 1 {
                return Err("Skinned instances must have independent meshes".into());
            }
            let mut primitives = list(&asset.doc["meshes"][mi]["primitives"])?.to_vec();
            for p in &mut primitives {
                let a = &mut p["attributes"];
                if a.get("JOINTS_1").is_some() || a.get("WEIGHTS_1").is_some() {
                    return Err("Use at most four influences per vertex".into());
                }
                let pos = asset.read_vec::<3>(&a["POSITION"], "VEC3", "positions")?;
                let norm = asset.read_vec::<3>(&a["NORMAL"], "VEC3", "normals")?;
                let j = asset.read_vec::<4>(&a["JOINTS_0"], "VEC4", "joints")?;
                let mut w = asset.read_vec::<4>(&a["WEIGHTS_0"], "VEC4", "weights")?;
                total += pos.len();
                if total > 4_000_000
                    || [norm.len(), j.len(), w.len()]
                        .iter()
                        .any(|v| *v != pos.len())
                    || j.iter().flatten().any(|x| *x >= bones.len() as f32)
                {
                    return Err("Check skin array sizes and joint indices".into());
                }
                for row in &mut w {
                    let sum = row.iter().sum::<f32>();
                    if (sum - 1.).abs() > 0.025 || row.iter().any(|&x| x < 0.) {
                        return Err("Invalid normalized skin weights".into());
                    }
                    for x in row {
                        *x /= sum
                    }
                }
                let (pi, po) = asset.vectors("POSITION", &pos);
                let (ni, no) = asset.vectors("NORMAL", &norm);
                a["POSITION"] = pi.into();
                a["NORMAL"] = ni.into();
                for key in ["JOINTS_0", "WEIGHTS_0", "TANGENT"] {
                    a.as_object_mut().unwrap().remove(key);
                }
                if !p["extras"].is_object() {
                    p["extras"] = json!({});
                }
                p["extras"]["tuligo_smooth"] = true.into();
                meshes.push(SkinMesh {
                    node: i,
                    accessor: pi,
                    offset: [po, no],
                    rest: pos.into_iter().map(Vec3::from).collect(),
                    normals: norm.into_iter().map(Vec3::from).collect(),
                    joints: j.into_iter().map(|a| a.map(|v| v as usize)).collect(),
                    weights: w,
                });
            }
            asset.doc["meshes"][mi]["primitives"] = Value::Array(primitives);
            for k in ["translation", "rotation", "scale", "matrix", "skin"] {
                nodes[i].as_object_mut().unwrap().remove(k);
            }
            for parent in &mut nodes {
                if let Some(children) = parent.get_mut("children").and_then(Value::as_array_mut) {
                    children.retain(|k| *k != i);
                    if children.is_empty() {
                        parent.as_object_mut().unwrap().remove("children");
                    }
                }
            }
            if !roots.contains(&json!(i)) {
                roots.push(i.into())
            }
            indices.push(i);
        }
        if meshes.is_empty() {
            return Err("No skinned mesh".into());
        }
        asset.doc["nodes"] = Value::Array(nodes);
        asset.doc["scene"] = json!(scene);
        asset.doc["scenes"][scene]["nodes"] = Value::Array(roots);
        for k in ["animations", "skins"] {
            asset.doc.as_object_mut().unwrap().remove(k);
        }
        Ok((
            Self {
                meshes,
                frames,
                indices,
            },
            asset,
        ))
    }

    pub(super) fn measure_feet(
        &self,
        doc: &Value,
        config: &Value,
        report: &Value,
    ) -> Result<Value> {
        fields(config, &["L", "R", "tolerance_m"])?;
        let tol = config.get("tolerance_m").map_or(Ok(0.001), |v| {
            v.as_f64()
                .filter(|v| *v > 0.)
                .ok_or("Expected positive sole tolerance")
        })? as f32;
        let support = report["support_mask"]
            .as_array()
            .ok_or("Sole checks require a gait")?;
        let ground = report["origin_m"][2]
            .as_f64()
            .ok_or("Missing ground level")? as f32;
        let mut results = json!({"passed":true,"tolerance_m":tol});
        let mut seen = HashSet::new();
        for (side, key) in ["L", "R"].iter().enumerate() {
            let mut items = Vec::new();
            for name in list(&config[*key])? {
                let name = name.as_str().ok_or("Expected a named shoe mesh")?;
                if !seen.insert(name) {
                    return Err("Repeated sole name".into());
                }
                let n = items.len();
                items.extend(
                    self.meshes
                        .iter()
                        .filter(|m| doc["nodes"][m.node]["name"] == name),
                );
                if items.len() == n {
                    return Err(format!("Unknown skinned sole {name}"));
                }
            }
            let count: usize = items.iter().map(|m| m.rest.len()).sum();
            if count * self.frames.len() > 80_000_000 {
                return Err("Reduce shoe samples or use only outsole meshes".into());
            }
            let mut prev: Vec<Option<Vec3>> = vec![None; count];
            let mut slip = 0f32;
            let mut gap = 0f32;
            let mut penetration = 0f32;
            let mut comparisons = 0;
            for (f, bones) in self.frames.iter().enumerate() {
                let planted = id(&support[f])? & (1 << side) != 0;
                let mut min = f32::INFINITY;
                let mut at = 0;
                for mesh in &items {
                    for i in 0..mesh.rest.len() {
                        let p = mesh.position(i, bones);
                        let h = p.y - ground;
                        min = min.min(h);
                        // Compare the same point through a planted interval only.
                        if planted && h.abs() <= 0.00002 {
                            if let Some(old) = prev[at] {
                                let d = p - old;
                                slip = slip.max(d.x.hypot(d.z));
                                comparisons += 1;
                            }
                            prev[at] = Some(p);
                        } else {
                            prev[at] = None
                        }
                        at += 1;
                    }
                }
                penetration = penetration.max(-min);
                if planted {
                    gap = gap.max(min.abs());
                }
            }
            results[*key] = json!({"max_penetration_m":penetration,"max_support_error_m":gap,
               "max_contact_slide_per_frame_m":if comparisons>0{Some(slip)}else{None},
               "vertex_pairs":comparisons});
            if gap.max(penetration).max(slip) > tol {
                results["passed"] = false.into()
            }
        }
        Ok(results)
    }
    pub(crate) fn deform(&self, f: usize, bytes: &mut [u8]) -> Result<()> {
        let transforms = self.frames.get(f).ok_or("Skin frame out of range")?;
        let normals: Vec<_> = transforms
            .iter()
            .map(|m| Mat3::from_mat4(*m).inverse().transpose())
            .collect();
        for mesh in &self.meshes {
            for i in 0..mesh.rest.len() {
                let p = mesh.position(i, transforms);
                let mut n = Vec3::ZERO;
                for k in 0..4 {
                    let w = mesh.weights[i][k];
                    if w == 0. {
                        continue;
                    }
                    let j = mesh.joints[i][k];
                    n += w * (normals[j] * mesh.normals[i]);
                }
                if !p.is_finite() || !n.is_finite() {
                    return Err("Nonfinite animated vertex".into());
                }
                for (offset, v) in mesh.offset.into_iter().zip([p, n.normalize_or_zero()]) {
                    let start = offset + i * 12;
                    bytes
                        .get_mut(start..start + 12)
                        .ok_or("Invalid skin destination")?
                        .copy_from_slice(bytemuck::bytes_of(&v.to_array()));
                }
            }
        }
        Ok(())
    }
    pub(super) fn bake(&self, f: usize, mut asset: File) -> Result<Vec<u8>> {
        self.deform(f, &mut asset.bin)?;
        for mesh in &self.meshes {
            let start = mesh.offset[0];
            let block = &asset.bin[start..start + mesh.rest.len() * 12];
            let pts: Vec<[f32; 3]> = block
                .chunks_exact(12)
                .map(bytemuck::pod_read_unaligned)
                .collect();
            asset.bounds(mesh.accessor, &pts);
        }
        asset.pack()
    }
    pub(crate) fn open() -> Result<Self> {
        let settings = load("playback.json")?;
        let (mut player, _) =
            Self::decode(&fs::read("Rig.glb").map_err(error)?, &settings, &mut [])?;
        if let Some(selected) = settings["selected"].as_array() {
            let mut frames = vec![];
            for n in selected {
                frames.push(
                    player
                        .frames
                        .get(id(n)?)
                        .ok_or("Invalid skin sample")?
                        .clone(),
                )
            }
            player.frames = frames;
        }
        Ok(player)
    }
    pub(crate) fn nodes(&self) -> &[usize] {
        &self.indices
    }
}
