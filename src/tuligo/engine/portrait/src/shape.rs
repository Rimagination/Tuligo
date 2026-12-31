//! The control cage is in head space, in millimetres. This binding belongs
//! to the neutral Yan mesh, not to the GNM vertex order.
use crate::Result;
use glam::{Mat3, Vec3 as V};
use serde_json::Value;

struct Handle {
    p: V,
    d: V,
    falloff: f32,
}
pub struct Cage {
    handles: Vec<Handle>,
}
impl Cage {
    pub fn new(shape: &Value, gain: f32) -> Result<Self> {
        if shape["format"] != "gnm68-mm-v1" || !(0.0..=1.25).contains(&gain) {
            return Err("expected gnm68-mm-v1, strength 0..1.25".into());
        }
        let pts: Vec<[f32; 3]> = serde_json::from_value(shape["points"].clone())?;
        if pts.len() != 68
            || pts
                .iter()
                .flatten()
                .any(|x| !x.is_finite() || x.abs() > 250.)
        {
            return Err("invalid face anchors".into());
        }
        let mut handles = vec![];
        let mut add = |i: usize, p: V, scale: V, r: f32| {
            let mut d = (V::from(pts[i]) - p) * scale;
            d = d.clamp(V::splat(-7.), V::new(7., 10., 6.));
            handles.push(Handle {
                p,
                d: d * gain,
                falloff: 0.5 / (r * r),
            });
        };
        // Redistribute displacement over neighbouring vertices. Limit depth
        // changes inferred from near-frontal images more than in-plane changes.
        let jaw = [
            [68., -10., 23.],
            [66., -34., 21.],
            [62., -54., 22.],
            [58., -68., 26.],
            [52., -81., 36.],
            [42., -93., 51.],
            [31., -104., 62.],
            [16., -113., 75.],
            [0., -116., 81.],
        ];
        for sign in [-1., 1.] {
            for (i, &[x, y, z]) in jaw.iter().enumerate() {
                if i == 8 && sign > 0. {
                    continue;
                }
                add(
                    if sign < 0. { i } else { 16 - i },
                    V::new(sign * x, y, z),
                    V::new(0.83, 0.86, 0.18),
                    19.,
                );
            }
            add(
                if sign < 0. { 48 } else { 54 },
                V::new(sign * 23., -70., 91.),
                V::new(0.92, 0.87, 0.3),
                16.,
            );
            add(
                if sign < 0. { 31 } else { 35 },
                V::new(sign * 15., -46., 100.),
                V::new(0.85, 0.65, 0.45),
                12.,
            );
            add(
                if sign < 0. { 19 } else { 24 },
                V::new(sign * 33., 19., 93.),
                V::new(0.38, 0.38, 0.36),
                13.,
            );
        }
        add(30, V::new(0., -35., 116.), V::new(0.7, 0.56, 0.25), 11.);
        add(51, V::new(0., -62., 98.), V::new(0.6, 0.85, 0.25), 12.);
        add(57, V::new(0., -77., 96.), V::new(0.6, 0.85, 0.25), 12.);
        Ok(Self { handles })
    }
    fn delta(&self, p: V) -> V {
        fn smooth(x: f32) -> f32 {
            let a = x.clamp(0., 1.);
            a * a * (3. - 2. * a)
        }
        let fade =
            smooth((p.z + 9.) / 37.) * smooth((p.y + 141.) / 35.) * smooth((49. - p.y) / 23.);
        if fade == 0. {
            return V::ZERO;
        }
        let eye = ((p.x.abs() - 32.) / 18.).powi(2) + ((p.y - 2.) / 8.).powi(2);
        let mask = fade * smooth((eye - 1.) / 3.);
        if mask == 0. {
            return V::ZERO;
        }
        let mut sum = V::ZERO;
        let mut weights = 0.18;
        for h in &self.handles {
            let t = p.distance_squared(h.p) * h.falloff;
            if t > 12. {
                continue;
            }
            let w = (-t).exp();
            sum += h.d * w;
            weights += w;
        }
        sum * (mask / weights)
    }
    pub fn deform(&self, pos: V, n: V, t: Option<V>) -> (V, V, Option<V>) {
        fn local(v: V) -> V {
            V::new(-v.z, v.y, v.x)
        }
        fn world(v: V) -> V {
            V::new(v.z, v.y, -v.x)
        }
        let p = local(pos) * 1000.;
        let d = self.delta(p);
        if d.length_squared() < 1e-10 {
            return (pos, n, t);
        }
        // Transform normals by the inverse transpose of the field Jacobian.
        // Both sides of a UV seam therefore see the identical normal.
        let col = |v: V| v + self.delta(p + v * 0.5) - self.delta(p - v * 0.5);
        let j = Mat3::from_cols(col(V::X), col(V::Y), col(V::Z));
        let normal = world(j.inverse().transpose() * local(n)).normalize();
        let tangent = t.map(|v| {
            world(j * local(v))
                .reject_from_normalized(normal)
                .normalize()
        });
        (world(p + d) * 0.001, normal, tangent)
    }
}
