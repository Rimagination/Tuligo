//! Exercise six aligned RGBA and roughness/metallic reference pairs on the bird.
use image::{Rgb, RgbImage, Rgba, RgbaImage};
use serde_json::{json, Value};
use std::{fs, path::Path, process::Command};
fn main() {
    let args = std::env::args().collect::<Vec<_>>();
    let exe = fs::canonicalize(&args[1]).unwrap();
    let source =
        fs::canonicalize("output/native-production/Kingfisher/shot-001/Plant.glb").unwrap();
    let input = source.to_str().unwrap();
    let root = Path::new(&args[2]);
    for name in ["frog", "bird", "hall"] {
        for tag in ["before", "after"] {
            let dir = root.join(name);
            let img = image::open(dir.join(format!("{tag}-1/frames/000000.png"))).unwrap();
            img.thumbnail(440, 360)
                .to_rgb8()
                .save(dir.join(format!("{tag}.png")))
                .unwrap();
        }
    }
    std::env::set_current_dir(root.join("bird")).unwrap();
    let run = |args: &[&str]| -> Value {
        let r = Command::new(&exe)
            .args(args)
            .arg("--json")
            .output()
            .unwrap();
        assert!(
            r.status.success(),
            "{} {}",
            String::from_utf8_lossy(&r.stderr),
            String::from_utf8_lossy(&r.stdout)
        );
        serde_json::from_slice::<Value>(&r.stdout).unwrap()["result"].clone()
    };
    run(&["project", input, "projection", "--size", "768"]);
    fs::create_dir("refs").unwrap();
    let mut plan: Value = serde_json::from_slice(&fs::read("bake.json").unwrap()).unwrap();
    for name in ["front", "back", "left", "right", "top", "bottom"] {
        let ps = image::open(format!("projection/views/{name}-position.png"))
            .unwrap()
            .to_rgba16();
        let mut rgb = RgbaImage::new(768, 768);
        let mut mr = RgbImage::new(768, 768);
        let mut count = 0;
        for (u, v, p) in ps.enumerate_pixels() {
            if p[3] == 0 {
                continue;
            }
            count += 1;
            let [x, y, z, _] = p.0.map(|q| q as f32 / 65535.);
            let f = z * 6.8 + 0.27 * (16. * x + 2. * y).sin() + 0.08 * (56. * y).cos();
            let line = (f - f.round()).abs();
            let thin = (line - 0.093).abs();
            let gold = ((0.033 - line).max(0.014 - thin) * 130. + 0.5).clamp(0., 1.);
            let jade = (0.48
                + 0.38 * (f * std::f32::consts::PI).cos()
                + 0.14 * (x * 560. + 4. * (y * 95.).sin()).cos())
            .clamp(0., 1.);
            let c = |a: f32, b: f32| (a * (1. - gold) + b * gold) as u8;
            rgb.put_pixel(
                u,
                v,
                Rgba([
                    c(5. + jade * 15., 247.),
                    c(77. + jade * 99., 187.),
                    c(99. + jade * 74., 72.),
                    255,
                ]),
            );
            mr.put_pixel(u, v, Rgb([255, c(104., 62.), c(42., 204.)]));
        }
        assert!(count > 100);
        let a = format!("refs/{name}.png");
        let b = format!("refs/{name}-mr.png");
        rgb.save(&a).unwrap();
        mr.save(&b).unwrap();
        plan["views"][name] = json!({"basecolor":a,"mr":b});
    }
    fs::write("projection.json", serde_json::to_vec_pretty(&plan).unwrap()).unwrap();
    let report = run(&["bake", input, "projection.json", "projected"]);
    println!("{}", report["coverage"]);
    assert!(report["coverage"]["painted"].as_u64().unwrap() > 100000);
    run(&[
        "trace",
        "projected/model.glb",
        "six",
        "--stream-glb",
        "--art",
        "after-art.json",
        "--shot",
        "shot.json",
        "--width",
        "960",
        "--height",
        "720",
        "--spp",
        "96",
    ]);
    image::open("six/frames/000000.png")
        .unwrap()
        .thumbnail(480, 360)
        .to_rgb8()
        .save("six.png")
        .unwrap();
}
