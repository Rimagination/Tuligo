//! Depth-tested edges from the actual GLB triangles, in the Waterframe camera.
use super::*;
use glam::DVec2;
use image::RgbImage;

struct Buffer {
    w: usize,
    h: usize,
    scale: usize,
    depth: Vec<f32>,
    light: Vec<u8>,
}

impl Buffer {
    fn new(w: usize, h: usize) -> Self {
        let scale = if w * h <= 10_000_000 { 2 } else { 1 };
        let n = w * h * scale * scale;
        Self {
            w: w * scale,
            h: h * scale,
            scale,
            depth: vec![0.; n],
            light: vec![0; n],
        }
    }
    fn draw(&mut self, tri: [DVec3; 3], shade: f64) {
        // Clip against the eye plane before dividing. Keep only original mesh edges.
        const NEAR: f64 = 1e-5;
        let mut poly = [DVec3::ZERO; 4];
        let mut n = 0;
        for i in 0..3 {
            let (a, b) = (tri[i], tri[(i + 1) % 3]);
            if a.z >= NEAR {
                poly[n] = a;
                n += 1;
            }
            if (a.z >= NEAR) != (b.z >= NEAR) {
                let mut q = a.lerp(b, (NEAR - a.z) / (b.z - a.z));
                q.z = NEAR;
                poly[n] = q;
                n += 1;
            }
        }
        for i in 1..n.saturating_sub(1) {
            let t = [poly[0], poly[i], poly[i + 1]];
            let mut edges = [i == 1, true, i + 2 == n];
            for j in 0..3 {
                edges[j] &= t[j].z > NEAR || t[(j + 1) % 3].z > NEAR;
            }
            self.triangle(t, edges, shade);
        }
    }
    fn triangle(&mut self, tri: [DVec3; 3], edges: [bool; 3], shade: f64) {
        let s = self.scale as f64;
        let [a, b, c] = tri.map(|p| p.truncate() * (s / p.z));
        let lo = a.min(b).min(c);
        let hi = a.max(b).max(c);
        let x0 = (lo.x - 0.5).ceil() as usize;
        let x1 = ((hi.x + 0.5).floor() as usize).min(self.w);
        let y0 = (lo.y - 0.5).ceil() as usize;
        let y1 = ((hi.y + 0.5).floor() as usize).min(self.h);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let (u, v) = (b - a, c - a);
        let area = u.perp_dot(v);
        if area.abs() < 1e-12 {
            return;
        }
        let du = DVec2::new(v.y, -v.x) / area;
        let dv = DVec2::new(-u.y, u.x) / area;
        let z = tri.map(|p| p.z.recip());
        let dist = |d: DVec2, keep: bool| if keep { 1. / d.length() } else { f64::INFINITY };
        let height = [
            dist(dv, edges[0]),
            dist(du + dv, edges[1]),
            dist(du, edges[2]),
        ];
        // Attenuate subpixel triangles so dense glazing and foliage remain legible.
        let strength = (height[0].min(height[1]).min(height[2]) / (s * 1.8)).clamp(0.19, 1.);
        for y in y0..y1 {
            let off = DVec2::new(x0 as f64 + 0.5, y as f64 + 0.5) - a;
            let (mut p, mut q) = (du.dot(off), dv.dot(off));
            for x in x0..x1 {
                let r = 1. - p - q;
                let id = y * self.w + x;
                if p >= 0. && q >= 0. && r >= 0. {
                    let near = (z[0] * r + z[1] * p + z[2] * q) as f32;
                    if near > self.depth[id] {
                        self.depth[id] = near;
                        let d = (q * height[0]).min(r * height[1]).min(p * height[2]);
                        let ink = (0.48 * s + 0.5 - d).clamp(0., 1.) * strength;
                        self.light[id] = (shade + (245. - shade) * ink) as u8;
                    }
                }
                p += du.x;
                q += dv.x;
            }
        }
    }
    fn image(self) -> RgbImage {
        let s = self.scale;
        RgbImage::from_fn((self.w / s) as u32, (self.h / s) as u32, |x, y| {
            let mut light = 0;
            for j in 0..s {
                let start = (y as usize * s + j) * self.w + x as usize * s;
                for i in start..start + s {
                    light += self.light[i] as usize;
                }
            }
            let t = light as f32 / (255 * s * s) as f32;
            image::Rgb([
                (11. + 197. * t) as u8,
                (24. + 214. * t) as u8,
                (41. + 214. * t) as u8,
            ])
        })
    }
}

