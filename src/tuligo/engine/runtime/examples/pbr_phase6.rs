//! Run at Tuligo root. Compare V5/V6 in alternating order on the V5 fixtures.
//! Each sample is a new process. Keep all timing records but only one image series.
use serde_json::{json, Value};
use std::{fs, path::Path, process::Command, time::Instant};
fn read(p: impl AsRef<Path>) -> Value {
    serde_json::from_slice(&fs::read(p).unwrap()).unwrap()
}
fn write(p: impl AsRef<Path>, v: &Value) {
    fs::write(p, serde_json::to_vec_pretty(v).unwrap()).unwrap()
}
fn run(bin: &Path, args: &[&str]) -> (f64, Value) {
    let t = Instant::now();
    let r = Command::new(bin).args(args).arg("--json").output().unwrap();
    let ms = t.elapsed().as_secs_f64() * 1000.;
    assert!(
        r.status.success(),
        "{args:?} {} {}",
        String::from_utf8_lossy(&r.stdout),
        String::from_utf8_lossy(&r.stderr)
    );
    let record: Value = serde_json::from_slice(&r.stdout).unwrap();
    assert_eq!(record["ok"], true);
    (ms, record["result"].clone())
}
fn compare(a: &str, b: &str) -> u16 {
    let load = |p: &str| image::open(p).unwrap().to_rgb16();
    let (a, b) = (load(a), load(b));
    assert_eq!(a.dimensions(), b.dimensions());
    a.as_raw()
        .iter()
        .zip(b.as_raw())
        .map(|(x, y)| x.abs_diff(*y))
        .max()
        .unwrap()
}
fn validate_pair(a: &str, b: &str) -> Value {
    let mut stats = json!({});
    for map in ["basecolor.png", "mr.png", "normal.png"] {
        let max = compare(&format!("{a}/{map}"), &format!("{b}/{map}"));
        stats[map] = json!(max);
        assert_eq!(max, 0, "{map}");
    }
    stats
}
// Independent long sequences. Retain the frame records and remove only
// the disposable image directory created by this invocation.
fn steady(out: &Path, old: &Path, new: &Path) {
    let mut log = json!({});
    let path = out.join("steady.json");
    fs::File::create_new(&path).unwrap();
    for index in 0..4 {
        for name in ["bird", "hall", "frog"] {
            let (tag, bin) = if index == 0 || index == 3 {
                ("v5", old)
            } else {
                ("v6", new)
            };
            std::env::set_current_dir(out.join(name)).unwrap();
            let mut job = read(format!("{tag}.json"));
            let base = job["views"].as_array().unwrap();
            let mut poses = vec![base[0].clone()];
            for _ in 0..6 {
                poses.extend_from_slice(&base[1..6]);
            }
            job["views"] = json!(poses);
            let folder = format!("steady-{index}-{tag}");
            let spec = format!("steady-{tag}.json");
            write(&spec, &job);
            run(bin, &["studio", &spec, &folder, "--stream-glb"]);
            let mut frames = Vec::new();
            for i in 1..=30 {
                let f = read(format!("{folder}/frames/{i:06}.json"));
                assert_eq!(f["spp"], 64);
                assert_eq!(f["edit"]["resident"], true);
                assert_eq!(f["retone"], false);
                assert_eq!(
                    f["reuse"]["traced_pixels"],
                    f["width"].as_u64().unwrap() * f["height"].as_u64().unwrap()
                );
                frames.push(f);
            }
            let entry = &mut log[name][tag];
            if entry.is_null() {
                *entry = json!([]);
            }
            entry.as_array_mut().unwrap().extend(frames);
            write(&path, &log);
            fs::remove_dir_all(&folder).unwrap();
            println!("{index} {name} {tag} completed");
        }
    }
}
fn main() {
    let args = std::env::args().collect::<Vec<_>>();
    let [old, new, fixtures] = [1, 2, 3].map(|i| fs::canonicalize(&args[i]).unwrap());
    let repo = std::env::current_dir().unwrap();
    let out = repo.join(&args[4]);
    if args.get(5).map(String::as_str) == Some("--steady") {
        return steady(&out, &old, &new);
    }
    fs::create_dir(&out).unwrap();
    let records = read(fixtures.join("results.json"));
    write(out.join("models.json"), &records);
    let mut log = json!({});
    for m in records.as_array().unwrap() {
        let name = m["name"].as_str().unwrap();
        let dir = out.join(name);
        fs::create_dir(&dir).unwrap();
        let base = fixtures.join(name);
        std::env::set_current_dir(&dir).unwrap();
        for file in [
            "tile.png",
            "n.png",
            "mr.png",
            "bake.json",
            "shot.json",
            "after-art.json",
        ] {
            fs::copy(base.join(file), file).unwrap();
        }
        let mut job = read(base.join("v5-series.json"));
        let mut views = job["views"].as_array().unwrap().clone();
        views.extend_from_within(1..6);
        job["views"] = json!(views);
        let source = repo.join(m["source"].as_str().unwrap());
        let input = source.to_str().unwrap();
        for t in ["v5", "v6"] {
            job["glb"] = json!(format!("{t}/model.glb"));
            write(format!("{t}.json"), &job);
            log[name][t] = json!({"bake":[],"cold":[],"series":[]});
        }
        let mut plan = read("bake.json");
        plan["size"] = json!(4096);
        write("4k.json", &plan);
        for trial in 0..3 {
            for j in 0..2 {
                let (bin, tag) = if (trial + j) % 2 == 0 {
                    (&old, "v5")
                } else {
                    (&new, "v6")
                };
                let folder = if trial == 0 {
                    tag.to_string()
                } else {
                    format!("bake-{tag}-{trial}")
                };
                let (ms, report) = run(bin, &["bake", input, "bake.json", &folder]);
                assert_eq!(report["triangles"], report["output_triangles"]);
                let row = &mut log[name][tag];
                row["bake"].as_array_mut().unwrap().push(
                    json!({"wall_ms":ms,"timing":report["timing"],"bytes":report["texture_bytes"]}),
                );
                if trial > 0 {
                    for file in ["model.glb", "basecolor.png", "mr.png", "normal.png"] {
                        assert!(
                            fs::read(Path::new(&folder).join(file)).unwrap()
                                == fs::read(Path::new(tag).join(file)).unwrap()
                        );
                    }
                    fs::remove_dir_all(folder).unwrap();
                }
            }
        }
        log[name]["maps"] = validate_pair("v5", "v6");
        assert!(
            fs::read("v5/model.glb").unwrap() == fs::read(base.join("baked/model.glb")).unwrap()
        );
        println!("bake {name} finished");
        write(out.join("results.json"), &log);
    }
    // Include both wall time to CLI exit and engine time to first PNG.
    for trial in 0..4 {
        for name in ["bird", "hall", "frog"] {
            std::env::set_current_dir(out.join(name)).unwrap();
            let record = records
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["name"] == name)
                .unwrap();
            let source = repo.join(record["source"].as_str().unwrap());
            let input = source.to_str().unwrap();
            let view = read("v5.json")["views"][0].clone();
            let (w, h) = (view["width"].to_string(), view["height"].to_string());
            for j in 0..2 {
                let v5 = (trial + j) % 2 == 0;
                let (bin, tag) = if v5 { (&old, "v5") } else { (&new, "v6") };
                let row = &mut log[name][tag];
                let target = format!("{tag}-run-{trial}");
                let (ms, _) = run(
                    bin,
                    &["studio", &format!("{tag}.json"), &target, "--stream-glb"],
                );
                let mut frames = Vec::new();
                for i in 0..=10 {
                    let f = read(format!("{target}/frames/{i:06}.json"));
                    assert_eq!(f["spp"], 64);
                    assert_eq!(f["width"], view["width"]);
                    assert_eq!(f["height"], view["height"]);
                    assert_eq!(
                        f["reuse"]["traced_pixels"],
                        f["width"].as_u64().unwrap() * f["height"].as_u64().unwrap()
                    );
                    assert_eq!(f["retone"], false);
                    assert_eq!(f["edit"]["resident"], i != 0);
                    frames.push(f);
                }
                row["series"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"process_ms":ms,"frames":frames}));
                let dest = format!("{tag}-cold-{trial}");
                let asset = format!("{tag}-asset-{trial}");
                let file = format!("{asset}/model.glb");
                let timer = Instant::now();
                let mut cmd = vec![
                    "trace",
                    if v5 { file.as_str() } else { input },
                    &dest,
                    "--stream-glb",
                    "--art",
                    "after-art.json",
                    "--shot",
                    "shot.json",
                    "--width",
                    &w,
                    "--height",
                    &h,
                    "--spp",
                    "64",
                ];
                let bake = if v5 {
                    run(bin, &["bake", input, "bake.json", &asset]).0
                } else {
                    cmd.extend(["--bake", "bake.json"]);
                    0.
                };
                let (_, report) = run(bin, &cmd);
                let wall = timer.elapsed().as_secs_f64() * 1000.;
                let meta = read(format!("{dest}/frames/000000.json"));
                if !v5 {
                    assert_eq!(meta["edit"]["overlapped_bake"], true);
                }
                row["cold"].as_array_mut().unwrap().push(json!({"wall_ms":wall,"bake_ms":if v5{bake}else{report["bake"]["elapsed_s"].as_f64().unwrap()*1000.},"device_s":meta["edit"]["device_open_s"],"frame":meta}));
                assert_eq!(
                    compare(
                        &format!("{target}/frames/000000.png"),
                        &format!("{dest}/frames/000000.png")
                    ),
                    0
                );
                if v5 {
                    fs::remove_dir_all(&asset).unwrap();
                }
                fs::remove_dir_all(&dest).unwrap();
                println!("round {trial} {name} {tag}: {wall:.0} ms bake + first render");
            }
            let mut diff = 0;
            for i in 0..=10 {
                let path = |tag: &str| format!("{tag}-run-{trial}/frames/{i:06}.png");
                diff = diff.max(compare(&path("v5"), &path("v6")));
            }
            log[name]["max_delta"][trial.to_string()] = json!(diff);
            if trial > 0 {
                for tag in ["v5", "v6"] {
                    fs::remove_dir_all(format!("{tag}-run-{trial}")).unwrap();
                }
            }
            write(out.join("results.json"), &log);
        }
    }

    for name in ["hall", "bird", "frog"] {
        std::env::set_current_dir(out.join(name)).unwrap();
        let record = records
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == name)
            .unwrap();
        let source = repo.join(record["source"].as_str().unwrap());
        log[name]["4k"] = json!({"v5":[],"v6":[]});
        for trial in 0..3 {
            for j in 0..2 {
                let (bin, tag) = if (trial + j) % 2 == 0 {
                    (&old, "v5")
                } else {
                    (&new, "v6")
                };
                let folder = format!("4k-{tag}-{trial}");
                let (ms, report) =
                    run(bin, &["bake", source.to_str().unwrap(), "4k.json", &folder]);
                let r = &mut log[name]["4k"][tag];
                r.as_array_mut().unwrap().push(
                    json!({"wall_ms":ms,"timing":report["timing"],"bytes":report["texture_bytes"]}),
                );
                println!("{name} 4k {tag}: {ms:.0} ms");
                write(out.join("results.json"), &log);
            }
            let (a, b) = (format!("4k-v5-{trial}"), format!("4k-v6-{trial}"));
            log[name]["4k"]["max_delta"] = validate_pair(&a, &b);
            for dir in [a, b] {
                fs::remove_dir_all(dir).unwrap();
            }
            write(out.join("results.json"), &log);
        }
    }
}
