//! profile_bench BEFORE_EXE AFTER_EXE LIST.json NEW_OUTPUT_DIR [rounds=5]
//! Optional sixth argument after rounds: threads | overlap | load | control EXE.
//! control compares both B2 and C2 off/full, plus C2 without compiled hooks.
//! Retain one pair of full renders, archive all metrics and SHA-256 digests.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::Command, time::Instant};
fn read(p: &Path) -> Value {
    serde_json::from_slice(&fs::read(p).unwrap()).unwrap()
}
fn save(p: &Path, v: &impl AsRef<[Value]>) {
    use std::io::Write;
    let mut f = fs::File::create(p).unwrap();
    f.write_all(&serde_json::to_vec(v.as_ref()).unwrap())
        .unwrap();
    f.sync_all().unwrap();
}
fn main() {
    let a = std::env::args().collect::<Vec<_>>();
    let list = Path::new(&a[3]).canonicalize().unwrap();
    let root = Path::new(&a[4]);
    fs::create_dir(root).unwrap();
    let root = root.canonicalize().unwrap();
    let mut labels = read(&list);
    for path in labels["projects"].as_array_mut().unwrap() {
        *path = json!(list
            .parent()
            .unwrap()
            .join(path.as_str().unwrap())
            .canonicalize()
            .unwrap());
    }
    fs::write(root.join("list.json"), labels.to_string()).unwrap();
    let mut frames = Vec::new();
    let mut summary = Vec::new();
    let mut reference = Vec::new();
    let scenario = a.get(6).map(String::as_str).unwrap_or("profile");
    let modes = match scenario {
        "threads" => ["4", "6", "8", "12", "16"],
        "control" => ["before", "before-full", "off", "full", "stripped"],
        "profile" => ["before", "off", "gpu", "memory", "full"],
        "load" | "overlap" => ["before", "off", "before-full", "full", "stripped"],
        _ => panic!("Expected threads, load, overlap or control"),
    };
    let active = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let mut load = Vec::new();
    if scenario == "load" {
        for i in 1..=2 {
            let active = active.clone();
            load.push(std::thread::spawn(move || {
                let mut x = i as f64;
                while active.load(std::sync::atomic::Ordering::Relaxed) {
                    for _ in 0..4096 {
                        x = std::hint::black_box((x + 0.3).sqrt());
                    }
                }
            }));
        }
    }
    let rounds = a.get(5).map_or(5, |n| n.parse::<usize>().unwrap());
    for round in 0..rounds {
        // Latin square balances position, incl. device wake-up and warm caches.
        for slot in [0, 1, 4, 2, 3] {
            let shift = if scenario != "profile" && round % 10 >= 5 {
                (5 - slot) % 5
            } else {
                slot
            };
            let run = modes[(shift + round) % 5];
            let dir = root.join(format!("{run}-{round}"));
            assert!(!dir.exists());
            let mut cmd = Command::new(match run {
                "before" | "before-full" => &a[1],
                "stripped" => &a[7],
                _ => &a[2],
            });
            cmd.arg("batch").arg(&list).arg(&dir).arg("--json");
            if scenario == "overlap" {
                cmd.arg("--overlap");
            }
            if scenario == "threads" {
                cmd.args(["--threads", run]);
            }
            let mode = match run {
                "full" | "before-full" => "full",
                "gpu" | "memory" => run,
                _ if scenario == "threads" => "full",
                _ => "off",
            };
            if mode != "off" {
                cmd.args(["--profile", mode]);
            }
            let start = Instant::now();
            let output = cmd.output().unwrap();
            let wall = start.elapsed().as_secs_f64();
            assert!(output.status.success(), "{output:?}");
            let mut hashes = Vec::new();
            let mut resets = Vec::new();
            for (project, p) in read(&dir.join("manifest.json"))["projects"]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
            {
                let sub = dir.join(format!("{project:03}"));
                if matches!(mode, "full" | "memory") {
                    let reset = read(&sub.join("profile-reset.json"));
                    assert_eq!(reset["live"], 0);
                    resets.push(reset);
                }
                for frame in 0..p["frames"].as_u64().unwrap() {
                    let base = sub.join(format!("frames/{frame:06}"));
                    let m = read(&base.with_extension("json"));
                    let hash = format!(
                        "{:x}",
                        Sha256::digest(fs::read(base.with_extension("png")).unwrap())
                    );
                    if mode == "off" {
                        assert!(m.get("profile").is_none());
                    } else {
                        assert_eq!(m["profile"]["mode"], mode);
                    }
                    if matches!(mode, "gpu" | "full") {
                        assert_eq!(m["profile"]["gpu"]["lost"], 0);
                        if m["retone"] == false {
                            assert!(m["profile"]["gpu"]["sum_s"].is_number());
                        }
                    }
                    hashes.push(hash.clone());
                    frames.push(json!({"run":run,"round":round,"project":project,"frame":frame,"sha256":hash,"metrics":m}));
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
            println!("{round} {run} {wall:.3}s {same}/{}", hashes.len());
            summary.push(json!({"run":run,"round":round,"wall_s":wall,"frames":hashes.len(),"identical":same,"resets":resets}));
            save(&root.join("frames.json"), &frames);
            save(&root.join("summary.json"), &summary);
            assert_eq!(same, reference.len());
            assert_eq!(same, hashes.len());
            if !matches!(scenario, "profile" | "control")
                || round != 0
                || !matches!(run, "before" | "full")
            {
                assert_eq!(dir.canonicalize().unwrap().parent(), Some(root.as_path()));
                fs::remove_dir_all(dir).unwrap();
            }
        }
    }
    active.store(false, std::sync::atomic::Ordering::Relaxed);
    for thread in load {
        thread.join().unwrap();
    }
}
