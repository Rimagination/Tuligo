//! One isolated Vulkan worker for an ordered set of static studio projects.
use super::*;

fn projects(list: &Value) -> Result<Vec<&str>> {
    if list.as_object().is_none_or(|m| m.len() != 1) {
        return Err("Expected only a projects array".into());
    }
    let entries = list["projects"]
        .as_array()
        .filter(|v| (1..=crate::settings::MAX_PROJECTS).contains(&v.len()))
        .ok_or("Expected 1..64 studio projects")?;
    entries
        .iter()
        .map(|v| {
            v.as_str()
                .filter(|p| !p.is_empty() && *p != "-")
                .ok_or_else(|| "Expected project filenames".to_string())
        })
        .collect()
}

pub(in crate::native) fn run(opt: &Options) -> Result<Value> {
    let start = Instant::now();
    let list = load(&opt.paths[0])?;
    let files = projects(&list)?;
    let base = origin(&opt.paths[0])?;
    let mut cmd = worker(opt)?;
    let root = PathBuf::from(&opt.paths[1]);
    let root = if opt.has("check") {
        root
    } else {
        fs::create_dir(&root)
            .map_err(|e| format!("Use a new output directory {}: {e}", root.display()))?;
        root.canonicalize().map_err(error)?
    };
    let mut staged = Vec::new();
    let mut tasks = Vec::new();
    for (i, file) in files.iter().enumerate() {
        let input = base.join(file);
        let job = parse(&fs::read(&input).map_err(|e| format!("{file}: {e}"))?)?;
        if ["video", "grade", "rig", "beats"]
            .iter()
            .any(|k| job.get(k).is_some())
        {
            return Err(format!(
                "{file}: batch supports static studio projects and views only"
            ));
        }
        let dir = root.join(format!("{i:03}"));
        let options = Options {
            paths: vec![input.display().to_string(), dir.display().to_string()],
            flags: opt.flags.clone(),
        };
        let result = execute_inner(
            job,
            input.parent().ok_or("Missing project directory")?,
            &options,
            &[],
            true,
            None,
        )
        .map_err(|e| format!("Project {i} ({file}): {e}"))?;
        if needs_review(&result) {
            return Ok(
                json!({"project_index":i,"project":file,"geometry_passed":result["geometry_passed"],
                "review_required":result["review_required"],"delivery_allowed":false,"inspection":result}),
            );
        }
        if opt.has("check") {
            staged.push((dir, result));
            continue;
        }
        let task: [u32; 3] =
            serde_json::from_value(json!([result["width"], result["spp"], result["frames"]]))
                .map_err(error)?;
        tasks.push(task);
        staged.push((dir, result));
    }
    if opt.has("check") {
        let total = |key: &str| {
            staged
                .iter()
                .map(|(_, v)| v[key].as_u64().unwrap())
                .sum::<u64>()
        };
        return Ok(
            json!({"scope":"batch","project_count":files.len(),"frames":total("frames"),
            "pixel_samples":total("pixel_samples"),
            "projects":files.iter().zip(&staged).map(|(file,(_,check))|
                json!({"project":file,"plan":check})).collect::<Vec<_>>()}),
        );
    }
    save_json(&root.join("batch-worker.json"), &json!(tasks))?;
    let log = root.join("waterframe.log");
    let prepared = start.elapsed().as_secs_f64();
    if opt.has("overlap") {
        cmd.env("TULIGO_BATCH_OVERLAP", "1");
    } else {
        cmd.env_remove("TULIGO_BATCH_OVERLAP");
    }
    let child = cmd
        .current_dir(&root)
        .args(["--sobol", "--batch-worker"])
        .env("AEC_PBR", "bindings.json")
        .stdin(Stdio::null())
        .stdout(fs::File::create_new(&log).map_err(error)?)
        .output()
        .map_err(error)?;
    let worker_s = start.elapsed().as_secs_f64() - prepared;
    if !child.status.success() {
        save(root.join("worker-error.log"), &child.stderr)?;
        return Err(format!(
            "Batch worker {}. See {}. {}",
            child.status,
            log.display(),
            String::from_utf8_lossy(&child.stderr[child.stderr.len().saturating_sub(1024)..])
        ));
    }
    let mut results = Vec::new();
    for (i, (dir, mut result)) in staged.into_iter().enumerate() {
        let w = tasks[i][0];
        let h = result["height"].as_u64().unwrap() as u32;
        let poses = result["views"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[Value::Null]);
        let mut metrics = collect_frames(&dir, poses, w, h, &log)?;
        metrics["frontend"] = result["metrics"]["frontend"].take();
        let elapsed: f64 =
            serde_json::from_slice(&fs::read(dir.join("worker-time.json")).map_err(error)?)
                .map_err(error)?;
        result["elapsed_s"] = json!(result["elapsed_s"].as_f64().unwrap() + elapsed);
        result["metrics"] = metrics;
        save_json(&dir.join("manifest.json"), &result)?;
        results.push(
            json!({"project":files[i],"directory":format!("{i:03}"),"frames":tasks[i][2],
            "worker_s":elapsed,"metrics":result["metrics"]}),
        );
    }
    let result = json!({"engine":"Waterframe","projects":results,"prepare_s":prepared,"worker_s":worker_s,
        "elapsed_s":start.elapsed().as_secs_f64(),"delivery_allowed":false});
    save_json(&root.join("manifest.json"), &result)?;
    Ok(result)
}

#[test]
fn bounded_ordered_file_list() {
    for bad in [
        json!({}),
        json!({"projects":[]}),
        json!({"projects":["-"]}),
        json!({"projects":vec!["a";65]}),
        json!({"projects":["a"],"ignored":true}),
    ] {
        assert!(projects(&bad).is_err())
    }
    assert_eq!(
        projects(&json!({"projects":["a","b","a"]})).unwrap(),
        ["a", "b", "a"]
    );
}
