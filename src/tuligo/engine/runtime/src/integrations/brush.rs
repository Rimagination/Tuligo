// Adapted under MIT from clide3d/src/brush/curve.rs. See clide3d.LICENSE and integrations.json.
use std::sync::Arc;
/// Most points in a custom curve.
pub const MAX_CURVE_POINTS: usize = 16;
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Preset {
    #[default]
    Smooth,
    Linear,
    Sharp,
    Flat,
    Sphere,
}

impl Preset {
    fn eval(self, t: f32) -> f32 {
        match self {
            Preset::Smooth => {
                let x = (1.0 - t * t).max(0.0);
                x * x
            }
            Preset::Linear => (1.0 - t).max(0.0),
            Preset::Sharp => (1.0 - t).max(0.0).powi(2),
            Preset::Flat => 1.0 - smooth01((t - 0.9) / 0.1),
            Preset::Sphere => (1.0 - t * t).max(0.0).sqrt(),
        }
    }
}

fn smooth01(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The authored falloff (see the module doc).
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Falloff {
    pub preset: Preset,
    /// [t, value] points, t rising from 0 to 1; replaces the preset.
    pub curve: Option<Vec<[f32; 2]>>,
    pub focal_shift: f32,
}
impl Falloff {
    pub fn validate(&self) -> Result<(), String> {
        if !self.focal_shift.is_finite() || self.focal_shift.abs() > 1.0 {
            return Err("focal_shift must be -1..1".into());
        }
        if let Some(c) = &self.curve {
            if !(2..=MAX_CURVE_POINTS).contains(&c.len()) {
                return Err(format!(
                    "a falloff curve needs 2 to {MAX_CURVE_POINTS} [t, value] points"
                ));
            }
            if c.iter().any(|[t, v]| {
                !t.is_finite()
                    || !v.is_finite()
                    || !(0.0..=1.0).contains(t)
                    || !(0.0..=1.0).contains(v)
            }) {
                return Err("falloff curve points must be [t, value] with both 0..1".into());
            }
            if c.windows(2).any(|w| w[1][0] <= w[0][0]) {
                return Err("falloff curve t values must rise".into());
            }
        }
        Ok(())
    }

    /// The curve a stroke evaluates.
    pub fn resolve(&self) -> Curve {
        let shape = match &self.curve {
            Some(points) => Shape::Points(Arc::new(Monotone::new(points))),
            None => Shape::Preset(self.preset),
        };
        Curve::Shaped {
            shape,
            power: (-2.0 * self.focal_shift).exp2(),
        }
    }
}
#[derive(Clone, PartialEq, Debug)]
pub enum Curve {
    Shaped { shape: Shape, power: f32 },
}

#[derive(Clone, PartialEq, Debug)]
pub enum Shape {
    Preset(Preset),
    Points(Arc<Monotone>),
}
impl Curve {
    pub fn weight(&self, d: f32, radius: f32) -> f32 {
        self.eval(d / radius)
    }
    /// The weight at `t` = distance / radius.
    pub fn eval(&self, t: f32) -> f32 {
        match self {
            Curve::Shaped { shape, power } => {
                if t.is_nan() || t >= 1.0 {
                    return 0.0;
                }
                let t = t.max(0.0);
                let t = if *power == 1.0 { t } else { t.powf(*power) };
                match shape {
                    Shape::Preset(p) => p.eval(t),
                    Shape::Points(m) => m.eval(t),
                }
            }
        }
    }
}
/// A monotone cubic (Fritsch-Carlson) through [x, y] points: it never
/// overshoots, so a falling curve keeps falling. Flat beyond the ends.
#[derive(Clone, PartialEq, Debug)]
pub struct Monotone {
    xs: Vec<f32>,
    ys: Vec<f32>,
    slopes: Vec<f32>,
}

impl Monotone {
    pub fn new(points: &[[f32; 2]]) -> Monotone {
        let xs: Vec<f32> = points.iter().map(|p| p[0]).collect();
        let ys: Vec<f32> = points.iter().map(|p| p[1]).collect();
        let n = xs.len();
        let secant: Vec<f32> = (0..n.saturating_sub(1))
            .map(|i| (ys[i + 1] - ys[i]) / (xs[i + 1] - xs[i]))
            .collect();
        let mut slopes = vec![0.0; n];
        if n >= 2 {
            slopes[0] = secant[0];
            slopes[n - 1] = secant[n - 2];
        }
        for i in 1..n.saturating_sub(1) {
            slopes[i] = if secant[i - 1] * secant[i] <= 0.0 {
                0.0
            } else {
                (secant[i - 1] + secant[i]) * 0.5
            };
        }
        for i in 0..n.saturating_sub(1) {
            if secant[i] == 0.0 {
                slopes[i] = 0.0;
                slopes[i + 1] = 0.0;
                continue;
            }
            let (a, b) = (slopes[i] / secant[i], slopes[i + 1] / secant[i]);
            let h = a * a + b * b;
            if h > 9.0 {
                let k = 3.0 / h.sqrt();
                slopes[i] = k * a * secant[i];
                slopes[i + 1] = k * b * secant[i];
            }
        }
        Monotone { xs, ys, slopes }
    }

    pub fn eval(&self, x: f32) -> f32 {
        let n = self.xs.len();
        if x <= self.xs[0] {
            return self.ys[0];
        }
        if x >= self.xs[n - 1] {
            return self.ys[n - 1];
        }
        let i = self.xs.partition_point(|v| *v <= x) - 1;
        let h = self.xs[i + 1] - self.xs[i];
        let s = (x - self.xs[i]) / h;
        let (s2, s3) = (s * s, s * s * s);
        let h00 = 2.0 * s3 - 3.0 * s2 + 1.0;
        let h10 = s3 - 2.0 * s2 + s;
        let h01 = -2.0 * s3 + 3.0 * s2;
        let h11 = s3 - s2;
        h00 * self.ys[i]
            + h10 * h * self.slopes[i]
            + h01 * self.ys[i + 1]
            + h11 * h * self.slopes[i + 1]
    }
}
