//! Linear-light paint. Bake a compact sRGB ramp and distribute dye over
//! actual mesh edges, so nearby detached surfaces do not exchange colour.
use super::*;
use glam::DVec2;
use image::{codecs::png::PngEncoder, ColorType, ImageEncoder};
use shapes::Mesh;

fn color(v: &Value) -> Result<V> {
    let c = point(v)?;
    if c.min_element() < 0. || c.max_element() > 1. {
        return Err("expected linear RGB in [0,1]".into());
    }
    Ok(c)
}
fn axis(cfg: &Value) -> Result<(V, V)> {
    let origin = point(&cfg["from_m"])?;
    let dir = point(&cfg["to_m"])? - origin;
    if dir.length_squared() < 1e-12 || !dir.length_squared().is_finite() {
        return Err("expected two distinct gradient endpoints".into());
    }
    Ok((origin, dir / dir.length_squared()))
}
pub(super) fn gradient(cfg: &Value) -> Result<(V, V, V)> {
    fields(cfg, &["from_m", "to_m", "color"])?;
    let (origin, dir) = axis(cfg)?;
    Ok((origin, dir, color(&cfg["color"])?))
}

pub(super) struct Paint {
    start: V,
    end: V,
    accent: Option<V>,
    direction: V,
    uv: Vec<[f32; 2]>,
}

/// Re-evaluate our compact procedural ramp at proof vertices. Unrelated
/// external textures remain outside the lightweight CPU preview contract.
#[derive(Clone, Copy)]
pub(super) struct Preview {
    start: V,
    end: V,
    accent: Option<V>,
}
impl Preview {
    pub(super) fn read(extras: &Value) -> Result<Option<Self>> {
        if extras["tuligo_ramp"] != true {
            return Ok(None);
        }
        let accent = if extras["accent"].is_null() {
            None
        } else {
            Some(color(&extras["accent"])?)
        };
        Ok(Some(Self {
            start: color(&extras["start"])?,
            end: color(&extras["end"])?,
            accent,
        }))
    }
    pub(super) fn sample(self, [u, v]: [f32; 2]) -> [f32; 3] {
        let weight = |t: f32, n: f64| smooth(((t as f64 * n - 0.5) / (n - 1.)).clamp(0., 1.));
        let c = self.start.lerp(self.end, weight(u, 256.));
        self.accent
            .map_or(c, |accent| c.lerp(accent, weight(v, 64.)))
            .as_vec3()
            .to_array()
    }
}

fn weights(tint: &Value, mesh: &Mesh, fused: &fusion::Fusion<'_>) -> Result<Vec<[f32; 2]>> {
    let cfg = &tint["weights"];
    fields(cfg, &fused.names)?;
    let mut accents = HashSet::new();
    if let Some(parts) = tint.get("accent_parts") {
        for v in list(parts, 0)? {
            let name = v.as_str().ok_or("invalid accent")?;
            if !fused.names.contains(&name) {
                return Err("unknown accent part".into());
            }
            accents.insert(name);
        }
    }
    if accents.is_empty() == tint.get("accent").is_some() {
        return Err("pair accent with accent_parts".into());
    }
    let mut ramps = Vec::new();
    for &name in &fused.names {
        let (origin, dir, start, end) = if cfg[name].is_object() {
            let w = &cfg[name];
            fields(w, &["from_m", "to_m", "start", "end"])?;
            let (origin, dir) = axis(w)?;
            (origin, dir, scalar(w, "start", 0.)?, scalar(w, "end", 1.)?)
        } else {
            let w = scalar(cfg, name, 0.)?;
            (V::ZERO, V::ZERO, w, w)
        };
        if !(0.0..=1.).contains(&start) || !(0.0..=1.).contains(&end) {
            return Err("tint weights outside [0,1]".into());
        }
        ramps.push((
            origin,
            dir,
            start,
            end,
            if accents.contains(name) { 1. } else { 0. },
        ));
    }
    let mut uv = Vec::with_capacity(mesh.points.len());
    for (&v, &label) in mesh.points.iter().zip(&fused.labels) {
        let (a, d, start, end, accent) = ramps[label as usize];
        let u = (v - a).dot(d).clamp(0., 1.);
        uv.push(DVec2::new(start + (end - start) * u, accent));
    }
    let passes = count(tint, "passes", 0, 6)?;
    if passes > 64 {
        return Err("expected 0..64 tint passes".into());
    }
    let mut degree = vec![0usize; uv.len()];
    for &i in &mesh.indices {
        degree[i as usize] += 1;
    }
    let mut accum = vec![DVec2::ZERO; uv.len()];
    for _ in 0..passes {
        accum.fill(DVec2::ZERO);
        for f in mesh.indices.chunks_exact(3) {
            let [a, b, c] = [f[0], f[1], f[2]].map(|i| i as usize);
            accum[a] += uv[b];
            accum[b] += uv[c];
            accum[c] += uv[a];
        }
        for (i, p) in uv.iter_mut().enumerate() {
            *p = (*p + accum[i] / degree[i] as f64) * 0.5;
        }
    }
    let size = DVec2::new(256., if accents.is_empty() { 1. } else { 64. });
    Ok(uv
        .into_iter()
        .map(|v| ((0.5 + v * (size - 1.)) / size).as_vec2().to_array())
        .collect())
}

