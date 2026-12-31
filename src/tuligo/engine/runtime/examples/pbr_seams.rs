//! Offline edge audit for the three known, identity-transform pbr_review fixtures.
//! Compare the same world points on both sides of an axis change. This
//! measures colour continuity, not texture fidelity, lighting or perception.
use glam::{Vec2, Vec3};
use image::RgbImage;
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, path::Path};
fn sample(tex: &RgbImage, uv: Vec2, repeat: bool) -> Vec3 {
    let (w, h) = tex.dimensions();
    let p = uv * Vec2::new(w as f32, h as f32) - Vec2::splat(0.5);
    let q = p.floor();
    let f = p - q;
    let id = |a: i32, n: u32| {
        if repeat {
            a.rem_euclid(n as i32) as u32
        } else {
            a.clamp(0, n as i32 - 1) as u32
        }
    };
    let pix = |x, y| {
        Vec3::from_array(
            tex.get_pixel(id(q.x as i32 + x, w), id(q.y as i32 + y, h))
                .0
                .map(f32::from),
        )
    };
    let row = |y| pix(0, y).lerp(pix(1, y), f.x);
    row(0).lerp(row(1), f.y)
}
fn word(data: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(data[o..o + 4].try_into().unwrap())
}
// The three known fixtures are static, indexed and use a single packed BIN.
fn verify(source: &str, data: &[u8], doc: &Value, slot: &str) -> Value {
    let old = fs::read(source).unwrap();
    let end = 20 + word(&old, 12) as usize;
    let original: Value = serde_json::from_slice(&old[20..end]).unwrap();
    assert_eq!(doc["nodes"], original["nodes"]);
    let start = 28 + word(data, 12) as usize;
    assert!(data[start..].starts_with(&old[end + 8..]));
    for table in ["accessors", "bufferViews"] {
        assert!(doc[table]
            .as_array()
            .unwrap()
            .starts_with(original[table].as_array().unwrap()));
    }
    let (mut selected, mut unchanged) = (0, 0);
    for n in original["nodes"].as_array().unwrap() {
        let mesh = n["mesh"].as_u64().unwrap() as usize;
        let parts = |d: &Value| d["meshes"][mesh]["primitives"].as_array().unwrap().len();
        assert_eq!(parts(doc), parts(&original));
        for i in 0..parts(doc) {
            let a = &original["meshes"][mesh]["primitives"][i];
            let b = &doc["meshes"][mesh]["primitives"][i];
            let mat = a["material"].as_u64().unwrap() as usize;
            let faces = original["accessors"][a["indices"].as_u64().unwrap() as usize]["count"]
                .as_u64()
                .unwrap()
                / 3;
            if original["materials"][mat]["name"] == slot {
                assert_eq!(
                    doc["materials"][b["material"].as_u64().unwrap() as usize]["extras"]
                        ["tuligo_baked"],
                    true
                );
                selected += faces;
            } else {
                assert_eq!(a, b);
                assert_eq!(original["materials"][mat], doc["materials"][mat]);
                unchanged += faces;
            }
        }
    }
    json!({"source_bytes":old.len(),"baked_bytes":data.len(),"selected_faces":selected,"unchanged_faces":unchanged})
}
fn inspect(dir: &Path, slot: &str, source: &str) -> Value {
    let data = fs::read(dir.join("baked/model.glb")).unwrap();
    let tile = image::open(dir.join("tile.png")).unwrap().into_rgb8();
    let atlas = image::open(dir.join("baked/basecolor.png"))
        .unwrap()
        .into_rgb8();
    let spec: Value = serde_json::from_slice(&fs::read(dir.join("bake.json")).unwrap()).unwrap();
    let period = spec["materials"][slot]["tile_m"].as_f64().unwrap() as f32;
    let end = 20 + word(&data, 12) as usize;
    let doc: Value = serde_json::from_slice(&data[20..end]).unwrap();
    let read = |a: &Value| {
        let acc = &doc["accessors"][a.as_u64().unwrap() as usize];
        let view = &doc["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
        assert!(view.get("byteStride").is_none());
        (
            end + 8
                + view["byteOffset"].as_u64().unwrap_or(0) as usize
                + acc["byteOffset"].as_u64().unwrap_or(0) as usize,
            acc["count"].as_u64().unwrap() as usize,
            acc["componentType"].as_u64().unwrap(),
        )
    };
    let mut errors = vec![];
    let mut smooth = vec![];
    for node in doc["nodes"].as_array().unwrap() {
        let mesh = node["mesh"].as_u64().unwrap() as usize;
        for p in doc["meshes"][mesh]["primitives"].as_array().unwrap() {
            if doc["materials"][p["material"].as_u64().unwrap() as usize]["extras"]["tuligo_baked"]
                != true
            {
                continue;
            }
            assert!(node.get("matrix").is_none() && node.get("children").is_none());
            assert!(node
                .get("rotation")
                .is_none_or(|v| v == &json!([0., 0., 0., 1.])));
            assert!(node
                .get("translation")
                .is_none_or(|v| v == &json!([0., 0., 0.])));
            assert!(node.get("scale").is_none_or(|v| v == &json!([1., 1., 1.])));
            let (pos, _, _) = read(&p["attributes"]["POSITION"]);
            let (tex, _, _) = read(&p["attributes"]["TEXCOORD_0"]);
            let (start, count, kind) = read(&p["indices"]);
            let point = |i: usize| {
                let get = |j: usize| f32::from_bits(word(&data, pos + 12 * i + 4 * j));
                Vec3::new(get(0), -get(2), get(1))
            };
            let uv = |i: usize| {
                Vec2::new(
                    f32::from_bits(word(&data, tex + 8 * i)),
                    f32::from_bits(word(&data, tex + 8 * i + 4)),
                )
            };
            let mut seen = BTreeMap::new();
            for k in (0..count).step_by(3) {
                let indices = [k, k + 1, k + 2].map(|i| match kind {
                    5125 => word(&data, start + i * 4) as usize,
                    5123 => u16::from_le_bytes(
                        data[start + i * 2..start + i * 2 + 2].try_into().unwrap(),
                    ) as usize,
                    _ => panic!("unexpected index type"),
                });
                let points = indices.map(point);
                let face = (points[1] - points[0])
                    .cross(points[2] - points[0])
                    .normalize_or_zero();
                if face == Vec3::ZERO {
                    continue;
                }
                let n = face.abs();
                let axis = if n.z > n.x.max(n.y) {
                    2
                } else if n.x > n.y {
                    0
                } else {
                    1
                };
                let old = |p: Vec3, ax| match ax {
                    0 => Vec2::new(p.y, p.z) / period,
                    1 => Vec2::new(p.x, p.z) / period,
                    _ => Vec2::new(p.x, p.y) / period,
                };
                for i in 0..3 {
                    let j = (i + 1) % 3;
                    let key = |p: Vec3| p.to_array().map(|x| if x == 0. { 0 } else { x.to_bits() });
                    let (a, b) = if key(points[i]) < key(points[j]) {
                        (i, j)
                    } else {
                        (j, i)
                    };
                    let pair = (key(points[a]), key(points[b]));
                    let (u, v) = (uv(indices[a]), uv(indices[b]));
                    if let Some((other, prev, s, t)) = seen.remove(&pair) {
                        if other == axis {
                            continue;
                        }
                        let mut e = [0f64; 2];
                        for f in [0.25, 0.5, 0.75] {
                            let q = points[a].lerp(points[b], f);
                            let diff = |a: Vec3, b: Vec3| (a - b).abs().element_sum() as f64 / 9.;
                            e[0] += diff(
                                sample(&tile, old(q, axis), true),
                                sample(&tile, old(q, other), true),
                            );
                            e[1] += diff(
                                sample(&atlas, u.lerp(v, f), false),
                                sample(&atlas, Vec2::lerp(s, t, f), false),
                            );
                        }
                        errors.push(e);
                        if face.dot(prev) > 0.95 {
                            smooth.push(e);
                        }
                    } else {
                        seen.insert(pair, (axis, face, u, v));
                    }
                }
            }
        }
    }
    let summary = |v: Vec<[f64; 2]>| {
        let stats = |i: usize| {
            if v.is_empty() {
                return Value::Null;
            }
            let mut a: Vec<_> = v.iter().map(|p| p[i]).collect();
            a.sort_by(f64::total_cmp);
            json!({"mean":a.iter().sum::<f64>()/a.len()as f64,"p95":a[a.len()*95/100]})
        };
        json!({"edges":v.len(),"before":stats(0),"after":stats(1)})
    };
    json!({"all":summary(errors),"smooth":summary(smooth),"asset":verify(source,&data,&doc,slot)})
}
fn main() {
    let path = std::env::args().nth(1).unwrap();
    let root = Path::new(&path);
    let mut results = json!({});
    let records: Value =
        serde_json::from_slice(&fs::read(root.join("results.json")).unwrap()).unwrap();
    for record in records.as_array().unwrap() {
        let name = record["name"].as_str().unwrap();
        results[name] = inspect(
            &root.join(name),
            record["slot"].as_str().unwrap(),
            record["source"].as_str().unwrap(),
        );
    }
    println!("{results:#}");
    fs::File::create_new(root.join("seams.json"))
        .map(|f| serde_json::to_writer_pretty(f, &results).unwrap())
        .unwrap();
}
