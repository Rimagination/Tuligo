//! Detail is resolved on the recipe, before any vertices are emitted.
//! Window centres and floor lines use the very same grid as the atlas.
use super::*;
#[derive(Clone, Copy)]
pub(in crate::native::geo) struct Relief {
    center: P,
    radius: f64,
    pub(super) rows: usize,
    pub(super) kit: Option<kit::Kit>,
}
impl Relief {
    pub fn read(v: &Value, frame: &Frame) -> Result<Self> {
        if v.as_object()
            .ok_or("Expected facade_detail object")?
            .keys()
            .any(|k| {
                !matches!(
                    k.as_str(),
                    "center"
                        | "radius_m"
                        | "rows"
                        | "mode"
                        | "view"
                        | "window"
                        | "door"
                        | "infill"
                        | "recess_m"
                )
            })
        {
            return Err("Unknown facade_detail parameter".into());
        }
        let ll: [f64; 2] = serde_json::from_value(v["center"].clone()).map_err(error)?;
        let center = frame.xy(P::from_array(ll));
        let radius = v["radius_m"].as_f64().ok_or("Missing radius_m")?;
        let rows = v
            .get("rows")
            .map_or(Some(6), Value::as_u64)
            .ok_or("Expected integer rows")?;
        if !center.abs().cmple(frame.half).all()
            || !(1.0..=500.).contains(&radius)
            || !(1..=40).contains(&rows)
        {
            return Err("Use [longitude,latitude] in bounds, radius_m 1..500, rows 1..40".into());
        }
        Ok(Self {
            center,
            radius,
            rows: rows as usize,
            kit: kit::Kit::read(v)?,
        })
    }
    pub fn key(self) -> Value {
        let mut key = json!({"center_local_m":self.center.to_array(),"radius_m":self.radius,"rows":self.rows,"version":1});
        if let Some(kit) = self.kit {
            key["version"] = json!(2);
            key["kit"] = kit.key();
        }
        key
    }
    pub fn near(self, p: P, q: P) -> bool {
        let edge = q - p;
        let t = (self.center - p).dot(edge) / edge.length_squared().max(1e-12);
        self.center.distance(p + edge * t.clamp(0., 1.)) <= self.radius
    }
    pub fn applies(self, a: &Feature) -> bool {
        matches!(a.kind, Kind::Block { .. })
            && self.center.clamp(a.lo, a.hi).distance(self.center) <= self.radius
            && a.rings[0].windows(2).any(|w| self.near(w[0], w[1]))
    }

    pub(super) fn dress(
        self,
        mesh: &mut glb::Mesh,
        [a, b, c, d]: [V; 4],
        mat: usize,
        bays: usize,
        floors: usize,
    ) -> Result<()> {
        let w = b.distance(a) / bays as f64;
        let h = d.distance(a) / floors as f64;
        if !(1.1..=6.).contains(&w) || !(1.9..=7.).contains(&h) {
            return Ok(());
        }
        let rows = floors.min(self.rows);
        let out = (b - a).cross(d - a).normalize_or_zero();
        if out == V::ZERO {
            return Ok(());
        }
        let point = |x: f64, z: f64| {
            let u = x / bays as f64;
            a.lerp(b, u).lerp(d.lerp(c, u), z / floors as f64)
        };
        // Open back against the existing wall. The four returns cast shadows.
        let mut trim = |material, x0, x1, z0, z1, depth: f64| -> Result<()> {
            if mesh.trim_pieces >= 80_000 {
                return Err("Too many facade details in one tile, reduce radius_m or rows".into());
            }
            let back = [point(x0, z0), point(x1, z0), point(x1, z1), point(x0, z1)];
            let front = back.map(|v| v + out * depth);
            mesh.face(material, &front, None);
            for i in 0..4 {
                let j = (i + 1) % 4;
                mesh.face(material, &[back[i], back[j], front[j], front[i]], None);
            }
            mesh.trim_pieces += 1;
            Ok(())
        };
        let end = bays as f64;
        if mat >= 20 {
            let metal = if mat == 22 { 28 } else { 27 };
            let half = if mat == 21 { 0.055 } else { 0.028 };
            for k in 0..=bays {
                let x = k as f64;
                trim(
                    metal,
                    (x - half).max(0.),
                    (x + half).min(end),
                    0.,
                    rows as f64,
                    if mat == 21 { 0.24 } else { 0.11 },
                )?;
            }
            for row in 0..rows {
                let z = row as f64;
                let level = z + 0.72;
                trim(
                    metal,
                    0.,
                    end,
                    level - 0.013,
                    level + 0.013,
                    if mat == 22 { 0.48 } else { 0.08 },
                )?;
            }
        } else {
            let material = if matches!(mat, 18 | 19) { 29 } else { 26 };
            let (inset, sill, head) = match mat {
                16 => (5., 5., 26.),
                17 => (3., 4., 28.),
                18 => (4., 5., 25.),
                _ => (6., 6., 27.),
            };
            for row in 0..rows {
                let z = row as f64;
                let lo = z + sill / 32.;
                let hi = z + head / 32.;
                for k in 0..bays {
                    let l = k as f64 + inset / 32.;
                    let r = (k + 1) as f64 - inset / 32.;
                    trim(material, l, r, lo - 0.041, lo, 0.19)?;
                    trim(material, l, r, hi, hi + 0.045, 0.13)?;
                    if mat != 19 {
                        trim(material, l, l + 0.038, lo, hi, 0.085)?;
                        trim(material, r - 0.038, r, lo, hi, 0.085)?;
                    }
                }
                if row + 1 == floors || (mat == 18 && row % 3 == 2) {
                    trim(material, 0., end, z + 0.94, z + 1., 0.25)?;
                }
            }
        }
        Ok(())
    }
}