fn image(positions: &[[f32; 3]], shot: &Value, w: u32, h: u32) -> Result<RgbImage> {
    let camera = fit::Camera::new(shot, w as usize, h as usize)?;
    let mut buf = Buffer::new(w as usize, h as usize);
    let sun = DVec3::new(-0.36, -0.52, 0.77).normalize();
    for v in positions.chunks_exact(3) {
        let world = [v[0], v[1], v[2]].map(|p| DVec3::from_array(p.map(f64::from)));
        let tri = world.map(|p| camera.screen(p));
        if tri.iter().all(|v| v.z <= 0.) {
            continue;
        }
        let normal = (world[1] - world[0])
            .cross(world[2] - world[0])
            .normalize_or_zero();
        buf.draw(tri, 13. + 30. * normal.dot(sun).abs());
    }
    Ok(buf.image())
}

pub(super) fn render(
    glb: &[u8],
    poses: &[Value],
    default: [u32; 3],
    job: &Value,
    report: &Value,
    opt: &Options,
) -> Result<Value> {
    let start = Instant::now();
    let positions = geometry::fit_positions(glb)?;
    let out = Path::new(opt.paths.last().unwrap());
    fs::create_dir(out)
        .map_err(|e| format!("Use a new output directory {}: {e}", out.display()))?;
    fs::create_dir(out.join("frames")).map_err(error)?;
    if !opt.has("stream-glb") {
        save(out.join("Plant.glb"), glb)?;
    }
    save_json(&out.join("project.json"), job)?;
    save_json(&out.join("inspection.json"), report)?;
    save_json(&out.join("shot.json"), &poses[0]["shot"])?;
    for (i, pose) in poses.iter().enumerate() {
        let [w, h, _] = raster(pose, default);
        let file = frame_name(i);
        let shot = &pose["shot"];
        let frame = image(&positions, shot, w, h)?;
        frame.save(out.join(format!("{file}.png"))).map_err(error)?;
        save_json(&out.join(format!("{file}-view.json")), shot)?;
    }
    let result = json!({"engine":"Tuligo CPU raster","mode":"wireframe","directory":out,
        "first_png":"frames/000000.png","frames":poses.len(),"views":poses,"width":default[0],"height":default[1],
        "elapsed_s":start.elapsed().as_secs_f64(),"delivery_allowed":false,
        "geometry_passed":report["geometry_passed"],"review_required":report["review_required"]});
    save_json(&out.join("manifest.json"), &result)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_depth_order_and_eye_plane_clipping() {
        let near = [
            DVec3::new(1., 1., 1.),
            DVec3::new(31., 1., 1.),
            DVec3::new(1., 31., 1.),
        ];
        let far = near.map(|v| v * 2.);
        for reverse in [true, false] {
            let mut buf = Buffer::new(32, 32);
            if reverse {
                buf.draw(far, 111.);
            }
            buf.draw(near, 29.);
            buf.draw(far, 111.);
            assert_eq!(buf.light[10 * buf.w + 10], 29);
            assert!(buf.light[2 * buf.w + 2] > 29);
            assert_eq!(buf.light[buf.w * 48 + 48], 0);
        }
        let mut buf = Buffer::new(32, 32);
        buf.draw(near.map(|v| -v), 32.);
        assert!(buf.depth.iter().all(|d| *d == 0.));
        buf.draw([DVec3::new(-5., -5., -1.), near[1], near[2]], 32.);
        assert!(buf.depth.iter().any(|d| *d > 0.));
        assert!(buf.depth.iter().all(|d| d.is_finite()));
    }

    #[test]
    fn wire_camera_matches_shifted_pin_hole() {
        let positions = [[-0.2, 0., -0.2], [0.2, 0., -0.2], [0., 0., 0.2]];
        let shot = json!({"eye_m":[0,-2,0],"target_m":[0,0,0],"shift_x":0.25,"shift_y":0.125,"lens_mm":36});
        let img = image(&positions, &shot, 128, 96).unwrap();
        assert_ne!(img.get_pixel(32, 64), img.get_pixel(0, 0));
        assert_eq!(img.get_pixel(64, 48), img.get_pixel(0, 0));
    }
}
