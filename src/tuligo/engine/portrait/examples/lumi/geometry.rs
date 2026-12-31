use super::*;
use serde_json::{json, Value};
use std::io::Cursor;

#[derive(Default)]
pub struct Scene {
    meshes: Vec<Surface>,
    materials: Vec<Value>,
    images: Vec<Vec<u8>>,
}
struct Surface {
    name: String,
    mat: usize,
    points: Vec<V>,
    normals: Vec<V>,
    uv: Vec<[f32; 2]>,
    triangles: Vec<u32>,
}
fn srgb(c: u32) -> [f32; 4] {
    let linear = |i: u32| (((c >> i) & 255) as f32 / 255.).powf(2.2);
    [linear(16), linear(8), linear(0), 1.]
}
impl Scene {
    pub fn material(&mut self, name: &str, c: u32, r: f32, m: f32) -> usize {
        let i = self.materials.len();
        self.materials.push(
            json!({"name":name,"doubleSided":true,"pbrMetallicRoughness":{
            "baseColorFactor":srgb(c),"metallicFactor":m,"roughnessFactor":r}}),
        );
        i
    }
    pub fn texture(
        &mut self,
        name: &str,
        w: u32,
        h: u32,
        r: f32,
        color: impl Fn(f32, f32) -> V,
    ) -> usize {
        let image = image::RgbImage::from_fn(w, h, |x, y| {
            let c = color((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            image::Rgb(c.round().to_array().map(|v| v as u8))
        });
        let mut data = Cursor::new(vec![]);
        image
            .write_to(&mut data, image::ImageOutputFormat::Png)
            .unwrap();
        let i = self.material(name, 0xffffff, r, 0.);
        self.materials[i]["pbrMetallicRoughness"]["baseColorTexture"] =
            json!({"index":self.images.len()});
        self.images.push(data.into_inner());
        i
    }
    // Parametric patches share the same triangulation. Weld the shading
    // normals at periodic seams, retaining separate texture coordinates.
    pub fn grid(
        &mut self,
        name: &str,
        mat: usize,
        n: usize,
        h: usize,
        reverse: bool,
        point: impl Fn(f32, f32) -> (V, [f32; 2]),
    ) {
        let mut points = vec![];
        let mut uv = vec![];
        let mut triangles = vec![];
        for j in 0..=h {
            for i in 0..=n {
                let (p, t) = point(i as f32 / n as f32, j as f32 / h as f32);
                assert!(p.is_finite(), "{name} nonfinite");
                points.push(p);
                uv.push(t);
            }
        }
        let mut normals = vec![V::ZERO; points.len()];
        for j in 0..h {
            for i in 0..n {
                let a = j * (n + 1) + i;
                let b = a + n + 1;
                for mut tri in [[a, a + 1, b], [b, a + 1, b + 1]] {
                    if reverse {
                        tri.swap(1, 2);
                    }
                    let [l, m, o] = tri;
                    let norm = (points[m] - points[l]).cross(points[o] - points[l]);
                    if norm.length_squared() < 1e-11 {
                        continue;
                    }
                    for v in tri {
                        normals[v] += norm;
                        triangles.push(v as u32);
                    }
                }
            }
        }
        for j in 0..=h {
            let a = j * (n + 1);
            let b = a + n;
            if points[a].distance(points[b]) < 0.001 {
                let avg = normals[a] + normals[b];
                normals[a] = avg;
                normals[b] = avg;
            }
            if points[a].distance(points[a + n / 2]) < 0.001 {
                let avg = normals[a..b].iter().copied().sum::<V>();
                normals[a..=b].fill(avg);
            }
        }
        for a in &mut normals {
            *a = a.try_normalize().unwrap_or(V::Y);
        }
        self.meshes.push(Surface {
            name: format!("{}_{:03}", name, self.meshes.len()),
            mat,
            points,
            normals,
            uv,
            triangles,
        });
    }
    pub fn oval(&mut self, name: &str, mat: usize, c: V, r: V, n: usize) {
        self.grid(name, mat, n, n / 2, false, |u, v| {
            let (s, t) = (TAU * u).sin_cos();
            let (y, x) = (PI * (v - 0.5)).sin_cos();
            (c + r * p(x * s, y, x * t), [u, 1. - v])
        });
    }
    // Sweep an oval profile through an oriented sequence of control points.
    pub fn strand(
        &mut self,
        name: &str,
        mat: usize,
        keys: &[[f32; 5]],
        axis: V,
        n: usize,
        h: usize,
        flutes: f32,
    ) {
        let sample = |v: f32| spline(keys, v);
        let pos = |v: f32| {
            let [x, y, z, ..] = sample(v);
            p(x, y, z)
        };
        self.grid(name, mat, n, h, false, |u, v| {
            let [.., w, d] = sample(v);
            let dir = (pos(v + 0.001) - pos(v - 0.001)).normalize();
            let a = axis.cross(dir).normalize();
            let b = dir.cross(a);
            let angle = TAU * u;
            let (s, c) = angle.sin_cos();
            let rib = (angle * 9. + 1.6 * (v * 6.).sin()).cos() * 0.039
                + (angle * 14. - v * 7.).sin() * 0.016;
            let q = pos(v) + (a * w.max(0.002) * c + b * d.max(0.002) * s) * (1. + flutes * rib);
            (q, [u, v])
        });
    }
    pub fn write(&self, path: &std::path::Path, clay: bool) {
        let mut bytes = vec![];
        let mut views = vec![];
        let mut acc = vec![];
        let mut shapes = vec![];
        let mut nodes = vec![];
        let mut imgs = vec![];
        let mut tex = vec![];
        let mut push = |raw: Vec<u8>| {
            let i = views.len();
            views.push(json!({"buffer":0,"byteOffset":bytes.len(),"byteLength":raw.len()}));
            bytes.extend(raw);
            while bytes.len() % 4 != 0 {
                bytes.push(0u8)
            }
            i
        };
        if !clay {
            for png in &self.images {
                tex.push(json!({"source":imgs.len(),"sampler":0}));
                imgs.push(json!({"bufferView":push(png.clone()),"mimeType":"image/png"}));
            }
        }
        let mut count = 0;
        for s in &self.meshes {
            if clay
                && ![
                    "Face", "Sclera", "Lid", "Mouth", "Lip", "Neck", "Ear_", "EarInner", "EarFold",
                    "Nose", "Brow", "Lash",
                ]
                .iter()
                .any(|n| s.name.starts_with(n))
            {
                continue;
            }
            let vec3 = |data: &[V], scale: f32| {
                data.iter()
                    .flat_map(|v| (*v * scale).to_array())
                    .flat_map(f32::to_le_bytes)
                    .collect::<Vec<_>>()
            };
            let start = acc.len();
            let lo = s.points.iter().copied().fold(V::MAX, V::min) * 0.001;
            let hi = s.points.iter().copied().fold(V::MIN, V::max) * 0.001;
            let len = s.points.len();
            acc.push(json!({"bufferView":push(vec3(&s.points,0.001)),"count":len,"componentType":5126,"type":"VEC3","min":lo.to_array(),"max":hi.to_array()}));
            acc.push(json!({"bufferView":push(vec3(&s.normals,1.)),"count":len,"componentType":5126,"type":"VEC3"}));
            acc.push(json!({"bufferView":push(s.uv.iter().flatten().flat_map(|t|t.to_le_bytes()).collect()),"count":len,"componentType":5126,"type":"VEC2"}));
            let (kind, data) = if len <= 65535 {
                (
                    5123,
                    s.triangles
                        .iter()
                        .flat_map(|&x| (x as u16).to_le_bytes())
                        .collect(),
                )
            } else {
                (
                    5125,
                    s.triangles.iter().flat_map(|&x| x.to_le_bytes()).collect(),
                )
            };
            acc.push(json!({"bufferView":push(data),"count":s.triangles.len(),"componentType":kind,"type":"SCALAR"}));
            count += s.triangles.len() / 3;
            nodes.push(json!({"name":s.name,"mesh":shapes.len()}));
            shapes.push(json!({"name":s.name,"primitives":[{"attributes":{"POSITION":start,"NORMAL":start+1,"TEXCOORD_0":start+2},"indices":start+3,"material":if clay{0}else{s.mat}}]}));
        }
        let mut doc = json!({"asset":{"version":"2.0","generator":"Tuligo Rust portrait / Lumi"},"scene":0,"scenes":[{"nodes":(0..nodes.len()).collect::<Vec<_>>()}],"nodes":nodes,
            "materials":self.materials,"meshes":shapes,"buffers":[{"byteLength":bytes.len()}],"bufferViews":views,"accessors":acc});
        if clay {
            doc["materials"] = json!([{"name":"Porcelain","doubleSided":true,"pbrMetallicRoughness":{"roughnessFactor":0.71,"metallicFactor":0.,"baseColorFactor":[0.69,0.58,0.47,1.]}}]);
        } else {
            doc["images"] = json!(imgs);
            doc["textures"] = json!(tex);
            doc["samplers"] = json!([{"wrapS":33071,"wrapT":33071}]);
        }
        let mut j = serde_json::to_vec(&doc).unwrap();
        while j.len() % 4 != 0 {
            j.push(32)
        }
        let mut out = vec![];
        for i in [
            0x46546c67,
            2,
            (28 + bytes.len() + j.len()) as u32,
            j.len() as u32,
            0x4e4f534a,
        ] {
            out.extend(i.to_le_bytes());
        }
        out.extend(j);
        out.extend((bytes.len() as u32).to_le_bytes());
        out.extend(0x004e4942_u32.to_le_bytes());
        out.extend(bytes);
        println!(
            "{} | {} meshes, {} triangles, {} bytes",
            path.display(),
            shapes.len(),
            count,
            out.len()
        );
        std::fs::write(path, out).unwrap();
    }
}
