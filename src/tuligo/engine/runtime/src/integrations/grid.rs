// Adapted under MIT from Grid4D/crates/geom/src/deform.rs. See Grid4D.LICENSE and integrations.json.
use glam::{Quat, Vec3};
/// What a deformer does outside its box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DeformerMode {
    /// The box's part is deformed; what lies beyond follows along.
    #[default]
    Limited,
    /// Only points inside the box move.
    WithinBox,
    /// Everything is deformed as if the box had no end.
    Unlimited,
}
/// Where a Bend starts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BendOrigin {
    /// At the box's bottom: the top bends over.
    #[default]
    Bottom,
    /// At its centre, both halves curling the same way.
    CenterC,
    /// At its centre, the halves curling opposite ways.
    CenterS,
    /// At its top: the bottom bends.
    Top,
}
/// The Bend deformer's parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bend {
    /// The box, centred on the origin (cm).
    pub size: Vec3,
    pub mode: DeformerMode,
    /// How far the box's height bends round (radians).
    pub strength: f32,
    /// The bend's direction about Y (radians; 0 = towards +X).
    pub angle: f32,
    /// The bent part keeps its length (else its ends stay the height apart).
    pub keep_length: bool,
    pub origin: BendOrigin,
}

impl Default for Bend {
    fn default() -> Self {
        Self {
            size: Vec3::splat(250.0),
            mode: DeformerMode::Limited,
            strength: 0.0,
            angle: 0.0,
            keep_length: false,
            origin: BendOrigin::Bottom,
        }
    }
}

impl Bend {
    /// `point` (in the deformer's space) bent.
    #[must_use]
    pub fn apply(&self, point: Vec3) -> Vec3 {
        let height = self.size.y.abs();
        if self.strength.abs() < 1e-6 || height < 1e-6 || !point.is_finite() {
            return point;
        }
        if self.mode == DeformerMode::WithinBox && !inside(point, self.size) {
            return point;
        }
        let unlimited = self.mode == DeformerMode::Unlimited;
        // Bend towards +X in a frame turned by the angle.
        let q = Quat::from_rotation_y(-self.angle) * point;
        let half = height * 0.5;
        let column = |p: Vec3, length: f32, theta: f32| {
            bend_column(p, length, theta, self.keep_length, unlimited)
        };
        let bent = match self.origin {
            BendOrigin::Bottom => {
                let lifted = column(q + Vec3::Y * half, height, self.strength);
                lifted - Vec3::Y * half
            }
            BendOrigin::Top => {
                let flipped = Vec3::new(q.x, -q.y, q.z) + Vec3::Y * half;
                let b = column(flipped, height, self.strength) - Vec3::Y * half;
                Vec3::new(b.x, -b.y, b.z)
            }
            BendOrigin::CenterC | BendOrigin::CenterS => {
                // Each half turns through half the strength from the centre.
                let theta = self.strength * 0.5;
                if q.y >= 0.0 {
                    column(q, half, theta)
                } else if self.origin == BendOrigin::CenterC {
                    let b = column(Vec3::new(q.x, -q.y, q.z), half, theta);
                    Vec3::new(b.x, -b.y, b.z)
                } else {
                    let b = column(Vec3::new(-q.x, -q.y, q.z), half, theta);
                    Vec3::new(-b.x, -b.y, b.z)
                }
            }
        };
        Quat::from_rotation_y(self.angle) * bent
    }
}
/// The Twist deformer's parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Twist {
    pub size: Vec3,
    pub mode: DeformerMode,
    /// How far the box's top turns relative to its bottom (radians).
    pub angle: f32,
}

impl Default for Twist {
    fn default() -> Self {
        Self {
            size: Vec3::splat(250.0),
            mode: DeformerMode::Limited,
            angle: 0.0,
        }
    }
}

impl Twist {
    /// `point` (in the deformer's space) turned about Y by its height.
    #[must_use]
    pub fn apply(&self, point: Vec3) -> Vec3 {
        let Some(t) = along(point, self.size, self.mode) else {
            return point;
        };
        Quat::from_rotation_y(self.angle * t) * point
    }
}
/// How a Taper or Bulge eases its effect.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shape {
    /// 0 – any (1.0 = 100 %).
    pub curvature: f32,
    /// Soft ends.
    pub fillet: bool,
}

impl Shape {
    fn ease(self, value: f32) -> f32 {
        if self.fillet {
            value * value * (3.0 - 2.0 * value)
        } else {
            value
        }
    }
}

