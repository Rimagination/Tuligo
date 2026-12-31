//! Offline rasterizer for the two bundled, Y-up Poly Haven island trees.
//! Run from repo root (see docs/guides/native-geo.md). No GPU or network required.
#[path = "../src/native/geo/crown.rs"]
mod crown;
#[path = "../src/native/mesh/simplify.rs"]
#[allow(dead_code)]
mod simplify;
#[path = "../src/native/mesh/surface.rs"]
#[allow(dead_code)]
mod surface;
use glam::DVec3 as V;
use glam::{Vec2, Vec3};
use image::{RgbImage, Rgba, RgbaImage};
use rayon::prelude::*;
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::Path, time::Instant};
use surface::{Face, Mesh, Stream};

struct Part {
    pos: Vec<Vec3>,
    uv: Vec<Vec2>,
    idx: Vec<u32>,
    tex: RgbImage,
}
fn read(dir: &Path, name: &str) -> Vec<Part> {
    let g: Value =
        serde_json::from_slice(&fs::read(dir.join(format!("{name}_1k.gltf"))).unwrap()).unwrap();
    let bin = fs::read(dir.join(g["buffers"][0]["uri"].as_str().unwrap())).unwrap();
    let data = |id: &Value| {
        let a = &g["accessors"][id.as_u64().unwrap() as usize];
        let v = &g["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
        assert!(v.get("byteStride").is_none());
        let offset = v["byteOffset"].as_u64().unwrap_or(0) as usize;
        let start = offset + a["byteOffset"].as_u64().unwrap_or(0) as usize;
        (
            &bin[start..offset + v["byteLength"].as_u64().unwrap() as usize],
            a["componentType"].as_u64().unwrap(),
        )
    };
    let y0 = g["accessors"][0]["min"][1].as_f64().unwrap() as f32;
    let height = g["accessors"][4]["max"][1].as_f64().unwrap() as f32 - y0;
    g["meshes"][0]["primitives"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            let attrs = &p["attributes"];
            let tex = &g["materials"][p["material"].as_u64().unwrap() as usize]
                ["pbrMetallicRoughness"]["baseColorTexture"];
            let tr = &tex["extensions"]["KHR_texture_transform"];
            let vec = |key: &str, default: Vec2| {
                serde_json::from_value(tr[key].clone())
                    .map(Vec2::from_array)
                    .unwrap_or(default)
            };
            let (scale, offset) = (vec("scale", Vec2::ONE), vec("offset", Vec2::ZERO));
            let source = g["textures"][tex["index"].as_u64().unwrap() as usize]["source"]
                .as_u64()
                .unwrap();
            let tex = image::open(dir.join(g["images"][source as usize]["uri"].as_str().unwrap()))
                .unwrap()
                .to_rgb8();
            let pos = bytemuck::cast_slice::<_, [f32; 3]>(data(&attrs["POSITION"]).0)
                .iter()
                .map(|p| (Vec3::from_array(*p) - Vec3::Y * y0) / height)
                .collect();
            let uv = bytemuck::cast_slice::<_, [f32; 2]>(data(&attrs["TEXCOORD_0"]).0)
                .iter()
                .map(|p| Vec2::from_array(*p) * scale + offset)
                .collect();
            let (b, ty) = data(&p["indices"]);
            let idx = match ty {
                5123 => bytemuck::cast_slice::<_, u16>(b)
                    .iter()
                    .map(|&v| v as u32)
                    .collect(),
                5125 => bytemuck::cast_slice(b).to_vec(),
                _ => panic!(),
            };
            Part { pos, uv, idx, tex }
        })
        .collect()
}

