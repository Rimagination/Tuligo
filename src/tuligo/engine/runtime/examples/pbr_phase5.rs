//! Run from Tuligo root: pbr_phase5 V4 V5 outputs/pbr-review outputs/pbr5
//! The input folder is read-only. All timings use release binaries.
use serde_json::{json, Value};
use std::{fs, path::Path, process::Command, time::Instant};
fn read(p: impl AsRef<Path>) -> Value {
    serde_json::from_slice(&fs::read(p).unwrap()).unwrap()
}
fn write(p: impl AsRef<Path>, v: &Value) {
    fs::write(p, serde_json::to_vec_pretty(v).unwrap()).unwrap()
}
fn run(exe: &Path, args: &[&str]) -> f64 {
    let t = Instant::now();
    let r = Command::new(exe).args(args).arg("--json").output().unwrap();
    let ms = t.elapsed().as_secs_f64() * 1000.;
    assert!(
        r.status.success(),
        "{args:?}: {} {}",
        String::from_utf8_lossy(&r.stdout),
        String::from_utf8_lossy(&r.stderr)
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&r.stdout).unwrap()["ok"],
        true
    );
    ms
}
fn main() {
    let args = std::env::args().collect::<Vec<_>>();
    let [v4, v5, input] = [1, 2, 3].map(|i| fs::canonicalize(&args[i]).unwrap());
    let repo = std::env::current_dir().unwrap();
    let out = repo.join(&args[4]);
    fs::create_dir_all(&out).unwrap();
    if args.get(5).map(String::as_str) == Some("--steady-bird") {
        return steady_bird(&out, &v4, &v5);
    }
    let records = read(input.join("results.json"));
    if args.get(5).map(String::as_str) == Some("--extend-bird") {
        let mut log = read(out.join("timings.json"));
        for tag in ["v4", "v5", "direct"] {
            assert_eq!(log["bird"][tag]["runs"].as_array().unwrap().len(), 4);
        }
        render(&out, &v4, &v5, &mut log, 4);
        return;
    }
    let mut log = json!({});
    for record in records.as_array().unwrap() {
        let name = record["name"].as_str().unwrap();
        let source = repo.join(record["source"].as_str().unwrap());
        let source = source.to_str().unwrap();
        let base = input.join(name);
        let dir = out.join(name);
        fs::create_dir(&dir).unwrap();
        std::env::set_current_dir(&dir).unwrap();
        for file in [
            "tile.png",
            "mr.png",
            "n.png",
            "after-art.json",
            "before-art.json",
            "shot.json",
            "bake.json",
        ] {
            fs::copy(base.join(file), file).unwrap();
        }
        let mut plan = read("bake.json");
        write("v4.json", &plan);
        if name == "bird" {
            plan["materials"]["Jade"]["projection"] = json!("cylinder_z");
        }
        write("bake.json", &plan);
        for k in 0..3 {
            for j in 0..2 {
                let old = (k + j) % 2 == 0;
                let (exe, tag, file) = if old {
                    (&v4, "v4", "v4.json")
                } else {
                    (&v5, "v5", "bake.json")
                };
                let target = if k == 0 {
                    if old { "original" } else { "baked" }.to_string()
                } else {
                    format!("repeat-{tag}-{k}")
                };
                let ms = run(exe, &["bake", source, file, &target]);
                let report = read(format!("{target}/report.json"));
                assert_eq!(report["triangles"], report["output_triangles"]);
                let row = &mut log[name][tag];
                if k == 0 {
                    *row =
                        json!({"bake_ms":[],"glb_bytes":report["bytes"],"atlas_bytes":0,"runs":[]});
                    let size: u64 = ["basecolor.png", "normal.png", "mr.png"]
                        .iter()
                        .map(|p| fs::metadata(Path::new(&target).join(p)).unwrap().len())
                        .sum();
                    row["atlas_bytes"] = json!(size);
                }
                row["bake_ms"].as_array_mut().unwrap().push(json!(ms));
                let reference = if old {
                    base.join("baked")
                } else {
                    dir.join("baked")
                };
                if k > 0 || old {
                    for f in ["model.glb", "basecolor.png", "mr.png", "normal.png"] {
                        assert!(
                            fs::read(reference.join(f)).unwrap()
                                == fs::read(Path::new(&target).join(f)).unwrap(),
                            "changed {name}/{f}"
                        );
                    }
                }
                if k > 0 {
                    fs::remove_dir_all(&target).unwrap();
                }
            }
        }
        if name == "bird" {
            run(&v5, &["bake", source, "v4.json", "deghost"]);
            run(
                &v5,
                &[
                    "trace",
                    "deghost/model.glb",
                    "deghost-frame",
                    "--stream-glb",
                    "--width",
                    "960",
                    "--height",
                    "720",
                    "--spp",
                    "64",
                    "--art",
                    "after-art.json",
                    "--shot",
                    "shot.json",
                ],
            );
        }
        let mut job = read(base.join("after-series.json"));
        assert_eq!(job["views"].as_array().unwrap().len(), 6);
        for tag in ["v4", "v5", "direct"] {
            if tag == "direct" && name != "bird" {
                continue;
            }
            job["glb"] = match tag {
                "v4" => json!("original/model.glb"),
                "v5" => json!("baked/model.glb"),
                _ => json!(source),
            };
            job["art"] = json!(if tag == "direct" {
                "before-art.json"
            } else {
                "after-art.json"
            });
            write(format!("{tag}-series.json"), &job);
        }
        println!("{name} bake complete");
        write(out.join("timings.json"), &log);
    }
    let fixtures: Vec<_> = records
        .as_array()
        .unwrap()
        .iter()
        .map(|r| json!({"name":r["name"],"source":r["source"],"slot":r["slot"]}))
        .collect();
    write(out.join("results.json"), &json!(fixtures));
    render(&out, &v4, &v5, &mut log, 0);
}
fn render(out: &Path, v4: &Path, v5: &Path, log: &mut Value, start: usize) {
    // Balance AB / BA, and rotate a third direct-mapping control on the bird.
    for round in start..start + 4 {
        for name in ["bird", "frog", "hall"] {
            if start > 0 && name != "bird" {
                continue;
            }
            std::env::set_current_dir(out.join(name)).unwrap();
            let mut order = if round % 2 == 0 {
                vec!["v4", "v5"]
            } else {
                vec!["v5", "v4"]
            };
            if name == "bird" {
                order.insert([2, 0, 0, 2][round % 4], "direct");
            }
            for tag in order {
                let exe = if tag == "v5" { v5 } else { v4 };
                let target = format!("{tag}-{round}");
                let time = run(
                    exe,
                    &[
                        "studio",
                        &format!("{tag}-series.json"),
                        &target,
                        "--stream-glb",
                    ],
                );
                let mut frames = vec![];
                for f in 0..6 {
                    let m = read(format!("{target}/frames/{f:06}.json"));
                    assert_eq!(m["spp"], 64);
                    assert_eq!(
                        m["reuse"]["traced_pixels"],
                        m["width"].as_u64().unwrap() * m["height"].as_u64().unwrap()
                    );
                    assert_eq!(m["retone"], false);
                    if f > 0 {
                        assert_eq!(m["edit"]["resident"], true);
                    }
                    frames.push(m);
                }
                let v = &mut log[name][tag];
                if v.is_null() {
                    *v = json!({"runs":[]});
                }
                let t = frames
                    .iter()
                    .skip(1)
                    .map(|v| v["to_png_s"].as_f64().unwrap())
                    .sum::<f64>()
                    * 200.;
                println!("round {round} {name}/{tag} mean {t:.1} ms");
                v["runs"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"process_ms":time,"frames":frames}));
                write(out.join("timings.json"), &log);
            }
        }
    }
}