/// The Taper deformer's parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Taper {
    pub size: Vec3,
    pub mode: DeformerMode,
    /// How much narrower the top gets (1.0 = 100 %: to a point).
    pub strength: f32,
    pub shape: Shape,
}

impl Default for Taper {
    fn default() -> Self {
        Self {
            size: Vec3::splat(250.0),
            mode: DeformerMode::Limited,
            strength: 0.0,
            shape: Shape::default(),
        }
    }
}

impl Taper {
    /// The scale of distances from the Y axis at `t` through the box's height.
    #[must_use]
    pub fn factor(&self, t: f32) -> f32 {
        // Inside the box: the eased curve; beyond it (Unlimited): straight on.
        let g = if (0.0..=1.0).contains(&t) {
            self.shape.ease(t.powf(1.0 + self.shape.curvature.max(0.0)))
        } else {
            t
        };
        (1.0 - self.strength * g).max(0.0)
    }

    /// `point` (in the deformer's space) tapered.
    #[must_use]
    pub fn apply(&self, point: Vec3) -> Vec3 {
        let Some(t) = along(point, self.size, self.mode) else {
            return point;
        };
        let k = self.factor(t);
        Vec3::new(point.x * k, point.y, point.z * k)
    }
}
/// The Bulge deformer's parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bulge {
    pub size: Vec3,
    pub mode: DeformerMode,
    /// How much wider the middle gets (1.0 = 100 %: twice as wide).
    pub strength: f32,
    pub shape: Shape,
}

impl Default for Bulge {
    fn default() -> Self {
        Self {
            size: Vec3::splat(250.0),
            mode: DeformerMode::Limited,
            strength: 0.0,
            shape: Shape::default(),
        }
    }
}

impl Bulge {
    /// The scale of distances from the Y axis at `t` through the box's height.
    #[must_use]
    pub fn factor(&self, t: f32) -> f32 {
        let unlimited = self.mode == DeformerMode::Unlimited;
        if !unlimited && !(0.0..=1.0).contains(&t) {
            return 1.0;
        }
        let u = (2.0 * t - 1.0).abs();
        let b = 1.0 - u.powf(2.0 + 2.0 * self.shape.curvature.max(0.0));
        let b = if (0.0..=1.0).contains(&b) {
            self.shape.ease(b)
        } else {
            b
        };
        (1.0 + self.strength * b).max(0.0)
    }

    /// `point` (in the deformer's space) swollen.
    #[must_use]
    pub fn apply(&self, point: Vec3) -> Vec3 {
        let Some(t) = along(point, self.size, self.mode) else {
            return point;
        };
        let k = self.factor(t);
        Vec3::new(point.x * k, point.y, point.z * k)
    }
}
/// How far through the box's height `point` is (0 at the bottom, 1 at the
/// top), as the mode reads it: clamped to the box (Limited), as it is
/// (Unlimited); `None` for a point a Within Box deformer leaves alone.
fn along(point: Vec3, size: Vec3, mode: DeformerMode) -> Option<f32> {
    let height = size.y.abs();
    if height < 1e-6 || !point.is_finite() {
        return None;
    }
    let t = (point.y + height * 0.5) / height;
    match mode {
        DeformerMode::Limited => Some(t.clamp(0.0, 1.0)),
        DeformerMode::Unlimited => Some(t),
        DeformerMode::WithinBox => inside(point, size).then_some(t),
    }
}

/// Bends the column starting at y = 0 with `length` through `theta` towards +X:
/// a point `s` along it turns through `theta · s / length` on a circle.
fn bend_column(p: Vec3, length: f32, theta: f32, keep_length: bool, unlimited: bool) -> Vec3 {
    // The circle the centre line follows: as long as the column, or with its
    // chord as long as the column.
    let radius = if keep_length {
        length / theta
    } else {
        let half_sine = (theta * 0.5).sin();
        if half_sine.abs() < 1e-3 {
            length / theta
        } else {
            length / (2.0 * half_sine)
        }
    };
    let s = p.y;
    let inside = if unlimited { s } else { s.clamp(0.0, length) };
    let beyond = s - inside;
    let phi = theta * inside / length;
    let (sin, cos) = phi.sin_cos();
    let r = radius - p.x;
    let on_circle = Vec3::new(radius - r * cos, r * sin, p.z);
    // Beyond the column: straight on along the bend's end.
    on_circle + Vec3::new(sin, cos, 0.0) * beyond
}

fn inside(p: Vec3, size: Vec3) -> bool {
    let half = size.abs() * 0.5;
    p.x.abs() <= half.x + 1e-4 && p.y.abs() <= half.y + 1e-4 && p.z.abs() <= half.z + 1e-4
}