pub(super) fn paint(
    spec: &Value,
    tint: Option<&Value>,
    mesh: &Mesh,
    fused: &fusion::Fusion<'_>,
) -> Result<Option<Paint>> {
    let start = color(&spec["color"])?;
    Ok(match (spec.get("gradient"), tint) {
        (Some(_), Some(_)) => return Err("choose gradient or fused tint".into()),
        (None, None) => None,
        (Some(cfg), None) => {
            let (a, d, end) = gradient(cfg)?;
            let uv = mesh
                .points
                .iter()
                .map(|&v| {
                    [
                        ((0.5 + 255. * (v - a).dot(d).clamp(0., 1.)) / 256.) as f32,
                        0.5,
                    ]
                })
                .collect();
            Some(Paint {
                start,
                end,
                direction: d.normalize(),
                accent: None,
                uv,
            })
        }
        (None, Some(cfg)) => {
            fields(
                cfg,
                &["color", "accent", "accent_parts", "weights", "passes"],
            )?;
            Some(Paint {
                start,
                end: color(&cfg["color"])?,
                accent: cfg.get("accent").map(color).transpose()?,
                direction: V::X,
                uv: weights(cfg, mesh, fused)?,
            })
        }
    })
}

fn smooth(t: f64) -> f64 {
    t * t * (3. - 2. * t)
}
fn srgb(v: f64) -> u8 {
    let s = if v <= 0.0031308 {
        12.92 * v
    } else {
        1.055 * v.powf(1. / 2.4) - 0.055
    };
    (s * 255.).round() as u8
}
impl Writer {
    pub(super) fn attribute<const N: usize>(
        &mut self,
        kind: &str,
        data: impl Iterator<Item = [f32; N]>,
    ) -> usize {
        let start = self.bytes.len();
        for row in data {
            for v in row {
                self.bytes.extend(v.to_le_bytes());
            }
        }
        let view = self.views.len();
        let len = self.bytes.len() - start;
        self.views
            .push(json!({"buffer":0,"byteOffset":start,"byteLength":len,"target":34962}));
        let id = self.accessors.len();
        self.accessors
            .push(json!({"bufferView":view,"componentType":5126,"count":len/(N*4),"type":kind}));
        id
    }
    fn image(&mut self, w: u32, h: u32, pixels: &[u8]) -> Result<Value> {
        let start = self.bytes.len();
        PngEncoder::new(&mut self.bytes)
            .write_image(pixels, w, h, ColorType::Rgb8)
            .map_err(|e| e.to_string())?;
        let view = self.views.len();
        self.views
            .push(json!({"buffer":0,"byteOffset":start,"byteLength":self.bytes.len()-start}));
        while !self.bytes.len().is_multiple_of(4) {
            self.bytes.push(0);
        }
        let id = self.images.len();
        self.images
            .push(json!({"bufferView":view,"mimeType":"image/png"}));
        self.textures.push(json!({"source":id}));
        Ok(json!({"index":id}))
    }
    pub(super) fn paint(
        &mut self,
        id: usize,
        mat: usize,
        paint: Paint,
        normals: &[V],
    ) -> Result<()> {
        let Paint {
            start,
            end,
            accent,
            direction,
            uv,
        } = paint;
        if self.materials[mat]["extras"]["tuligo_ramp"] != true {
            let h = if accent.is_some() { 64 } else { 1 };
            let mut pixels = Vec::with_capacity(h * 256 * 3);
            for y in 0..h {
                for x in 0..256 {
                    let mut c = start.lerp(end, smooth(x as f64 / 255.));
                    if let Some(accent) = accent {
                        c = c.lerp(accent, smooth(y as f64 / 63.));
                    }
                    pixels.extend(c.to_array().map(srgb));
                }
            }
            let pbr = &self.materials[mat]["pbrMetallicRoughness"];
            let rough = number(&pbr["roughnessFactor"])?;
            let metal = number(&pbr["metallicFactor"])?;
            let base = self.image(256, h as u32, &pixels)?;
            let mr = self.image(
                1,
                1,
                &[
                    255,
                    (255. * rough).round() as u8,
                    (255. * metal).round() as u8,
                ],
            )?;
            let normal = self.image(1, 1, &[128, 128, 255])?;
            let m = &mut self.materials[mat];
            m["pbrMetallicRoughness"] = json!({"baseColorFactor":[1,1,1,1],"baseColorTexture":base,
                "metallicRoughnessTexture":mr,"roughnessFactor":1.0,"metallicFactor":1.0});
            m["normalTexture"] = normal;
            m["extras"] = json!({"tuligo_ramp":true,"start":start.to_array(),"end":end.to_array(),"accent":accent.map(|c|c.to_array()),"rough":rough,"metal":metal});
        }
        let coords = self.attribute("VEC2", uv.into_iter());
        let tangents = self.attribute(
            "VEC4",
            normals.iter().map(|&n| {
                let t = direction - n * n.dot(direction);
                let tangent = if t.length() < 1e-8 {
                    n.any_orthonormal_vector()
                } else {
                    t.normalize()
                };
                gltf(tangent).as_vec3().extend(1.).to_array()
            }),
        );
        let attrs = &mut self.meshes[id]["primitives"][0]["attributes"];
        attrs["TEXCOORD_0"] = json!(coords);
        attrs["TANGENT"] = json!(tangents);
        Ok(())
    }
}
