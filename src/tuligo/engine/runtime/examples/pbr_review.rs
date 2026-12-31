//! Compare an identical tile set with dominant-axis mapping and six-view baking.
//! Run at the Tuligo root: pbr_review BEFORE AFTER NEW_DIR [repeats] [spp]
use image::{Rgb, RgbImage};
use serde_json::{json, Value};
use std::f32::consts::TAU;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};
fn write(path: impl AsRef<Path>, v: &Value) {
    fs::write(path, serde_json::to_vec_pretty(v).unwrap()).unwrap();
}
fn run(exe: &Path, args: &[&str], log: &str) -> Value {
    let t = Instant::now();
    let out = Command::new(exe).args(args).arg("--json").output().unwrap();
    let ms = t.elapsed().as_secs_f64() * 1000.;
    fs::write(log, &out.stdout).unwrap();
    assert!(
        out.status.success(),
        "{args:?} {} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let r: Value = serde_json::from_slice(&out.stdout).unwrap();
    let mut v = r["result"].clone();
    v["process_ms"] = json!(ms);
    v
}
fn byte(v: f32) -> u8 {
    (v.clamp(0., 1.) * 255.).round() as u8
}
fn pigment(kind: usize, x: f32, y: f32) -> ([f32; 3], f32, f32, f32) {
    let (u, v) = (TAU * x, TAU * y);
    let f = (u * 3. + (v * 2.).cos()).sin() * (v * 3. + u.sin()).cos();
    let grain = (u * 34. + (v * 19.).sin()).sin() * (v * 37. + (u * 22.).sin()).cos();
    let t = match kind {
        0 => {
            let spots = ((u * 3. + v.sin() * 1.9 + (v * 3.).cos() * 0.5).sin()
                + (v * 4. + (u * 2.).sin() * 1.6).cos()
                + f * 0.4
                - 1.14)
                * 3.;
            let s = spots.clamp(0., 1.);
            let p = 0.08 * f + 0.032 * grain;
            (
                [
                    0.97 + p - 0.49 * s,
                    0.60 + p - 0.36 * s,
                    0.13 + p - 0.06 * s,
                ],
                0.38 + p + 0.16 * s,
                0.,
                0.1 * s + 0.035 * grain,
            )
        }
        1 => {
            let band = (v * 4. + 2.9 * u.sin() + 1.15 * (2. * u).sin() + 0.22 * f).cos();
            let gild = ((band - 0.93) * 18.).clamp(0., 1.);
            let a = 0.05 * grain + 0.11 * f;
            (
                [
                    0.055 + gild * 0.86 + a * 0.3,
                    0.43 + gild * 0.22 + a,
                    0.52 - gild * 0.24 + a,
                ],
                0.31 + 0.08 * f,
                0.27 + 0.61 * gild,
                0.12 * gild + grain * 0.015,
            )
        }
        _ => {
            let vein = (u * 2. + v + 1.6 * (v + u.sin()).sin() + 0.49 * f + 0.03 * grain)
                .sin()
                .abs();
            let k = 0.83 + f * 0.072 + grain * 0.025 - 0.24 * (-vein * 12.).exp();
            (
                [k, k * 0.93, k * 0.82],
                0.53 + 0.14 * f,
                0.,
                0.03 * grain + 0.01 * f,
            )
        }
    };
    t
}
fn maps(kind: usize) {
    let mut c = RgbImage::new(512, 512);
    let mut mr = c.clone();
    let mut n = c.clone();
    for y in 0..512 {
        for x in 0..512 {
            let u = (x as f32 + 0.5) / 512.;
            let v = (y as f32 + 0.5) / 512.;
            let (rgb, r, m, h) = pigment(kind, u, v);
            c.put_pixel(x, y, Rgb(rgb.map(byte)));
            mr.put_pixel(x, y, Rgb([255, byte(r), byte(m)]));
            let q = glam::Vec3::new(
                h - pigment(kind, u + 1. / 512., v).3,
                h - pigment(kind, u, v + 1. / 512.).3,
                0.55,
            )
            .normalize();
            n.put_pixel(x, y, Rgb(q.to_array().map(|a| byte(0.5 + 0.5 * a))));
        }
    }
    c.save("tile.png").unwrap();
    n.save("n.png").unwrap();
    mr.save("mr.png").unwrap();
}
fn main() {
    let args = std::env::args().collect::<Vec<_>>();
    let old = fs::canonicalize(&args[1]).unwrap();
    let new = fs::canonicalize(&args[2]).unwrap();
    let repo = std::env::current_dir().unwrap();
    let out = PathBuf::from(&args[3]);
    fs::create_dir(&out).unwrap();
    let out = fs::canonicalize(&out).unwrap();
    let repeats = args.get(4).map_or(3, |s| s.parse::<usize>().unwrap());
    let spp = args.get(5).map_or("16", String::as_str);
    let mut results = json!([]);
    for (i, (name, path, slot, tile, eye, target, lens, w, h)) in [
        (
            "frog",
            "outputs/frog-native/smooth/model.glb",
            "Sun",
            0.42,
            [1.87, -3.67, 1.71],
            [0., 0., 0.744],
            82.,
            800,
            800,
        ),
        (
            "bird",
            "output/native-production/Kingfisher/shot-001/Plant.glb",
            "Jade",
            0.14,
            [-0.88, -0.70, 0.55],
            [0., 0., 0.181],
            56.,
            960,
            720,
        ),
        (
            "hall",
            "outputs/codex-tuligo-demo/v1/Building.glb",
            "Marble",
            3.8,
            [21., -49., 7.],
            [0., 0., 8.9],
            43.,
            1000,
            640,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let folder = out.join(name);
        fs::create_dir(&folder).unwrap();
        std::env::set_current_dir(&folder).unwrap();
        let source = repo.join(path);
        let input = source.to_str().unwrap();
        maps(i);
        let shot = json!({"eye_m":eye,"target_m":target,"lens_mm":lens,"sensor_mm":36,"height_ratio":h as f64/w as f64,"azimuth_deg":-128,"elevation_deg":36});
        let mut art = json!({"glb_materials":true,"exposure":0.51,"fill":0.12,"direct":3.7,"sky":1.,"warmth":0.3,"sun_angle":19,"haze":0,"grain":0,"bloom":0,"studio_set":{"floor_rgb":[0.85,0.84,0.79]},"contrast":1.1,
        "softboxes":[{"azimuth_deg":2,"elevation_deg":54,"size_deg":[60,56],"radiance":[9.45,9.31,9.39]},{"azimuth_deg":-120,"elevation_deg":36,"size_deg":[44,50],"radiance":[1.8,1.9,2.1]},{"azimuth_deg":112,"elevation_deg":49,"size_deg":[39,45],"radiance":[6.8,7.3,7.8]}]});
        if i == 2 {
            art = json!({"glb_materials":true,"exposure":0.88,"fill":1.15,"direct":6.35,"warmth":0.5,"sun_angle":1.48,"sky":0.55,"shoulder":0.695,"contrast":1.05,"grain":0});
        }
        let maps = json!({"basecolor":"tile.png","mr":"mr.png","normal":"n.png"});
        let mut layer = maps.clone();
        layer["tile_m"] = json!(tile);
        write("shot.json", &shot);
        write("after-art.json", &art);
        art["pbr"][slot] = json!({"tile_m":tile,"maps":maps});
        write("before-art.json", &art);
        let mut cfg = json!({"size":if i==2 {2048}else{1024},"view_size":768,"select":[slot],"padding":3,"power":3.0});
        cfg["materials"][slot] = layer;
        write("bake.json", &cfg);
        let b = run(
            &new,
            &["bake", input, "bake.json", "baked"],
            "bake-log.json",
        );
        println!("{name}: baked {} ms {}", b["process_ms"], b["coverage"]);
        let mut records = json!({"name":name,"source":path,"slot":slot,"bake":b,"spp":spp,"before":[],"after":[]});
        for trial in 0..=repeats {
            for j in 0..2 {
                let next = (trial + j) % 2 == 1;
                let (exe, glb, key, art) = if next {
                    (&new, "baked/model.glb", "after", "after-art.json")
                } else {
                    (&old, input, "before", "before-art.json")
                };
                let tag = format!("{key}-{trial}");
                let frame = run(
                    exe,
                    &[
                        "trace",
                        glb,
                        &tag,
                        "--stream-glb",
                        "--art",
                        art,
                        "--shot",
                        "shot.json",
                        "--width",
                        &w.to_string(),
                        "--height",
                        &h.to_string(),
                        "--spp",
                        spp,
                    ],
                    &format!("{tag}.json"),
                );
                println!("{tag}: {} ms", frame["process_ms"]);
                if trial != 0 || repeats == 0 {
                    records[key].as_array_mut().unwrap().push(json!({"process_ms":frame["process_ms"],"timing":frame["metrics"],"elapsed_s":frame["elapsed_s"]}));
                }
            }
        }
        results.as_array_mut().unwrap().push(records);
        write(out.join("results.json"), &results);
    }
}
