//! Rust-only paired CLI benchmark. Usage: geometry_review OLD_EXE NEW_EXE NEW_DIR [odd repeats]
use glam::DVec3 as V;
use serde_json::{json, Value};
use std::{
    fs,
    path::Path,
    process::{Child, Command},
    time::Instant,
};

#[cfg(windows)]
fn peak(child: &Child) -> Value {
    use std::os::windows::io::AsRawHandle;
    #[repr(C)]
    struct Counters {
        size: u32,
        faults: u32,
        peak_working_set: usize,
        rest: [usize; 7],
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn K32GetProcessMemoryInfo(
            handle: *mut std::ffi::c_void,
            info: *mut Counters,
            size: u32,
        ) -> i32;
    }
    let size = std::mem::size_of::<Counters>() as u32;
    let mut c = Counters {
        size,
        faults: 0,
        peak_working_set: 0,
        rest: [0; 7],
    };
    // The process handle stays open after wait, including for short jobs.
    assert_ne!(
        unsafe { K32GetProcessMemoryInfo(child.as_raw_handle(), &mut c, size) },
        0
    );
    json!(c.peak_working_set)
}
#[cfg(not(windows))]
fn peak(_: &Child) -> Value {
    Value::Null
}
fn write(path: &str, v: &Value) {
    fs::write(path, serde_json::to_vec_pretty(v).unwrap()).unwrap();
}
fn call(exe: &Path, args: &[&str], tag: &str) -> Value {
    let path = format!("{tag}.json");
    let file = fs::File::create_new(&path).unwrap();
    let start = Instant::now();
    let mut c = Command::new(exe)
        .args(args)
        .arg("--json")
        .stdout(file)
        .spawn()
        .unwrap();
    let status = c.wait().unwrap();
    let elapsed = start.elapsed().as_secs_f64() * 1e3;
    let v: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert!(status.success(), "{args:?} {v}");
    json!({"ms":elapsed,"peak_bytes":peak(&c),"tag":tag})
}
fn oval(id: &str, origin: [f64; 3], r: f64) -> Value {
    json!({"name":id,"kind":"oval","material":"Marble","origin":origin,"params":{"radii":[r,r,r],"segments":80,"steps":10}})
}
fn fusion(prism: bool) -> Value {
    let (a, b, cell, k) = if prism {
        (
            json!({"name":"base","kind":"organic","material":"Marble",
            "params":{"sections":[[0,0,-0.42,0.66,0.66],[0,0,0.42,0.66,0.66]],"steps":8,"segments":8}}),
            oval("button", [0., 0., 0.42], 0.34),
            0.025,
            0.,
        )
    } else {
        (
            oval("base", [0.; 3], 0.72),
            oval("button", [0.52, 0., 0.48], 0.39),
            0.008,
            0.016,
        )
    };
    json!({"metres_per_unit":1,"parts":[a,b],"fusion":{"parts":["base","button"],"cell_m":cell,"radius_m":k}})
}
fn fit_plan() -> Value {
    let mut views = Vec::new();
    let mut spheres = vec![(V::ZERO, 0.59)];
    for i in 0..8 {
        let t = i as f64 * std::f64::consts::FRAC_PI_4;
        spheres.push((V::new(t.cos() * 0.8, 0., t.sin() * 0.8), 0.13));
    }
    let mut parts: Vec<_> = spheres
        .iter()
        .enumerate()
        .map(|(i, &(p, r))| oval(&format!("p{i}"), p.to_array(), r))
        .collect();
    parts[0]["params"]["radii"] = json!([0.37, 0.44, 0.48]);
    const W: u32 = 896;
    for (i, eye) in [V::new(0., -3., 0.), V::new(3., 0., 0.), V::new(2., -2., 1.)]
        .into_iter()
        .enumerate()
    {
        let f = -eye.normalize();
        let right = f.cross(V::Z).normalize();
        let up = right.cross(f);
        let file = format!("mask-{i}.png");
        // Ray/sphere intersections, independent of the polygon renderer.
        let img = image::GrayImage::from_fn(W, W, |x, y| {
            let d = (f
                + right * ((x as f64 + 0.5) / W as f64 - 0.5)
                + up * (0.5 - (y as f64 + 0.5) / W as f64))
                .normalize();
            let yes = spheres.iter().any(|&(p, r)| {
                let v = p - eye;
                v.length_squared() - v.dot(d).powi(2) <= r * r
            });
            image::Luma([if yes { 255 } else { 0 }])
        });
        img.save(&file).unwrap();
        views.push(
            json!({"name":format!("view{i}"),"mask":file,"holdout":i==2,"min_iou":0.95,
            "shot":{"eye_m":eye.to_array(),"target_m":[0,0,0],"lens_mm":36,"sensor_mm":36}}),
        );
    }
    let adjust: Vec<_> = (0..3)
        .map(|i| json!({"part":"p0","path":["params","radii",i],"min":0.3,"max":0.78,"step":0.12}))
        .collect();
    json!({"recipe":{"metres_per_unit":1,"parts":parts},"views":views,"adjust":adjust,"rounds":7,"max_trials":48})
}
fn word(bytes: &[u8], i: usize) -> usize {
    u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as usize
}
fn geometry(path: &str) -> (Value, Vec<V>, Vec<[usize; 3]>) {
    let data = fs::read(path).unwrap();
    let end = 20 + word(&data, 12);
    let doc: Value = serde_json::from_slice(&data[20..end]).unwrap();
    let p = &doc["meshes"][0]["primitives"][0];
    let stream = |index: &Value| {
        let a = &doc["accessors"][index.as_u64().unwrap() as usize];
        let v = &doc["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
        let offset = end
            + 8
            + v["byteOffset"].as_u64().unwrap_or(0) as usize
            + a["byteOffset"].as_u64().unwrap_or(0) as usize;
        (
            offset,
            a["count"].as_u64().unwrap() as usize,
            a["componentType"].as_u64().unwrap(),
        )
    };
    let (start, n, t) = stream(&p["attributes"]["POSITION"]);
    assert_eq!(t, 5126);
    let pts: Vec<_> = (0..n)
        .map(|i| {
            let f = |k: usize| f32::from_bits(word(&data, start + i * 12 + k * 4) as u32) as f64;
            V::new(f(0), -f(2), f(1))
        })
        .collect();
    let (start, n, t) = stream(&p["indices"]);
    assert_eq!(t, 5125);
    let faces = (0..n / 3)
        .map(|i| [0, 1, 2].map(|j| word(&data, start + (3 * i + j) * 4)))
        .collect();
    (doc["extras"]["tuligo_fusion"].clone(), pts, faces)
}

fn quality(path: &str, prism: bool) -> Value {
    let (report, pts, faces) = geometry(path);
    let mut errors = Vec::new();
    let h = std::f64::consts::FRAC_PI_8;
    let planes: Vec<_> = (0..8)
        .map(|i| {
            let t = (i * 2 + 1) as f64 * h;
            V::new(t.cos(), t.sin(), 0.)
        })
        .collect();
    for &[a, b, c] in &faces {
        let p = (pts[a] + pts[b] + pts[c]) / 3.;
        let d = if prism {
            let side = planes
                .iter()
                .map(|n| p.dot(*n) - 0.66 * h.cos())
                .fold(f64::NEG_INFINITY, f64::max);
            side.max(p.z.abs() - 0.42)
                .min(p.distance(V::Z * 0.42) - 0.34)
        } else {
            let a = p.length() - 0.72;
            let b = p.distance(V::new(0.52, 0., 0.48)) - 0.39;
            a.min(b) - 0.25 * (0.016 - (a - b).abs()).max(0.).powi(2) / 0.016
        };
        errors.push(d.abs() * 1000.);
    }
    errors.sort_by(f64::total_cmp);
    let mut out = json!({"topology":report,"bytes":fs::metadata(path).unwrap().len(),"triangles":faces.len(),
       "mean_abs_field_mm":errors.iter().sum::<f64>()/errors.len()as f64,"max_abs_field_mm":errors.last(),
       "p95_abs_field_mm":errors[errors.len()*95/100]});
    if prism {
        let mut gap = 0.;
        for i in 0..8 {
            let t = i as f64 * h * 2.;
            for z in [-0.42, 0.42] {
                let p = V::new(t.cos() * 0.66, t.sin() * 0.66, z);
                gap += pts
                    .iter()
                    .map(|q| p.distance(*q))
                    .fold(f64::INFINITY, f64::min);
            }
        }
        out["mean_corner_to_vertex_mm"] = json!(1000. * gap / 16.);
    }
    out
}

fn summarize(samples: &[Value]) -> Value {
    let median = |key: &str| {
        let mut v: Vec<_> = samples.iter().filter_map(|x| x[key].as_f64()).collect();
        v.sort_by(f64::total_cmp);
        v.get(v.len() / 2).copied()
    };
    json!({"median_ms":median("ms"),"median_peak_mib":median("peak_bytes").map(|x|x/1048576.),"runs":samples})
}

// Introduce two isolated triangular holes (one duplicate and one degenerate
// replacement) plus a reversed face in a copy of the known native layout.
fn repair_case(exe: &Path) -> Value {
    let mut data = fs::read("prism-new-1.glb").unwrap();
    let end = 20 + word(&data, 12);
    let doc: Value = serde_json::from_slice(&data[20..end]).unwrap();
    let id = doc["meshes"][0]["primitives"][0]["indices"]
        .as_u64()
        .unwrap();
    let a = &doc["accessors"][id as usize];
    assert_eq!(a["componentType"], 5125);
    let view = &doc["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
    let start = end + 8 + view["byteOffset"].as_u64().unwrap() as usize;
    let tri = |k: usize| start + 12 * k;
    data.copy_within(tri(7)..tri(8), tri(308));
    data.copy_within(tri(9000)..tri(9000) + 4, tri(9000) + 4);
    for i in 0..4 {
        data.swap(tri(14000) + i, tri(14000) + 4 + i);
    }
    fs::write("damaged.glb", data).unwrap();
    let mut record = call(
        exe,
        &["mesh", "damaged.glb", "restored", "--fill", "3"],
        "repair",
    );
    let v: Value = serde_json::from_slice(&fs::read("restored/report.json").unwrap()).unwrap();
    assert_eq!(v["repaired"]["boundary_edges"], 0);
    assert_eq!(v["repaired"]["nonmanifold_edges"], 0);
    assert_eq!(v["repaired"]["inconsistent_edges"], 0);
    assert_eq!(v["repaired"]["triangles"], v["before"]["triangles"]);
    record["report"] = v;
    record
}
fn long_part(exe: &[std::path::PathBuf; 2]) -> Value {
    let rod = json!({"name":"rod","kind":"organic","material":"Marble",
        "params":{"sections":[[0,0,0,0.07,0.07],[1.02,1.02,1.02,0.07,0.07],[2.04,2.04,2.04,0.07,0.07],[3.06,3.06,3.06,0.07,0.07]],"axis":"path","steps":24,"segments":24}});
    let cap = oval("cap", [3.06; 3], 0.12);
    let cfg = json!({"metres_per_unit":1,"parts":[rod,cap],"fusion":{"parts":["rod","cap"],"cell_m":0.01,"radius_m":0.01}});
    write("rod.json", &cfg);
    let old = Command::new(&exe[0])
        .args(["model", "rod.json", "rod-old.glb", "--json"])
        .output()
        .unwrap();
    let old_result: Value = serde_json::from_slice(&old.stdout).unwrap();
    let mut row = call(&exe[1], &["model", "rod.json", "rod.glb"], "rod-new");
    row["old"] = old_result;
    row["topology"] = geometry("rod.glb").0;
    row
}
fn render(exe: &Path) {
    for tag in [
        "prism-old-1",
        "prism-new-1",
        "prism-adaptive-1",
        "mesh-new-1/lod-1",
        "mesh-new-1/lod-2",
        "blend-new-1",
        "rod",
    ] {
        call(
            exe,
            &[
                "preview",
                &format!("{tag}.glb"),
                &format!("{tag}.png"),
                "--samples",
                "3",
                "--width",
                "720",
                "--height",
                "580",
            ],
            &format!("{tag}-preview"),
        );
    }
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let exe = [&args[1], &args[2]].map(|s| fs::canonicalize(s).unwrap());
    let count = args.get(4).map_or(3, |s| s.parse::<usize>().unwrap());
    assert!(count >= 1 && count % 2 == 1);
    fs::create_dir(&args[3]).unwrap();
    std::env::set_current_dir(&args[3]).unwrap();
    let mut report = json!({"warmups":1,"repeats":count,"threads":std::thread::available_parallelism().unwrap().get()});
    let fit = fit_plan();
    for name in ["blend", "prism", "fit", "mesh"] {
        let is_fit = name == "fit";
        let is_mesh = name == "mesh";
        let mut spec = if is_fit {
            fit.clone()
        } else {
            fusion(name == "prism")
        };
        let mut variants = vec!["old", "new"];
        if !is_mesh {
            write(&format!("{name}-old-input.json"), &spec);
            if is_fit {
                spec["pyramid"] = json!([4, 2, 1]);
            }
            if name == "prism" {
                spec["fusion"]["surface"] = json!("feature");
                spec["fusion"]["backend"] = json!("sparse");
                let mut adaptive = spec.clone();
                adaptive["fusion"]["surface"] = json!("adaptive");
                write("prism-adaptive-input.json", &adaptive);
                variants.push("adaptive");
            }
            write(&format!("{name}-new-input.json"), &spec);
        } else {
            variants = vec!["new"];
        }
        let mut samples = vec![Vec::new(); variants.len()];
        for trial in 0..=count {
            for step in 0..variants.len() {
                let i = (step + trial) % variants.len();
                let variant = variants[i];
                let tag = format!("{name}-{variant}-{trial}");
                let plan = format!("{name}-{variant}-input.json");
                let bin = &exe[(variant != "old") as usize];
                let record = if is_mesh {
                    call(
                        bin,
                        &["mesh", "prism-new-1.glb", &tag, "--lod", "0.5,0.25"],
                        &tag,
                    )
                } else if is_fit {
                    call(bin, &["fit", &plan, &tag], &tag)
                } else {
                    call(bin, &["model", &plan, &format!("{tag}.glb")], &tag)
                };
                if trial > 0 {
                    samples[i].push(record);
                }
            }
        }
        for (label, runs) in variants.iter().zip(samples) {
            let mut row = summarize(&runs);
            let tag = format!("{name}-{label}-1");
            println!(
                "{name} {label} {} ms {} MiB",
                row["median_ms"], row["median_peak_mib"]
            );
            if is_fit || is_mesh {
                let data: Value =
                    serde_json::from_slice(&fs::read(format!("{tag}/report.json")).unwrap())
                        .unwrap();
                if is_fit {
                    for k in [
                        "training",
                        "holdout",
                        "optimization",
                        "trials",
                        "moves",
                        "checks_passed",
                    ] {
                        row[k] = data[k].clone();
                    }
                } else {
                    row["mesh"] = data;
                    for file in ["repaired", "lod-1", "lod-2"] {
                        let glb = format!("{tag}/{file}.glb");
                        row[file] = quality(&glb, true);
                        row[file]["topology"] = match file {
                            "repaired" => row["mesh"]["repaired"].clone(),
                            "lod-1" => row["mesh"]["lods"][0].clone(),
                            _ => row["mesh"]["lods"][1].clone(),
                        };
                        call(&exe[1], &["inspect", &glb], &format!("inspect-{file}"));
                    }
                }
            } else {
                row["quality"] = quality(&format!("{tag}.glb"), name == "prism");
            }
            report[name][label] = row;
            write("results.json", &report);
        }
    }

    report["repair"] = repair_case(&exe[1]);
    report["capacity"] = long_part(&exe);
    write("results.json", &report);
    render(&exe[1]);
}
