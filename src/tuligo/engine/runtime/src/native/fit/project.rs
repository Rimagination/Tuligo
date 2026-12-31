//! Perspective projection in engineering coordinates. Rasterise at pixel
//! centres without shading, floor, camera changes or image-space stretching.
use super::*;
use glam::{DVec2 as P, DVec3 as V};

fn point(value: &Value) -> Result<V> {
    let xyz = value
        .as_array()
        .filter(|x| x.len() == 3)
        .ok_or("expected XYZ triple")?;
    Ok(V::new(number(&xyz[0])?, number(&xyz[1])?, number(&xyz[2])?))
}
pub(super) struct Camera {
    eye: V,
    forward: V,
    right: V,
    up: V,
    focal: f64,
    center: P,
}
#[test]
fn horizontal_sensor_shift_uses_width_on_both_axes() {
    let shot = serde_json::json!({
        "eye_m":[0,-10,0],"target_m":[0,0,0],"shift_x":0.1,"shift_y":-0.022
    });
    let cam = Camera::new(&shot, 2400, 1500).unwrap();
    let (pixel, _) = cam.project(V::ZERO).unwrap();
    assert!(pixel.distance(P::new(960., 697.2)) < 1e-6);
}

impl Camera {
    pub fn new(shot: &Value, w: usize, h: usize) -> Result<Self> {
        fields(
            shot,
            &[
                "eye_m",
                "target_m",
                "lens_mm",
                "sensor_mm",
                "height_ratio",
                "roll_deg",
                "shift_x",
                "shift_y",
                "azimuth_deg",
                "elevation_deg",
                "sun_from_right",
                "focus_m",
                "f_stop",
                "motion_from",
                "shutter_deg",
            ],
        )?;
        let eye = point(&shot["eye_m"])?;
        let forward = (point(&shot["target_m"])? - eye)
            .try_normalize()
            .ok_or("eye coincides with target")?;
        let right = forward
            .cross(V::Z)
            .try_normalize()
            .ok_or("camera needs a nonzero horizontal direction")?;
        let up = right.cross(forward);
        let (s, c) = field(shot, "roll_deg", 0.)?.to_radians().sin_cos();
        let (lens, sensor) = (field(shot, "lens_mm", 52.)?, field(shot, "sensor_mm", 36.)?);
        let focal = w as f64 * lens / sensor;
        if lens <= 0. || sensor <= 0. || !focal.is_finite() || focal <= 0. {
            return Err("expected positive lens_mm and sensor_mm".into());
        }
        if let Some(ratio) = shot.get("height_ratio") {
            if (number(ratio)? * w as f64 - h as f64).abs() > 0.51 {
                return Err("shot height_ratio disagrees with image".into());
            }
        }
        if shot.get("motion_from").is_some() || shot.get("shutter_deg").is_some() {
            return Err("use a fixed shot without motion blur".into());
        }
        Ok(Self {
            eye,
            forward,
            right: right * c + up * s,
            up: up * c - right * s,
            focal,
            center: P::new(w as f64, h as f64) * 0.5
                + P::new(-field(shot, "shift_x", 0.)?, field(shot, "shift_y", 0.)?) * w as f64,
        })
    }
    pub fn key(&self) -> [u64; 15] {
        let mut key = [0; 15];
        for (slot, n) in key.iter_mut().zip(
            self.eye
                .to_array()
                .into_iter()
                .chain(self.forward.to_array())
                .chain(self.right.to_array())
                .chain(self.up.to_array())
                .chain(self.center.to_array())
                .chain([self.focal]),
        ) {
            *slot = if n == 0. { 0 } else { n.to_bits() };
        }
        key
    }
    fn project(&self, p: V) -> Result<(P, f64)> {
        let v = p - self.eye;
        let z = v.dot(self.forward);
        if z <= 0. {
            return Err("part on or behind fixed camera".into());
        }
        let xy = self.center + P::new(v.dot(self.right), -v.dot(self.up)) * (self.focal / z);
        if !xy.is_finite() || xy.abs().max_element() > 1e8 {
            return Err("projection exceeds range".into());
        }
        Ok((xy, z.recip()))
    }
}

