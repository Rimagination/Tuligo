//! Rectangular facade modules in metre coordinates. Select LOD before tessellating.
//! The atlas is a replacement for a bay, never a wall behind a cut.
use super::*;
use glb::Mesh;

#[derive(Clone, Copy)]
struct View {
    eye: V,
    forward: V,
    right: V,
    up: V,
    half: P,
    focal: f64,
}
fn number(v: &Value, name: &str, default: f64, lo: f64, hi: f64) -> Result<f64> {
    v.get(name)
        .map_or(Some(default), Value::as_f64)
        .filter(|x| (lo..=hi).contains(x))
        .ok_or_else(|| format!("Expected {name} in {lo}..{hi}"))
}
impl View {
    fn read(v: &Value) -> Result<Self> {
        if v.as_object()
            .ok_or("Auto detail requires a view object")?
            .keys()
            .any(|k| {
                !matches!(
                    k.as_str(),
                    "eye_m" | "target_m" | "width" | "height" | "lens_mm" | "sensor_mm"
                )
            })
        {
            return Err(
                "Expected eye_m, target_m, width, height, lens_mm and sensor_mm in view".into(),
            );
        }
        let point = |key: &str| -> Result<V> {
            let a: [f64; 3] = serde_json::from_value(v[key].clone()).map_err(error)?;
            if a.iter().any(|x| x.abs() > 1e6) {
                return Err("View position out of range".into());
            }
            Ok(V::from_array(a))
        };
        let eye = point("eye_m")?;
        let forward = (point("target_m")? - eye)
            .try_normalize()
            .ok_or("View has no direction")?;
        let right = forward.cross(V::Z).try_normalize().unwrap_or(V::X);
        let up = right.cross(forward);
        let dim = |k: &str| {
            v[k].as_u64()
                .filter(|x| (64..=16384).contains(x))
                .ok_or("Use view width and height in 64..16384")
        };
        let half = P::new(dim("width")? as f64, dim("height")? as f64) * 0.5;
        let focal = half.x * 2. * number(v, "lens_mm", 35., 1., 2000.)?
            / number(v, "sensor_mm", 36., 1., 200.)?;
        Ok(Self {
            eye,
            forward,
            right,
            up,
            half,
            focal,
        })
    }
    fn level(self, p: V, normal: V, w: f64, h: f64) -> usize {
        let d = p - self.eye;
        let z = d.dot(self.forward);
        let facing = -normal.dot(d);
        // Keep a guard band for reveals, nearby shadows and partially visible bays.
        let margin = w.hypot(h) * 0.5 + 1.;
        let span = self.half * 1.15 / self.focal * (z + margin) + P::splat(margin);
        if facing <= 0.
            || z < -margin
            || d.dot(self.right).abs() > span.x
            || d.dot(self.up).abs() > span.y
        {
            return 2;
        }
        let range = d.length().max(0.1);
        let pixels = w.min(h) * self.focal / range * (facing / range).sqrt();
        if pixels >= 24. {
            0
        } else if pixels >= 9. {
            1
        } else {
            2
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Kit {
    view: Option<View>,
    window: &'static str,
    door: &'static str,
    open: bool,
    depth: f64,
}
fn choice(v: &Value, k: &str, values: &[&'static str]) -> Result<&'static str> {
    match v.get(k) {
        None => Ok(values[0]),
        Some(x) => values
            .iter()
            .copied()
            .find(|&s| x.as_str() == Some(s))
            .ok_or_else(|| format!("Use {} for {k}", values.join(", "))),
    }
}
impl Kit {
    pub(super) fn read(v: &Value) -> Result<Option<Self>> {
        let mode = choice(v, "mode", &["trim", "openings", "auto"])?;
        if mode == "trim" {
            if ["window", "door", "infill", "view", "recess_m"]
                .iter()
                .any(|k| v.get(k).is_some())
            {
                return Err("Use openings or auto mode to configure facade components".into());
            }
            return Ok(None);
        }
        if mode != "auto" && v.get("view").is_some() {
            return Err("Only auto mode accepts a view".into());
        }
        Ok(Some(Self {
            view: if mode == "auto" {
                Some(View::read(&v["view"])?)
            } else {
                None
            },
            window: choice(
                v,
                "window",
                &["auto", "casement", "sash", "picture", "curtain"],
            )?,
            door: choice(v, "door", &["double", "single", "none"])?,
            open: choice(v, "infill", &["glazed", "open"])? == "open",
            depth: number(v, "recess_m", 0.22, 0.06, 0.6)?,
        }))
    }
    pub(super) fn key(self) -> Value {
        json!({"window":self.window,"door":self.door,"open":self.open,"recess_m":self.depth,
            "view":self.view.map(|v|json!({"eye_m":v.eye.to_array(),"forward":v.forward.to_array(),
                "focal_px":v.focal,"half_px":v.half.to_array()}))})
    }
    // Windows of one style share a frame, a bar layout and a sill profile.
    fn window(self, mat: usize) -> &'static str {
        match (self.window, mat) {
            (_, 22) => "shop",
            ("auto", 19) => "sash",
            ("auto", 17) => "picture",
            ("auto", 20 | 21) => "curtain",
            ("auto", _) => "casement",
            (style, _) => style,
        }
    }
}

pub(super) struct Band {
    pub mat: usize,
    pub corners: [V; 4],
    pub count: [usize; 2],
    pub uv: [P; 4],
    pub tint: [f32; 3],
    pub exposure: [f32; 2],
}
#[derive(Clone, Copy)]
struct Rect(f64, f64, f64, f64); // left, bottom, right, top
impl Rect {
    fn corners(self) -> [P; 4] {
        let Self(l, b, r, t) = self;
        [P::new(l, b), P::new(r, b), P::new(r, t), P::new(l, t)]
    }
    fn inset(self, d: f64) -> Self {
        let Self(l, b, r, t) = self;
        Self(l + d, b + d, r - d, t - d)
    }
    // Four disjoint pieces surrounding a rectangular opening.
    fn rim(self, Self(l, b, r, t): Self) -> [Self; 4] {
        let Self(x, y, u, v) = self;
        [
            Self(x, y, l, v),
            Self(r, y, u, v),
            Self(l, y, r, b),
            Self(l, t, r, v),
        ]
    }
}
struct Surface {
    band: Band,
    size: P,
    out: V,
}
impl Surface {
    fn quad(&self, r: Rect, z: f64) -> [V; 4] {
        let [a, b, c, d] = self.band.corners;
        r.corners().map(|p| {
            let f = p / self.size;
            a.lerp(b, f.x).lerp(d.lerp(c, f.x), f.y) + self.out * z
        })
    }
    fn uv(&self, p: P) -> P {
        self.band.uv[0] + (self.band.uv[2] - self.band.uv[0]) * p / self.size
    }
    fn atlas(&self, m: &mut Mesh, r: Rect) {
        let band = &self.band;
        let uv = r.corners().map(|p| self.uv(p));
        let [low, high] = band.exposure;
        let shade = [r.1, r.3].map(|v| low + (high - low) * (v / self.size.y) as f32);
        m.wall(band.mat, self.quad(r, 0.), uv, band.tint, shade)
    }
    fn panel(&self, m: &mut Mesh, mat: usize, r: Rect, z: f64) {
        m.face(mat, &self.quad(r, z), None)
    }
    // Positive extrusion gives outward trim. Negative depth reverses the
    // side normals, so the four reveals face the empty inside of the cut.
    fn sides(&self, m: &mut Mesh, mat: usize, r: Rect, from: f64, to: f64) {
        let a = self.quad(r, from);
        let b = self.quad(r, to);
        for i in 0..4 {
            let j = (i + 1) % 4;
            m.face(mat, &[a[i], a[j], b[j], b[i]], None)
        }
    }
    fn trim(&self, m: &mut Mesh, mat: usize, r: Rect, from: f64, to: f64) {
        self.sides(m, mat, r, from, to);
        self.panel(m, mat, r, to);
        m.trim_pieces += 1;
    }
}

impl Kit {
    pub(super) fn emit(
        self,
        m: &mut Mesh,
        band: Band,
        rows: usize,
        grade: &impl Fn(f64) -> f64,
    ) -> Result<()> {
        let [a, b, _, d] = band.corners;
        let size = P::new(a.distance(b), a.distance(d));
        let [nx, ny] = band.count;
        let (w, h) = (size.x / nx as f64, size.y / ny as f64);
        let normal = (b - a).cross(d - a).normalize_or_zero();
        if !(1.1..=6.).contains(&w) || !(1.9..=7.).contains(&h) || normal == V::ZERO {
            m.wall(band.mat, band.corners, band.uv, band.tint, band.exposure);
            return Ok(());
        }
        let s = Surface {
            band,
            size,
            out: normal,
        };
        let rows = rows.min(ny);
        let style = self.window(s.band.mat);
        let mut any = false;
        let mut levels = vec![2; nx * rows];
        for (i, level) in levels.iter_mut().enumerate() {
            let x = (i % nx) as f64 * w;
            let y = (i / nx) as f64 * h;
            let pick = if let Some(view) = self.view {
                let q = s.quad(Rect(x, y, x + w, y + h), 0.);
                view.level((q[0] + q[2]) * 0.5, normal, w, h)
            } else {
                0
            };
            *level = pick;
            m.openings.lod[pick] += 1;
            any |= pick != 2;
        }
        if m.openings.lod[0] + m.openings.lod[1] > 16000 {
            return Err(
                "More than 16000 cuts in a tile, use auto or reduce radius_m or rows".into(),
            );
        }
        if !any {
            s.atlas(m, Rect(0., 0., size.x, size.y));
            return Ok(());
        }
        if rows < ny {
            s.atlas(m, Rect(0., rows as f64 * h, size.x, size.y));
        }
        for (row, line) in levels.chunks_exact(nx).enumerate() {
            let y = row as f64 * h;
            // Coalesce runs of untouched bays without restarting the UV phase.
            let mut start = 0;
            for (i, &lod) in line.iter().enumerate() {
                if lod == 2 {
                    continue;
                }
                let x = i as f64 * w;
                if i > start {
                    s.atlas(m, Rect(start as f64 * w, y, x, y + h))
                }
                start = i + 1;
                let cell = Rect(x, y, x + w, y + h);
                let mut door = false;
                let hole = if style == "shop" {
                    // Fit the threshold over the highest of three terrain samples.
                    let ground = [0.07, 0.50, 0.93]
                        .into_iter()
                        .map(|u| grade((i as f64 + u) / nx as f64))
                        .fold(0., f64::max)
                        + 0.055;
                    door = i == nx / 2 && self.door != "none" && h - ground >= 2.25 && w >= 1.25;
                    if door {
                        let half = (w * 0.43).min(if self.door == "single" { 0.57 } else { 1.02 });
                        Rect(
                            x + w * 0.5 - half,
                            ground,
                            x + w * 0.5 + half,
                            (ground + 2.72).min(h - 0.18),
                        )
                    } else {
                        Rect(
                            x + 0.09,
                            (ground + 0.26).min(h * 0.36),
                            x + w - 0.09,
                            h * 0.77,
                        )
                    }
                } else if m.atlas.is_some() {
                    let [l, b, r, t] = atlas::opening(s.band.mat);
                    Rect(x + w * l, y + h * b, x + w * r, y + h * t)
                } else {
                    // Leave the original wall texture outside its printed window.
                    let (l, b, t) = match s.band.mat {
                        16 => (5.5, 4.5, 26.5),
                        17 => (3.5, 3.5, 28.5),
                        18 => (4.5, 4.5, 25.5),
                        19 => (6.5, 5.5, 27.5),
                        _ => (1.6, 1.2, 23.5),
                    };
                    Rect(
                        x + w * l / 32.,
                        y + h * b / 32.,
                        x + w * (1. - l / 32.),
                        y + h * t / 32.,
                    )
                };
                m.openings.doors += usize::from(door);
                self.cut(
                    m,
                    &s,
                    cell,
                    hole,
                    if door { "door" } else { style },
                    lod == 0,
                );
                if m.trim_pieces > 80000 {
                    return Err(
                        "More than 80000 trim pieces in a tile, reduce facade detail".into(),
                    );
                }
            }
            if start < nx {
                s.atlas(m, Rect(start as f64 * w, y, size.x, y + h))
            }
        }
        Ok(())
    }
    fn cut(self, m: &mut Mesh, s: &Surface, cell: Rect, hole: Rect, style: &str, full: bool) {
        let Rect(l, b, r, t) = hole;
        let shop = s.band.mat == 22;
        let door = style == "door";
        let surround = match s.band.mat {
            18 | 19 => 29,
            20 | 21 => 27,
            22 => 28,
            _ => 26,
        };
        let frame = if style == "curtain" { 27 } else { 28 };
        for patch in cell.rim(hole) {
            if shop || s.band.mat >= 20 && style != "curtain" {
                s.panel(m, surround, patch, 0.)
            } else {
                s.atlas(m, patch)
            }
        }
        let back = -self.depth;
        s.sides(m, surround, hole, 0., back);
        let pane = if full || !self.open {
            let inner = hole.inset(if shop { 0.076 } else { 0.052 });
            let front = if full { back + 0.035 } else { back };
            for part in hole.rim(inner) {
                s.panel(m, frame, part, front)
            }
            if full {
                s.sides(m, frame, inner, front, back);
            }
            m.trim_pieces += 1;
            inner
        } else {
            hole
        };
        // An empty infill omits the entire leaf, glazing and all crossing bars.
        if !self.open {
            let shade = if shop || (cell.0 * 23. + cell.1 * 7.).round() as usize % 5 == 0 {
                31
            } else {
                30
            };
            if m.atlas.is_some() {
                let mut origin = s.uv(P::new(cell.0, cell.3));
                if !shop && s.band.mat != 22 && m.atlas.as_ref().is_some_and(|a| a.detailed) {
                    // Keep each recess and its frame fixed. Pick the curtain/interior
                    // from a stable bay on the same sheet, independent of the camera.
                    origin = atlas::interior(s.band.mat, s.quad(pane, back)[0], origin);
                }
                let uv = atlas::pane(s.band.mat, origin, door);
                if door {
                    // The kit has its own handles. Leave their printed strip out
                    // and join the two views behind the modelled door stile.
                    let Rect(x0, y0, x1, y1) = pane;
                    let mid = if self.door == "single" {
                        x1
                    } else {
                        (x0 + x1) * 0.5
                    };
                    let halves = [Rect(x0, y0, mid, y1), Rect(mid, y0, x1, y1)];
                    for (i, half) in halves.into_iter().enumerate() {
                        let mut part = uv;
                        if i == 0 {
                            part[1].x = 0.466;
                            part[2].x = 0.466;
                        } else {
                            part[0].x = 0.534;
                            part[3].x = 0.534;
                        }
                        m.wall(s.band.mat, s.quad(half, back), part, s.band.tint, [1.; 2]);
                        if self.door == "single" {
                            break;
                        }
                    }
                } else {
                    m.wall(s.band.mat, s.quad(pane, back), uv, s.band.tint, [1.; 2]);
                }
            } else {
                s.panel(m, shade, pane, back);
            }
            // The masonry kit already has horizontal divisions. A second
            // bar at a different height reads as two independent windows.
            if m.atlas.is_some()
                && matches!(s.band.mat, 16 | 19)
                && matches!(style, "casement" | "sash")
            {
                if style == "casement" {
                    let x = (pane.0 + pane.2) * 0.5;
                    let bar = Rect(x - 0.026, pane.1, x + 0.026, pane.3);
                    if full {
                        s.trim(m, 28, bar, back, back + 0.044);
                    } else {
                        s.panel(m, 28, bar, back + 0.018);
                    }
                }
            } else if full {
                self.infill(m, s, pane, style, back);
            } else {
                // At mid distance retain the readable divisions as strips.
                let Rect(x0, y0, x1, y1) = pane;
                let x = (x0 + x1) * 0.5;
                let y = y0 + (y1 - y0) * 0.57;
                if style == "casement" || (door && self.door == "double") {
                    s.panel(m, 28, Rect(x - 0.028, y0, x + 0.028, y1), back + 0.018);
                }
                if matches!(style, "casement" | "sash" | "shop") {
                    s.panel(m, 28, Rect(x0, y - 0.027, x1, y + 0.027), back + 0.013);
                }
            }
        }
        if !full {
            return;
        }
        if door {
            s.trim(m, 32, Rect(l, b - 0.055, r, b), 0., 0.12);
            for x in [l - 0.035, r + 0.035] {
                s.trim(m, 32, Rect(x - 0.014, b, x + 0.014, t), 0., 0.035);
            }
            s.trim(m, 28, Rect(cell.0, t + 0.02, cell.2, t + 0.135), 0., 0.94);
            s.trim(
                m,
                32,
                Rect(cell.0, t + 0.025, cell.2, t + 0.049),
                0.94,
                0.955,
            );
        } else if shop {
            s.trim(m, 28, Rect(cell.0, t + 0.02, cell.2, t + 0.10), 0., 0.42)
        } else if style == "curtain" {
            s.trim(
                m,
                27,
                Rect(cell.0, cell.1, l, cell.3),
                0.,
                if s.band.mat == 21 { 0.24 } else { 0.11 },
            )
        } else {
            let wing = ((l - cell.0) * 0.8).min(0.105);
            s.trim(m, surround, Rect(l - wing, b - 0.12, r + wing, b), 0., 0.19);
            if m.atlas.is_some() && matches!(s.band.mat, 16 | 18 | 19) {
                return;
            }
            s.trim(
                m,
                surround,
                Rect(l - wing, t, r + wing, t + 0.115),
                0.,
                0.115,
            );
        }
    }
    fn infill(self, m: &mut Mesh, s: &Surface, Rect(l, b, r, t): Rect, style: &str, z: f64) {
        let x = (l + r) * 0.5;
        let y = b + (t - b) * 0.57;
        match style {
            "door" => {
                let pair = self.door == "double";
                if pair {
                    s.trim(m, 28, Rect(x - 0.052, b + 0.175, x + 0.052, t), z, z + 0.04)
                }
                s.trim(m, 28, Rect(l, b, r, b + 0.175), z, z + 0.03);
                s.trim(m, 32, Rect(l, b + 0.16, r, b + 0.175), z + 0.03, z + 0.038);
                for &side in if pair { &[-1., 1.][..] } else { &[1.][..] } {
                    let u = if pair { x + side * 0.125 } else { r - 0.115 };
                    for v in [b + 0.77, b + 1.25] {
                        s.trim(
                            m,
                            32,
                            Rect(u - 0.018, v - 0.025, u + 0.018, v + 0.025),
                            z,
                            z + 0.066,
                        );
                    }
                    for (v0, v1) in [(0.70, 0.745), (0.795, 1.225), (1.275, 1.32)] {
                        let [a, b, c, d] =
                            s.quad(Rect(u - 0.018, b + v0, u + 0.018, b + v1), z + 0.066);
                        m.face(32, &[d, c, b, a], None);
                    }
                    s.trim(
                        m,
                        32,
                        Rect(u - 0.018, b + 0.70, u + 0.018, b + 1.32),
                        z + 0.066,
                        z + 0.095,
                    );
                }
            }
            "shop" | "sash" => s.trim(m, 28, Rect(l, y - 0.035, r, y + 0.035), z, z + 0.035),
            "casement" => {
                s.trim(m, 28, Rect(x - 0.026, b, x + 0.026, t), z, z + 0.044);
                for (a, b) in [(l, x - 0.026), (x + 0.026, r)] {
                    s.trim(m, 28, Rect(a, y - 0.024, b, y + 0.024), z, z + 0.03);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_budget_and_orientation() {
        let mut settings =
            json!({"eye_m":[0,0,0],"target_m":[0,1,0],"width":960,"height":600,"lens_mm":36});
        let view = View::read(&settings).unwrap();
        for (y, expected) in [(30., 0), (120., 1), (260., 2)] {
            assert_eq!(view.level(V::Y * y, -V::Y, 2., 3.), expected);
        }
        assert_eq!(view.level(V::Y * 30., V::Y, 2., 3.), 2);
        assert_eq!(view.level(V::Y * -30., V::Y, 2., 3.), 2);
        assert_eq!(view.level(V::new(45., 30., 0.), -V::Y, 2., 3.), 2);
        settings["width"] = json!(1920);
        assert_eq!(
            View::read(&settings)
                .unwrap()
                .level(V::Y * 120., -V::Y, 2., 3.),
            0
        );
        settings["target_m"] = json!([0, 0, 0]);
        assert!(View::read(&settings).is_err());
    }

    #[test]
    fn kit_options_and_empty_frame_area() {
        for opt in [
            json!({"mode":"openings","door":"bogus"}),
            json!({"mode":"openings","recess_m":0}),
            json!({"infill":"open"}),
            json!({"mode":"auto","view":null}),
        ] {
            assert!(Kit::read(&opt).is_err());
        }
        let chosen =
            Kit::read(&json!({"mode":"openings","window":"sash","door":"single","infill":"open"}))
                .unwrap()
                .unwrap();
        assert_eq!(chosen.window(17), "sash");
        assert_eq!(chosen.window(22), "shop");
        let wall = Rect(0., 0., 3., 4.);
        let hole = Rect(0.5, 0.2, 2.5, 3.);
        let area = |Rect(a, b, c, d): Rect| (c - a) * (d - b);
        let pieces = wall.rim(hole);
        assert!((pieces.into_iter().map(area).sum::<f64>() + area(hole) - area(wall)).abs() < 1e-9);
        for Rect(l, b, r, t) in pieces {
            assert!(r <= hole.0 || l >= hole.2 || t <= hole.1 || b >= hole.3)
        }
    }
}