// Keep the whole connected bark mesh, including the forks inside the crown.
// Only identical positions at UV seams can be welded before edge collapse.
fn stem(part: &Part, dest: &Path, model: usize) {
    let mut mesh = Mesh::default();
    let mut welded = BTreeMap::new();
    let remap: Vec<_> = part
        .pos
        .iter()
        .map(|p| {
            *welded
                .entry(p.to_array().map(f32::to_bits))
                .or_insert_with(|| {
                    mesh.points.push(p.as_dvec3());
                    (mesh.points.len() - 1) as u32
                })
        })
        .collect();
    let mut unique = BTreeMap::new();
    for tri in part.idx.chunks_exact(3) {
        let face = [0, 1, 2].map(|i| remap[tri[i] as usize]);
        let mut key = face;
        key.sort_unstable();
        // The second source tree has an isolated double-sided fin on a twig.
        // Remove both coincident faces, leaving the enclosing surface intact.
        unique
            .entry(key)
            .and_modify(|f| *f = None)
            .or_insert(Some(face));
    }
    mesh.faces.extend(unique.into_values().flatten());
    // The only open loop in these assets is the base. Extend it below grade
    // and close it before simplifying, so the roots can also be decimated.
    let mut rim = Vec::new();
    for group in mesh.edges().chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
        if let &[(a, b, h)] = group {
            assert!(
                mesh.points[a as usize].y < 0.01 && mesh.points[b as usize].y < 0.01,
                "unexpected opening above trunk base"
            );
            let face = mesh.faces[h / 3];
            rim.push([face[h % 3], face[(h + 1) % 3]]);
        }
    }
    assert!(!rim.is_empty());
    let center = rim.iter().map(|e| mesh.points[e[0] as usize]).sum::<V>() / rim.len() as f64;
    let root = mesh.points.len() as u32;
    mesh.points.push(V::new(center.x, -0.025, center.z));
    for [a, b] in rim {
        mesh.points[a as usize].y = -0.025;
        mesh.faces.push([b, a, root]);
    }
    let mut q = mesh.quadrics();
    mesh.simplify_surface(&mut q, 900, false);
    for group in mesh.edges().chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
        assert_eq!(group.len(), 2, "open or non-manifold branch");
    }
    let points = rounded(&mesh);
    let mut out = Vec::new();
    for &i in mesh.faces.iter().flatten() {
        for f in points[i as usize].as_vec3().to_array() {
            out.extend(f.to_le_bytes());
        }
    }
    println!("{} stem triangles", out.len() / 36);
    fs::write(dest.join(format!("{model}-stem.bin")), out).unwrap();

    // Each source has a different bark atlas. Use uninterrupted strips of
    // mature bark, excluding UV gutters, exposed cut wood and twig islands.
    let (x, y, w, h) = [(613, 58, 178, 310), (111, 557, 131, 333)][model];
    let bark = image::imageops::crop_imm(&part.tex, x, y, w, h).to_image();
    let file = fs::File::create(dest.join(format!("{model}-bark.jpg"))).unwrap();
    image::codecs::jpeg::JpegEncoder::new_with_quality(file, 96)
        .encode_image(&bark)
        .unwrap();
}

// A limited smoothing pass softens the corners left by edge collapse.
// Bound each move by the shortest adjacent edge and reject any face inversion.
fn rounded(mesh: &Mesh) -> Vec<V> {
    let mut points = mesh.points.clone();
    let mut rings = vec![Vec::new(); points.len()];
    for (i, f) in mesh.faces.iter().enumerate() {
        for &v in f {
            rings[v as usize].push(i);
        }
    }
    for strength in [0.48, -0.27, 0.46, -0.28, 0.31, -0.20] {
        let old = points.clone();
        for (i, ring) in rings.iter().enumerate() {
            if ring.is_empty() || old[i].y < 0. {
                continue;
            }
            let mut sum = V::ZERO;
            let mut min = f64::INFINITY;
            for &j in ring {
                let f = mesh.faces[j];
                let k = f.iter().position(|&a| a as usize == i).unwrap();
                let edge = old[f[(k + 1) % 3] as usize] - old[i];
                min = min.min(edge.length());
                sum += edge;
            }
            let next = old[i] + (sum * (strength / ring.len() as f64)).clamp_length_max(min * 0.18);
            if ring.iter().all(|&j| {
                let normal = |p| {
                    let [a, b, c] = mesh.faces[j].map(|v| {
                        if v as usize == i {
                            p
                        } else {
                            points[v as usize]
                        }
                    });
                    (b - a).cross(c - a)
                };
                let n = normal(points[i]);
                n.dot(normal(next)) > n.length_squared() * 0.55
            }) {
                points[i] = next;
            }
        }
    }
    points
}

