//! Non-destructive stacks on authored parts. All inputs are Z-up metres.
use super::{number, require, shape, vector, Result};
use crate::integrations::{brush, grid};
use glam::{Mat3, Vec3};
use rayon::prelude::*;
use serde_json::Value;

enum Op {
    Bend(grid::Bend),
    Twist(grid::Twist),
    Taper(grid::Taper),
    Bulge(grid::Bulge),
    Dab {
        radius: f32,
        delta: Vec3,
        falloff: brush::Curve,
    },
}
struct Layer {
    center: Vec3,
    span: f32,
    op: Op,
}
fn gltf(v: Vec3) -> Vec3 {
    Vec3::new(v.x, v.z, -v.y)
}
fn falloff(s: &Value) -> Result<brush::Curve> {
    use brush::Preset::*;
    let mut f = brush::Falloff {
        focal_shift: number(s, "focal_shift", 0., -1., 1.)?,
        ..Default::default()
    };
    if s["falloff"].is_array() {
        f.curve = Some(
            serde_json::from_value(s["falloff"].clone())
                .map_err(|_| "Use [distance, weight] pairs")?,
        );
        f.validate()?;
        let points = f.curve.as_ref().unwrap();
        if points[0] != [0., 1.] || points.last() != Some(&[1., 0.]) {
            return Err("Falloff must run from [0,1] to [1,0]".into());
        }
    } else if let Some(v) = s.get("falloff") {
        f.preset = match v.as_str() {
            Some("smooth") => Smooth,
            Some("sharp") => Sharp,
            Some("linear") => Linear,
            Some("flat") => Flat,
            Some("sphere") => Sphere,
            _ => return Err("Invalid brush falloff".into()),
        };
    }
    Ok(f.resolve())
}
impl Layer {
    fn parse(s: &Value) -> Result<Self> {
        let center = gltf(vector(s, "center_m")?);
        let kind = s["op"].as_str().ok_or("Expected modifier op")?;
        let scalar = |k, lo, hi| number(s, k, f32::NAN, lo, hi);
        if kind == "dab" {
            require(
                s,
                &[
                    "op",
                    "center_m",
                    "radius_m",
                    "offset_m",
                    "falloff",
                    "focal_shift",
                ],
            )?;
            let radius = scalar("radius_m", 1e-6, 1e6)?;
            let delta = gltf(vector(s, "offset_m")?);
            if delta.length() >= radius || delta == Vec3::ZERO {
                return Err("Brush offset must be nonzero and shorter than its radius".into());
            }
            return Ok(Self {
                center,
                span: radius,
                op: Op::Dab {
                    radius,
                    delta,
                    falloff: falloff(s)?,
                },
            });
        }
        let span = scalar("span_m", 1e-5, 1e6)?;
        let size = Vec3::splat(span);
        let op = match kind {
            "bend" => {
                require(
                    s,
                    &["op", "center_m", "span_m", "degrees", "direction", "origin"],
                )?;
                let origin = match s.get("origin").map(Value::as_str) {
                    None | Some(Some("bottom")) => grid::BendOrigin::Bottom,
                    Some(Some("top")) => grid::BendOrigin::Top,
                    Some(Some("center_c")) => grid::BendOrigin::CenterC,
                    Some(Some("center_s")) => grid::BendOrigin::CenterS,
                    _ => return Err("Unknown bend origin".into()),
                };
                Op::Bend(grid::Bend {
                    size,
                    origin,
                    keep_length: true,
                    strength: scalar("degrees", -360., 360.)?.to_radians(),
                    angle: number(s, "direction", 0., -360., 360.)?.to_radians(),
                    ..Default::default()
                })
            }
            "twist" => {
                require(s, &["op", "center_m", "span_m", "degrees"])?;
                Op::Twist(grid::Twist {
                    size,
                    angle: scalar("degrees", -720., 720.)?.to_radians(),
                    ..Default::default()
                })
            }
            "taper" | "bulge" => {
                require(s, &["op", "center_m", "span_m", "strength", "curvature"])?;
                let shape = grid::Shape {
                    fillet: true,
                    curvature: number(s, "curvature", 0., 0., 10.)?,
                };
                let strength = scalar("strength", -0.95, 0.95)?;
                if kind == "taper" {
                    Op::Taper(grid::Taper {
                        size,
                        shape,
                        strength,
                        ..Default::default()
                    })
                } else {
                    Op::Bulge(grid::Bulge {
                        size,
                        shape,
                        strength,
                        ..Default::default()
                    })
                }
            }
            _ => return Err(format!("Unsupported modifier {kind}")),
        };
        Ok(Self { center, span, op })
    }
    fn map(&self, q: Vec3) -> Vec3 {
        match &self.op {
            Op::Dab {
                radius,
                delta,
                falloff,
            } => q + *delta * falloff.weight(q.length(), *radius),
            Op::Taper(p) => p.apply(q),
            Op::Bulge(p) => p.apply(q),
            Op::Twist(p) => p.apply(q),
            Op::Bend(p) => p.apply(q),
        }
    }
    fn transform(&self, p: &mut [f32; 3], n: &mut [f32; 3], t: &mut [f32; 4]) -> Result<()> {
        let q = Vec3::from(*p) - self.center;
        if matches!(&self.op,Op::Dab{radius,..} if q.length()>=*radius) {
            return Ok(());
        }
        // Transport UV tangents and inverse-transpose normals through the same
        // field. Differential sampling leaves duplicate seam vertices coincident.
        let h = (self.span * 0.0002).max(q.abs().max_element() * 0.00005);
        let d = |a| (self.map(q + a * h) - self.map(q - a * h)) / (2. * h);
        let j = Mat3::from_cols(d(Vec3::X), d(Vec3::Y), d(Vec3::Z));
        let dest = self.center + self.map(q);
        if !dest.is_finite() || !j.is_finite() || j.determinant() <= 1e-6 {
            return Err(
                "Collapsed or inverted deformation. Reduce strength or enlarge span.".into(),
            );
        }
        let normal = (j.inverse().transpose() * Vec3::from(*n))
            .try_normalize()
            .ok_or("Invalid modified normal")?;
        let u = j * Vec3::new(t[0], t[1], t[2]);
        let tangent = (u - normal * normal.dot(u))
            .try_normalize()
            .ok_or("Invalid modified tangent")?;
        *p = dest.to_array();
        *n = normal.to_array();
        t[..3].copy_from_slice(&tangent.to_array());
        Ok(())
    }
}
fn stack(items: &Value) -> Result<&[Value]> {
    items
        .as_array()
        .filter(|xs| (1..=32).contains(&xs.len()))
        .map(Vec::as_slice)
        .ok_or("Expected 1..32 modifiers per part".into())
}
pub fn check(items: &Value) -> Result<Vec<String>> {
    stack(items)?
        .iter()
        .map(|s| {
            Layer::parse(s)?;
            Ok(s["op"].as_str().unwrap().to_owned())
        })
        .collect()
}
fn base(s: &Value) -> Value {
    let mut out = s.clone();
    out.as_object_mut().unwrap().remove("modifiers");
    out
}
pub fn build(spec: &Value, profile: Option<&Value>) -> Result<shape::Mesh> {
    // A coat follows the ring's stack before adding its own details.
    let mut ops = Vec::new();
    for item in profile.into_iter().chain([spec]) {
        if let Some(v) = item.get("modifiers") {
            for s in stack(v)? {
                ops.push(Layer::parse(s)?)
            }
        }
    }
    if ops.is_empty() {
        return shape::build(spec, profile);
    }
    let mut mesh = shape::build(&base(spec), profile.map(base).as_ref())?;
    mesh.pos
        .par_iter_mut()
        .zip(&mut mesh.norm)
        .zip(&mut mesh.tangent)
        .try_for_each(|((p, n), t)| -> Result<()> {
            for op in &ops {
                op.transform(p, n, t)?
            }
            Ok(())
        })?;
    Ok(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn stack_in_world_metres() {
        let mut p = [1., 1., 0.];
        let mut n = [1., 0., 0.];
        let mut t = [0., 1., 0., 1.];
        let s = json!({"op":"twist","center_m":[0,0,0],"span_m":2,"degrees":180});
        Layer::parse(&s)
            .unwrap()
            .transform(&mut p, &mut n, &mut t)
            .unwrap();
        assert!((p[0] + 1.).abs() < 1e-5 && n[0] < -0.99 && t[3] == 1.);
        let dot = Vec3::from(n).dot(Vec3::new(t[0], t[1], t[2]));
        assert!(dot.abs() < 1e-5);
    }
    #[test]
    fn clide_custom_pressure() {
        let s = json!({"op":"dab","center_m":[0,0,0],"radius_m":1,"offset_m":[0,0,-0.1],
            "falloff":[[0,1],[0.5,0.3],[1,0]]});
        let op = Layer::parse(&s).unwrap();
        assert!((op.map(Vec3::X * 0.5).y + 0.03).abs() < 1e-6);
        assert_eq!(op.map(Vec3::X), Vec3::X);
        assert!(
            check(&json!([{"op":"dab","center_m":[0,0,0],"radius_m":1,"offset_m":[1,0,0]}]))
                .is_err()
        )
    }
}
