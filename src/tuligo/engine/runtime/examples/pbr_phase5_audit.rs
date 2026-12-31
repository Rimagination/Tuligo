//! Verify runtime changes on identical fourth-stage GLBs after timing,
//! then export thumbnails, full-resolution crops and texture statistics.
use serde_json::json;
use std::{fs, process::Command};
fn main() {
    let args = std::env::args().collect::<Vec<_>>();
    let exe = fs::canonicalize(&args[1]).unwrap();
    let out = fs::canonicalize(&args[2]).unwrap();
    let mut audit = json!({});
    for (n, (x, y, w, h)) in [
        ("bird", (365, 123, 305, 277)),
        ("frog", (252, 203, 300, 354)),
        ("hall", (224, 214, 410, 310)),
    ] {
        std::env::set_current_dir(out.join(n)).unwrap();
        let r = Command::new(&exe)
            .args([
                "studio",
                "v4-series.json",
                "same-asset",
                "--stream-glb",
                "--json",
            ])
            .output()
            .unwrap();
        assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stdout));
        let mut diffs = Vec::new();
        for f in 0..6 {
            let load = |dir: &str| {
                image::open(format!("{dir}/frames/{f:06}.png"))
                    .unwrap()
                    .to_rgb16()
            };
            let a = load("v4-0");
            let b = load("same-asset");
            assert_eq!(a.dimensions(), b.dimensions());
            let (mut max, mut sum, mut count) = (0u16, 0u64, 0usize);
            for (&p, &q) in a.as_raw().iter().zip(b.as_raw()) {
                let d = p.abs_diff(q);
                max = max.max(d);
                sum += d as u64;
                count += usize::from(d > 0);
            }
            diffs.push(json!({"max_u16":max,"mean_u16":sum as f64/a.as_raw().len() as f64,"different_channels":count}));
        }
        audit[n]["same_glb"] = json!(diffs);
        for (label, dir) in [("v4", "v4-0"), ("v5", "v5-0"), ("blend", "deghost-frame")] {
            if label == "blend" && n != "bird" {
                continue;
            }
            let img = image::open(format!("{dir}/frames/000000.png")).unwrap();
            img.thumbnail(480, 400)
                .to_rgb8()
                .save(format!("{label}.png"))
                .unwrap();
            img.crop_imm(x, y, w, h)
                .to_rgb8()
                .save(format!("{label}-detail.png"))
                .unwrap();
        }
        if n == "bird" {
            // Intermediate metallicity is an indicator of blending, not a
            // ground truth for line continuity. Ignore empty and black texels.
            for dir in ["original", "deghost", "baked"] {
                let mr = image::open(format!("{dir}/mr.png")).unwrap().to_rgb8();
                let rgb = image::open(format!("{dir}/basecolor.png"))
                    .unwrap()
                    .to_rgb8();
                let mut counts = [0u64; 3];
                for (p, c) in mr.pixels().zip(rgb.pixels()) {
                    if c.0 == [0, 0, 0] {
                        continue;
                    }
                    counts[if p[2] < 102 {
                        0
                    } else if p[2] > 191 {
                        2
                    } else {
                        1
                    }] += 1;
                }
                let all = counts.iter().sum::<u64>() as f64;
                audit[n][dir] = json!({"texels_including_padding":all,"mid_percent":counts[1] as f64*100./all,"high_percent":counts[2] as f64*100./all});
            }
        }
        fs::write(
            out.join("audit.json"),
            serde_json::to_vec_pretty(&audit).unwrap(),
        )
        .unwrap();
    }
}