// Separate long runs: no startup, retone or repeated camera samples in time statistics.
fn steady_bird(out: &Path, old: &Path, new: &Path) {
    std::env::set_current_dir(out.join("bird")).unwrap();
    let mut results = json!({"v4":[],"v5":[]});
    for (round, tag) in ["v4", "v5", "v5", "v4"].into_iter().enumerate() {
        let target = format!("steady-{round}-{tag}");
        let path = format!("{target}.json");
        let mut job = read(format!("{tag}-series.json"));
        let cameras = job["views"].as_array().unwrap();
        let mut views = vec![cameras[0].clone()];
        for _ in 0..6 {
            views.extend_from_slice(&cameras[1..6]);
        }
        job["views"] = Value::Array(views);
        write(&path, &job);
        run(
            if tag == "v4" { old } else { new },
            &["studio", &path, &target, "--stream-glb"],
        );
        for i in 1..=30 {
            let frame = read(format!("{target}/frames/{i:06}.json"));
            assert_eq!(frame["spp"], 64);
            assert_eq!(frame["edit"]["resident"], true);
            assert_eq!(frame["reuse"]["traced_pixels"], 960 * 720);
            assert_eq!(frame["retone"], false);
            results[tag].as_array_mut().unwrap().push(frame);
        }
        println!("completed {target}");
        write(out.join("steady.json"), &results);
    }
}