// Draw each triangle into the nearest slice along this axis. Depth test each slice separately.
fn projection(parts: &[Part], model: usize, lod: usize, axis: usize, size: u32) -> RgbaImage {
    let cards: Vec<_> = crown::layout(model, lod)
        .into_iter()
        .filter(|c| c.right.cross(c.down).abs()[[2, 0, 1][axis]] > 0.)
        .collect();
    let s = size * 3;
    let mut img = RgbaImage::new(s, s * cards.len() as u32);
    if cards.is_empty() {
        return img;
    }
    let card = &cards[0];
    let u = card.right / card.right.length_squared();
    let v = card.down / card.down.length_squared();
    let d = card.right.cross(card.down).normalize().abs();
    let depths: Vec<_> = cards.iter().map(|c| d.dot(c.origin)).collect();
    let mut z = vec![f32::NEG_INFINITY; (s * img.height()) as usize];
    let light = Vec3::new(0.45, 0.85, 0.27).normalize();
    for (material, part) in parts.iter().enumerate() {
        if lod == 0 && material == 0 {
            continue;
        }
        let leaf = material == 1;
        let screen: Vec<_> = part
            .pos
            .iter()
            .map(|&p| {
                let q = p - card.origin;
                Vec2::new(q.dot(u), q.dot(v)) * s as f32 - 0.5
            })
            .collect();
        for tri in part.idx.chunks_exact(3) {
            let ix = [0, 1, 2].map(|i| tri[i] as usize);
            let [a, b, c] = ix.map(|i| screen[i]);
            let ab = b - a;
            let ac = c - a;
            let det = ab.perp_dot(ac);
            if det.abs() < 1e-6 {
                continue;
            }
            let lo = a.min(b).min(c).ceil().max(Vec2::ZERO).as_ivec2();
            let hi = a
                .max(b)
                .max(c)
                .floor()
                .min(Vec2::splat(s as f32 - 1.))
                .as_ivec2();
            if lo.x > hi.x || lo.y > hi.y {
                continue;
            }
            let [p, q, r] = ix.map(|i| part.pos[i]);
            let [ta, tb, tc] = ix.map(|i| part.uv[i]);
            let n = (q - p).cross(r - p).normalize_or_zero();
            let diffuse = 0.74 + 0.45 * light.dot(n).abs();
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    let delta = Vec2::new(x as f32, y as f32) - a;
                    let j = delta.perp_dot(ac) / det;
                    let k = ab.perp_dot(delta) / det;
                    if j < 0. || k < 0. || j + k > 1. {
                        continue;
                    }
                    let point = p + (q - p) * j + (r - p) * k;
                    let depth = point.dot(d);
                    let layer = depths
                        .windows(2)
                        .take_while(|pair| depth > (pair[0] + pair[1]) * 0.5)
                        .count();
                    let row = layer as u32 * s + y as u32;
                    let id = (row * s + x as u32) as usize;
                    if depth < z[id] {
                        continue;
                    }
                    let st = ta + (tb - ta) * j + (tc - ta) * k;
                    let t = &part.tex;
                    let rgb = t
                        .get_pixel(
                            (st.x.rem_euclid(1.) * t.width() as f32) as u32 % t.width(),
                            (st.y.rem_euclid(1.) * t.height() as f32) as u32 % t.height(),
                        )
                        .0;
                    let mut color = Vec3::from_array(rgb.map(|v| v as f32));
                    if leaf {
                        if color.y < 20. {
                            continue;
                        }
                        // Cooler interior foliage, lighter shoots towards the crown.
                        let tint =
                            [Vec3::new(0.55, 0.92, 1.38), Vec3::new(0.81, 1.04, 1.12)][model];
                        let incident = (point.x * 0.25 + point.z * 0.12 + point.y).clamp(0., 1.);
                        color = color * tint * (0.40 + 0.98 * incident) * diffuse
                            + Vec3::new(3., 7., 14.);
                    } else {
                        color *= diffuse * 0.92;
                    }
                    let [r, g, b] = color.to_array().map(|f| f as u8);
                    img.put_pixel(x as u32, row, Rgba([r, g, b, 255]));
                    z[id] = depth;
                }
            }
        }
    }
    // Resolve 3x3 coverage with straight alpha and a small palette for compact PNGs.
    RgbaImage::from_fn(size, size * cards.len() as u32, |x, y| {
        let mut sum = [0u32; 3];
        let mut n = 0;
        for i in 0..9 {
            let p = img.get_pixel(3 * x + i % 3, 3 * y + i / 3);
            if p[3] > 0 {
                n += 1;
                for j in 0..3 {
                    sum[j] += p[j] as u32;
                }
            }
        }
        if n == 0 {
            return Rgba([0; 4]);
        }
        let [r, g, b] = sum.map(|c| ((c / n + 4).min(255) as u8) & 248);
        Rgba([r, g, b, (255 * n / 9) as u8])
    })
}
fn main() {
    let start = Instant::now();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dest = root.join("src/native/geo/trees");
    fs::create_dir_all(&dest).unwrap();
    for model in 0..2 {
        let name = format!("island_tree_0{}", model + 1);
        let parts = read(&root.join("../../assets").join(&name), &name);
        stem(&parts[0], &dest, model);
        let images: Vec<_> = (0..9usize)
            .into_par_iter()
            .map(|i| projection(&parts, model, i / 3, i % 3, [320, 128, 64][i / 3]))
            .collect();
        for lod in 0..3 {
            let s = [320, 128, 64][lod];
            let columns = crown::columns(lod);
            let rows = (crown::layout(model, lod).len() as u32).div_ceil(columns);
            let mut atlas = RgbaImage::new(s * columns, s * rows);
            let mut index = 0;
            for img in &images[lod * 3..lod * 3 + 3] {
                for slice in 0..img.height() / s {
                    let src = image::imageops::crop_imm(img, 0, slice * s, s, s);
                    image::imageops::replace(
                        &mut atlas,
                        &*src,
                        (index % columns * s) as i64,
                        (index / columns * s) as i64,
                    );
                    index += 1;
                }
            }
            let path = dest.join(format!("{model}-{lod}.png"));
            let encoder = image::codecs::png::PngEncoder::new_with_quality(
                fs::File::create(path).unwrap(),
                image::codecs::png::CompressionType::Best,
                image::codecs::png::FilterType::NoFilter,
            );
            atlas.write_with_encoder(encoder).unwrap();
        }
    }
    println!("Baked both models in {:.3}s", start.elapsed().as_secs_f64());
}
