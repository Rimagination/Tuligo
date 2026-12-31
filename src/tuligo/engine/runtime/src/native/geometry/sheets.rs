//! Sample the existing XPBD solver at presentation times, before study-frame selection.
//! The renderer receives only vertex buffers and normals. UVs stay at rest.
use super::*;
use std::{fs, io::Write, path::Path};

pub(super) fn size(p: &Value) -> Result<(usize, usize)> {
    let grid = list(&p["grid"], 2)?;
    let sub = count(p, "subdivisions", 1, 1)?;
    Ok((
        (grid.len() - 1) * sub + 1,
        (list(&grid[0], 2)?.len() - 1) * sub + 1,
    ))
}

// A printed sheet has two physical faces but a single simulated midsurface.
pub(super) fn thickness(p: &Value) -> Result<f64> {
    if p.get("duplex").is_none() {
        if p.get("thickness_m").is_some() {
            return Err("thickness_m requires duplex UV rectangles".into());
        }
        return Ok(0.);
    }
    let t = scalar(p, "thickness_m", 0.0001)?;
    if !(0.00001..=0.02).contains(&t) {
        return Err("Expected sheet thickness in 0.00001..0.02 m".into());
    }
    Ok(t)
}
pub(super) fn uv(p: &Value, rows: usize, cols: usize) -> Result<Vec<[f32; 2]>> {
    let rects = if let Some(v) = p.get("duplex") {
        let pair = list(v, 2)?;
        if pair.len() != 2 {
            return Err("Use two UV rectangles".into());
        }
        vec![array::<4>(&pair[0])?, array::<4>(&pair[1])?]
    } else {
        vec![[0., 0., 1., 1.]]
    };
    let mut uv = Vec::with_capacity(rows * cols * rects.len());
    for (side, [x, y, r, b]) in rects.into_iter().enumerate() {
        if x >= r || y >= b || x < 0. || y < 0. || b > 1. || r > 1. {
            return Err("Expected [left,top,right,bottom] UV bounds within 0..1".into());
        }
        for j in 0..rows {
            for i in 0..cols {
                let u = if side == 1 { cols - 1 - i } else { i };
                uv.push([
                    (x + (r - x) * u as f64 / (cols - 1) as f64) as f32,
                    (b - (b - y) * j as f64 / (rows - 1) as f64) as f32,
                ]);
            }
        }
    }
    Ok(uv)
}
fn offset(points: &mut Vec<V>, normals: &mut Vec<V>, t: f64) {
    let n = points.len();
    for i in 0..n {
        let d = normals[i] * (t * 0.5);
        points.push(points[i] - d);
        points[i] += d;
        normals.push(-normals[i]);
    }
}
pub(super) fn faces(mesh: &mut shapes::Mesh, normals: &mut Vec<V>, t: f64) -> Result<()> {
    if t == 0. {
        return Ok(());
    }
    let n = mesh.points.len();
    if n > MAX_VERTICES / 2 {
        return Err("Duplex surface too large".into());
    }
    offset(&mut mesh.points, normals, t);
    for i in (0..mesh.indices.len()).step_by(3) {
        let ids = [i, i + 2, i + 1].map(|j| mesh.indices[j] + n as u32);
        mesh.indices.extend(ids);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duplex_has_distinct_uv_and_opposite_normals() {
        let p = json!({"grid":[[[0,0,0],[1,0,0]],[[0,1,0],[1,1,0]]],
            "duplex":[[0,0,0.6,1],[0.6,0,1,1]],"thickness_m":0.00009});
        let mut mesh = shapes::build("surface", &p).unwrap();
        let mut normals = mesh.normals().unwrap();
        faces(&mut mesh, &mut normals, thickness(&p).unwrap()).unwrap();
        assert_eq!(mesh.indices.len(), 12);
        assert_eq!(normals, mesh.normals().unwrap());
        assert_eq!(normals[0], -normals[4]);
        assert!((mesh.points[0].distance(mesh.points[4]) - 0.00009).abs() < 1e-10);
        let tex = uv(&p, 2, 2).unwrap();
        assert_eq!((tex[0], tex[4], tex[5]), ([0., 1.], [1., 1.], [0.6, 1.]));
    }
    #[test]
    fn gust_drives_a_free_sheet_and_camera_with_consistent_shutter() {
        let mut project: Value = serde_json::from_str(include_str!("../paper.json")).unwrap();
        let model = &project["model"].clone();
        let video = &mut project["video"];
        video["shutter_deg"] = json!(90);
        let mut poses =
            crate::native::direction::render_timeline(video, [[0.; 3], [1.; 3]], 0.5625).unwrap();
        let mut still = poses.clone();
        let sheets = solve(model, video, &mut poses).unwrap();
        assert!(sheets[0].points(13).all(|p| p.z > 0.1));
        assert!(sheets[0]
            .points(71)
            .all(|p| (0.00199..0.006).contains(&p.z)));
        assert_eq!(
            poses[14]["shot"]["motion_from"]["eye_m"],
            poses[13]["shot"]["eye_m"]
        );
        video["sheets"]["Page"] = json!({"floor":0.002,"follow_s":0.028});
        let quiet = solve(model, video, &mut still).unwrap();
        assert!(quiet[0].points(13).all(|p| p.z < 0.02));
        assert_ne!(poses[13]["shot"]["target_m"], still[13]["shot"]["target_m"]);
        video["sheets"]["Page"]["pins"] = json!([9999]);
        assert!(solve(model, video, &mut still).is_err());
    }
}

pub(in crate::native) struct Sheet {
    name: String,
    thickness: f64,
    mesh: shapes::Mesh,
    data: Vec<u8>,
}
impl Sheet {
    fn points(&self, frame: usize) -> impl Iterator<Item = V> + '_ {
        let stride = self.mesh.points.len() * 24;
        self.data[frame * stride..(frame + 1) * stride]
            .chunks_exact(24)
            .map(|b| V::from_array(bytemuck::pod_read_unaligned::<[f64; 3]>(b)))
    }
    fn follow(&self, poses: &mut [Value], alpha: f64) -> Result<()> {
        let center = |f| self.points(f).sum::<V>() / self.mesh.points.len() as f64;
        let initial = center(0);
        let mut shift = V::ZERO;
        let translate = |camera: &mut Value, d: V| -> Result<()> {
            for key in ["eye_m", "target_m"] {
                camera[key] = json!((point(&camera[key])? + d).to_array());
            }
            Ok(())
        };
        for (f, p) in poses.iter_mut().enumerate() {
            if let Some(prev) = p["shot"].get_mut("motion_from") {
                translate(prev, shift)?;
            }
            shift = shift.lerp(center(f) - initial, alpha);
            translate(&mut p["shot"], shift)?;
        }
        Ok(())
    }
}
pub(in crate::native) fn solve(
    model: &Value,
    video: &Value,
    poses: &mut [Value],
) -> Result<Vec<Sheet>> {
    let Some(config) = video.get("sheets") else {
        return Ok(vec![]);
    };
    let configs = config
        .as_object()
        .filter(|m| !m.is_empty() && m.len() <= 16)
        .ok_or("Expected 1..16 named sheets")?;
    let parts = list(&model["parts"], 1).map_err(|_| "Sheets require an inline model")?;
    let fps = count(video, "fps", 1, 24)?;
    let frames = poses.len();
    let mut budget = 2_000_000usize;
    let mut target = false;
    let mut sheets = Vec::new();
    for (name, spec) in configs {
        let part = parts
            .iter()
            .find(|p| p["name"] == name.as_str())
            .ok_or_else(|| format!("Unknown sheet {name}"))?;
        if part["kind"] != "surface"
            || part.get("array").is_some()
            || vector(part, "origin", V::ZERO)? != V::ZERO
            || scalar(part, "rotation_deg", 0.)? != 0.
            || poses.iter().any(|p| p["nodes"].get(name).is_some())
        {
            return Err(format!(
                "Sheet {name} needs a single surface in world coordinates without node transforms"
            ));
        }
        let p = &part["params"];
        let (rows, cols) = size(p)?;
        let n = rows * cols;
        budget = budget
            .checked_sub(n.checked_mul(frames).ok_or("Sheet size overflow")?)
            .ok_or("Use at most 2M sheet vertex samples per shot")?;
        let mesh = shapes::build("surface", p)?;
        let mut h = json!({"rows":rows,"cols":cols,"fps":fps,"frames":frames,"pins":[],"radii":[],
            "density":0.09,"stretch":4800.0,"shear":1400.0,"bend":4.0,"drag":0.74,"tangential_drag":0.012,
            "damping":0.68,"floor":0,"friction":0.48,"gravity":9.81,"substeps":10,"iterations":8});
        for (k, v) in spec.as_object().ok_or("Expected a sheet specification")? {
            match k.as_str() {
                "velocity_mps" | "wind" | "follow_s" => {}
                "wind_modes" | "stall_angle_deg" | "row_bend" | "column_bend" | "pins"
                | "density" | "stretch" | "shear" | "bend" | "drag" | "tangential_drag"
                | "damping" | "floor" | "friction" | "gravity" | "substeps" | "iterations" => {
                    h[k] = v.clone()
                }
                _ => return Err(format!("Unknown sheet property {k}")),
            }
        }
        let pins: Vec<usize> =
            serde_json::from_value(h["pins"].clone()).map_err(|e| e.to_string())?;
        if pins.iter().any(|&i| i >= n) || pins.iter().collect::<HashSet<_>>().len() != pins.len() {
            return Err("Invalid sheet anchor index".into());
        }
        let mut keys = vec![];
        if let Some(curve) = spec.get("wind") {
            for k in list(curve, 1)? {
                fields(k, &["frame", "mps"])?;
                let f = count(k, "frame", 0, frames)?;
                if f >= frames || keys.last().is_some_and(|&(prev, _)| prev >= f) {
                    return Err("Use increasing in-shot wind frames".into());
                }
                keys.push((f, point(&k["mps"])?));
            }
        } else {
            keys.push((0, V::ZERO));
        }
        let velocity = vector(spec, "velocity_mps", V::ZERO)?;
        let mut buf = h.to_string().into_bytes();
        buf.push(b'\n');
        let mut push = |v: V| buf.extend_from_slice(bytemuck::bytes_of(&v.to_array()));
        for &x in &mesh.points {
            push(x);
        }
        for _ in 0..n {
            push(velocity);
        }
        for f in 0..frames {
            let k = keys.partition_point(|&(t, _)| t <= f);
            let (a, l) = keys[k.saturating_sub(1)];
            let (b, r) = keys[k.min(keys.len() - 1)];
            let wind = if a == b {
                l
            } else {
                l.lerp(r, (f - a) as f64 / (b - a) as f64)
            };
            for _ in 0..n {
                push(wind);
            }
            for &i in &pins {
                push(mesh.points[i]);
            }
        }
        let mut data = Vec::with_capacity(n * frames * 24);
        crate::sheet::solve(&buf[..], &mut data).map_err(|e| format!("Sheet {name}: {e}"))?;
        let s = Sheet {
            name: name.clone(),
            thickness: thickness(p)?,
            mesh,
            data,
        };
        if let Some(delay) = spec.get("follow_s") {
            let tau = number(delay)?;
            if tau < 0. || target {
                return Err(
                    "Choose a single camera follow target with non-negative follow_s".into(),
                );
            }
            target = true;
            let alpha = if tau == 0. {
                1.
            } else {
                1. - (-1. / (fps as f64 * tau)).exp()
            };
            s.follow(poses, alpha)?;
        }
        sheets.push(s);
    }
    Ok(sheets)
}
pub(in crate::native) fn write(
    sheets: &mut [Sheet],
    dir: &Path,
    frames: usize,
    selected: Option<&[usize]>,
) -> Result<()> {
    if sheets.is_empty() {
        return Ok(());
    }
    let names: Vec<_> = sheets.iter().map(|s| s.name.as_str()).collect();
    super::super::save_json(&dir.join("sheets.json"), &json!(names))?;
    for i in 0..frames {
        let frame = selected.map_or(i, |ids| ids[i]);
        let mut out = std::io::BufWriter::new(
            fs::File::create_new(dir.join(format!("frames/{i:06}-sheets.bin")))
                .map_err(|e| e.to_string())?,
        );
        for s in sheets.iter_mut() {
            s.mesh.points = s.points(frame).collect();
            let mut normals = s.mesh.normals()?;
            let n = s.mesh.points.len();
            if s.thickness > 0. {
                offset(&mut s.mesh.points, &mut normals, s.thickness);
            }
            for &v in s.mesh.points.iter().chain(&normals) {
                let xyz = gltf(v).as_vec3();
                if !xyz.is_finite() {
                    return Err("Nonfinite sheet vertex".into());
                }
                out.write_all(bytemuck::bytes_of(&xyz.to_array()))
                    .map_err(|e| e.to_string())?;
            }
            s.mesh.points.truncate(n);
        }
        out.flush().map_err(|e| e.to_string())?;
    }
    Ok(())
}
