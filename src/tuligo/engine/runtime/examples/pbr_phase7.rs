//! Compare standalone studio launches with a device-resident batch.
//! Usage: pbr_phase7 OLD_EXE NEW_EXE LIST.json NEW_OUTPUT_DIR [rounds]
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::Command, time::Instant};

fn read(p: &Path) -> Value {
    serde_json::from_slice(&fs::read(p).unwrap()).unwrap()
}
fn stats(values: impl Iterator<Item = f64>) -> Value {
    let mut x = values.collect::<Vec<_>>();
    x.sort_by(f64::total_cmp);
    let n = x.len();
    if n == 0 {
        return Value::Null;
    }
    json!({"n":n,"median":(x[(n-1)/2]+x[n/2])*0.5,"p95":x[(95*n).div_ceil(100)-1],"max":x[n-1]})
}
fn invoke(exe: &str, action: &str, input: &Path, dir: &Path) {
    let result = Command::new(exe)
        .arg(action)
        .arg(input)
        .arg(dir)
        .arg("--json")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{} {}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
}
fn main() {
    let args = std::env::args().collect::<Vec<_>>();
    let list = Path::new(&args[3]).canonicalize().unwrap();
    let root = Path::new(&args[4]);
    fs::create_dir(root).unwrap();
    let paths = read(&list)["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| list.parent().unwrap().join(p.as_str().unwrap()))
        .collect::<Vec<_>>();
    let mut runs = Vec::new();
    let mut frames = Vec::new();
    let mut reference = Vec::new();
    for round in 0..args.get(5).map_or(3, |s| s.parse::<usize>().unwrap()) {
        for batch in [round % 2 == 1, round % 2 == 0] {
            let kind = if batch { "batch" } else { "studio" };
            let dir = root.join(format!("{kind}-{round}"));
            let start = Instant::now();
            if batch {
                invoke(&args[2], "batch", &list, &dir);
            } else {
                fs::create_dir(&dir).unwrap();
                for (i, p) in paths.iter().enumerate() {
                    invoke(&args[1], "studio", p, &dir.join(format!("{i:03}")));
                }
            }
            let wall = start.elapsed().as_secs_f64();
            let mut hashes = Vec::new();
            let mut cpu = Vec::new();
            let mut warm = Vec::new();
            let mut first = Vec::new();
            for (i, _) in paths.iter().enumerate() {
                let sub = dir.join(format!("{i:03}"));
                let manifest = read(&sub.join("manifest.json"));
                let n = manifest["frames"].as_u64().unwrap();
                for j in 0..n {
                    let base = sub.join(format!("frames/{j:06}"));
                    let m = read(&base.with_extension("json"));
                    let hash = format!(
                        "{:x}",
                        Sha256::digest(fs::read(base.with_extension("png")).unwrap())
                    );
                    hashes.push(hash.clone());
                    let time = m["to_png_s"].as_f64().unwrap();
                    if j == 0 {
                        first.push(time);
                        if batch {
                            assert_eq!(m["edit"]["device_reused"], i > 0);
                        }
                    } else if m["retone"] == false {
                        cpu.push(m["film_and_png_s"].as_f64().unwrap());
                        warm.push(time);
                    }
                    frames.push(json!({"run":kind,"round":round,"project":i,"frame":j,"sha256":hash,"metrics":m}));
                }
            }
            if reference.is_empty() {
                reference = hashes.clone();
            }
            let same = reference
                .iter()
                .zip(&hashes)
                .filter(|(a, b)| a == b)
                .count();
            let entry = json!({"run":kind,"round":round,"wall_s":wall,"first_s":first,
                "resident_s":stats(warm.into_iter()),"cpu_png_s":stats(cpu.into_iter()),
                "identical":same,"frames":hashes.len()});
            println!("{entry}");
            runs.push(entry);
            fs::write(
                root.join("summary.json"),
                serde_json::to_vec_pretty(&runs).unwrap(),
            )
            .unwrap();
            fs::write(
                root.join("frames.json"),
                serde_json::to_vec(&frames).unwrap(),
            )
            .unwrap();
            assert_eq!(hashes.len(), reference.len());
            assert_eq!(same, reference.len(), "Image changed");
        }
    }
}