pub(super) struct Mesh {
    vertices: Vec<f32>,
    spans: Vec<(String, usize, usize)>,
    centers: HashMap<String, V>,
    pub audit: Option<Value>,
}
impl Mesh {
    pub fn read(bytes: &[u8], rules: Option<&Value>, named: bool) -> Result<Self> {
        let (vertices, _) = geometry::proof_mesh(bytes)?;
        let mut spans = Vec::new();
        let mut centers = HashMap::new();
        let mut audit = None;
        if named || rules.is_some() {
            let report = geometry::inspect(bytes, rules)?;
            let mut start = 0;
            for node in items(&report, "nodes")? {
                let name = text(node, "name")?;
                let count =
                    node["triangles"].as_u64().ok_or("missing triangle count")? as usize * 36;
                centers.insert(name.to_string(), point(&node["bounds"]["center_m"])?);
                spans.push((name.to_string(), start, start + count));
                start += count;
            }
            if start != vertices.len() {
                return Err("inconsistent GLB triangle counts".into());
            }
            if rules.is_some() {
                if report["summary"]["counts"]["unmeasured"] != 0 {
                    return Err("unmeasured geometry contract: inspect rules before fitting".into());
                }
                audit = Some(report);
            }
        } else {
            spans.push((String::new(), 0, vertices.len()));
        }
        Ok(Self {
            vertices,
            spans,
            centers,
            audit,
        })
    }

    pub fn raster(&self, view: &View) -> Result<Projection> {
        let mut proj = Projection {
            mask: vec![0; view.w * view.h],
            clipped: false,
            landmarks: Vec::new(),
            visible: vec![None; view.checks.visible.len()],
        };
        for t in &view.checks.landmarks {
            let position = self
                .centers
                .get(&t.part)
                .ok_or_else(|| format!("unknown landmark part {}", t.part))?;
            proj.landmarks.push(view.camera.project(*position)?.0);
        }
        for probe in &view.checks.visible {
            if !self.centers.contains_key(&probe.part) {
                return Err(format!("unknown visibility part {}", probe.part));
            }
        }
        let mut nearest = vec![0.; view.checks.visible.len()];
        let frame = P::new(view.w as f64, view.h as f64);
        for (name, start, end) in &self.spans {
            for tri in self.vertices[*start..*end].chunks_exact(36) {
                let vertex = |i: usize| {
                    view.camera
                        .project(V::new(tri[i] as f64, tri[i + 1] as f64, tri[i + 2] as f64))
                };
                let ((a, za), (b, zb), (c, zc)) = (vertex(0)?, vertex(12)?, vertex(24)?);
                let lo = a.min(b).min(c);
                let hi = a.max(b).max(c);
                if lo.min_element() < -1e-4 || (hi - frame).max_element() > 1e-4 {
                    proj.clipped = true;
                }
                let (x0, y0) = ((lo.x - 0.5).ceil() as usize, (lo.y - 0.5).ceil() as usize);
                let x1 = ((hi.x + 0.5).floor() as usize).min(view.w);
                let y1 = ((hi.y + 0.5).floor() as usize).min(view.h);
                let (u, v) = (b - a, c - a);
                let area = u.perp_dot(v);
                if x0 >= x1 || y0 >= y1 || area.abs() < 1e-16 {
                    continue;
                }
                let du = P::new(v.y, -v.x) / area;
                let dv = P::new(-u.y, u.x) / area;
                let bary = |p: P| P::new((p - a).dot(du), (p - a).dot(dv));
                let inside = |q: P| q.min_element() >= -1e-9 && q.x + q.y <= 1. + 1e-9;
                for y in y0..y1 {
                    let row = &mut proj.mask[y * view.w + x0..y * view.w + x1];
                    let mut q = bary(P::new(x0 as f64 + 0.5, y as f64 + 0.5));
                    for pixel in row {
                        if inside(q) {
                            *pixel = 1;
                        }
                        q += P::new(du.x, dv.x);
                    }
                }
                for (i, t) in view.checks.visible.iter().enumerate() {
                    let q = bary(t.xy + 0.5);
                    if inside(q) {
                        // Reciprocal depth interpolates linearly in screen space.
                        let d = za + (zb - za) * q.x + (zc - za) * q.y;
                        if d > nearest[i] {
                            nearest[i] = d;
                            proj.visible[i] = Some(name.clone());
                        }
                    }
                }
            }
        }
        Ok(proj)
    }
}
pub(super) struct Projection {
    pub mask: Vec<u8>,
    pub clipped: bool,
    pub landmarks: Vec<P>,
    pub visible: Vec<Option<String>>,
}
