//! Task discovery is shared by the local CLI and the read-only MCP guide.
//! Compact receipts are a presentation layer. They never change engine inputs,
//! the complete on-disk reports, or acceptance decisions.
use super::*;
use std::sync::OnceLock;

fn tasks() -> &'static serde_json::Map<String, Value> {
    static TASKS: OnceLock<serde_json::Map<String, Value>> = OnceLock::new();
    TASKS.get_or_init(|| serde_json::from_str(include_str!("guide.json")).expect("embedded guide"))
}

pub(super) fn guide(topic: Option<&str>) -> Result<Value> {
    let Some(name) = topic else {
        let index: serde_json::Map<_, _> = tasks()
            .iter()
            .map(|(k, v)| (k.clone(), v["goal"].clone()))
            .collect();
        return Ok(json!({"tasks":index, "query":["guide","TASK","--json"],
            "note":"任务名用于查询。执行时用 argv 里的命令，替换示例路径并使用新输出。external 指需另行准备的工具。"}));
    };
    let mut card = tasks()
        .get(name)
        .cloned()
        .ok_or("Unknown task. List tasks with guide --json.")?;
    // A topic can be a recipe for a command (e.g. human → model).
    // Never present a stand-alone companion as a native command.
    if card.get("external").is_some() {
        return Ok(card);
    }
    let command = card["argv"][0]
        .as_str()
        .ok_or("Missing task command")?
        .to_owned();
    let gpu = GPU_TASKS.contains(&command.as_str());
    if CHECK_TASKS.contains(&command.as_str()) {
        card["preflight_flag"] = json!("--check");
    }
    card["device"] = json!(if gpu { "Vulkan RT" } else { "CPU" });
    if command == name {
        let related: Vec<_> = tasks()
            .iter()
            .filter(|(id, t)| id.as_str() != name && t["argv"][0] == name)
            .map(|(id, _)| id)
            .collect();
        if !related.is_empty() {
            card["related"] = json!(related);
        }
    }
    let usage = USAGE
        .lines()
        .filter(|line| {
            line.starts_with("  ") && line.split_whitespace().next() == Some(command.as_str())
        })
        .map(str::trim)
        .collect::<Vec<_>>()
        .join("\n");
    if !usage.is_empty() {
        card["usage"] = json!(usage);
    }
    Ok(card)
}

fn select(value: &Value, keys: &[&str]) -> Value {
    let mut out = json!({});
    for &key in keys {
        if let Some(v) = value.get(key) {
            out[key] = v.clone();
        }
    }
    out
}
fn file(dir: &Value, leaf: &str) -> Value {
    json!(dir.as_str().map(|d| Path::new(d).join(leaf)))
}

fn assembly(graph: &Value) -> Value {
    let mut out = select(
        graph,
        &[
            "crossing_pairs",
            "skipped_degenerate",
            "tolerance_m",
            "review_required",
        ],
    );
    let groups = graph["ungrounded_components"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let below = graph["below_ground"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    out["ungrounded_count"] = json!(groups.len());
    out["below_ground_count"] = json!(below.len());
    if !groups.is_empty() {
        out["ungrounded_examples"] = json!(groups
            .iter()
            .take(3)
            .map(|group| group
                .as_array()
                .into_iter()
                .flatten()
                .take(4)
                .collect::<Vec<_>>())
            .collect::<Vec<_>>());
    }
    if !below.is_empty() {
        out["below_ground_examples"] = json!(below.iter().take(4).collect::<Vec<_>>());
    }
    if graph["crossing_pairs"].as_u64().unwrap_or(0) > 0 {
        out["crossing_examples"] = json!(graph["pairs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|p| p["relation"] == "crossing")
            .take(4)
            .collect::<Vec<_>>());
    }
    out
}

fn diagnosis(value: &Value) -> Value {
    let mut v = select(
        value,
        &[
            "source",
            "unit",
            "threshold_s",
            "baseline_source",
            "matching_recorded_hashes",
        ],
    );
    let current = &value["current"];
    v["current"] = select(
        current,
        &[
            "frames",
            "rounds",
            "scene_reuses",
            "unscored",
            "wall",
            "resident",
            "first",
        ],
    );
    v["current"]["long_frame_count"] = json!(current["long_frames"].as_array().map(Vec::len));
    if current["profile"].is_object() {
        v["current"]["profile"] = select(
            &current["profile"],
            &[
                "frames",
                "unavailable",
                "lost",
                "local_peak_bytes",
                "workspace_peak_bytes",
                "span",
            ],
        );
    }
    if current["slowest"].is_object() {
        v["current"]["slowest"] = select(
            &current["slowest"],
            &[
                "project",
                "round",
                "frame",
                "elapsed_s",
                "largest_stage",
                "largest_increase",
                "advice",
            ],
        );
    }
    if let Some(changes) = value.get("changes") {
        v["changes"] = select(changes, &["wall", "resident", "first"]);
    }
    v
}

pub(super) fn summary(action: &str, args: &[String], value: &Value) -> Value {
    let directory = &value["directory"];
    // A blocked job has an inspection, not a render manifest. Never invent a
    // path for an output that wasn't written, or inline every scene node.
    let mut out = match action {
        _ if matches!(action, "film" | "batch") && value.get("inspection").is_some() => {
            let mut v = select(value, &["clip", "project_index", "project", "report"]);
            v["inspection"] = summary(action, &[], &value["inspection"]);
            v
        }
        _ if action != "inspect" && value.get("reader").is_some() => summary("inspect", &[], value),
        _ if action != "rig" && value.get("sole_check").is_some() => summary("rig", &[], value),
        _ if value["checked_only"] == true && value.get("scope").is_some() => select(
            value,
            &[
                "scope",
                "frames",
                "timeline_frames",
                "triangles",
                "mode",
                "mixed_rasters",
                "width",
                "height",
                "spp",
                "shaded_passes",
                "pixel_samples",
                "project_count",
                "format",
                "area_km2",
                "counts",
                "levels",
                "chunks",
                "road_profile",
                "cache_hit",
            ],
        ),
        "doctor" => {
            let mut v = select(
                value,
                &["engine", "executable", "gpu_tested", "mcp", "check"],
            );
            v["guide_argv"] = json!(["guide", "--json"]);
            v
        }
        "model" | "edit" if value["path"].is_string() => {
            let mut v = select(value, &["path", "bytes", "triangles", "bounds", "revision"]);
            if value["fusion"].is_object() {
                v["fusion"] = select(&value["fusion"], &["cell_m", "sampling"]);
            }
            v["inspect_argv"] = json!(["inspect", value["path"], "--brief"]);
            v
        }
        "inspect" => {
            let mut v = select(value, &["triangles", "metres_per_unit"]);
            v["size_m"] = value["bounds"]["size_m"].clone();
            v["objects"] = value["summary"]["scene_objects"].clone();
            v["counts"] = value["summary"]["counts"].clone();
            if let Some(graph) = value.get("assembly") {
                v["assembly"] = assembly(graph);
            }
            let failures: Vec<_> = value["rules"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|r| r["state"] != "match")
                .collect();
            if !failures.is_empty() {
                v["issues"] = json!(failures
                    .iter()
                    .take(4)
                    .map(|r| select(r, &["id", "state", "error", "actual_m", "expected_m"]))
                    .collect::<Vec<_>>());
                v["issues_total"] = json!(failures.len());
            }
            if let Ok(opt) = Options::parse(action, args) {
                if let Some(path) = opt.paths.get(2) {
                    v["report"] = json!(path);
                }
            }
            v
        }
        "city" => {
            let mut v = select(value, &["glb", "png", "model_s", "render_s", "reused"]);
            v["model"] = select(&value["model"], &["bytes", "triangles", "area_km2"]);
            if let Some(exr) = value["render"].get("exr") {
                v["exr"] = exr.clone();
                if let Some(path) = exr["path"].as_str() {
                    v["exr"]["path"] = file(&value["render"]["directory"], path);
                }
            }
            if let Some(dir) = value["glb"].as_str().and_then(|p| Path::new(p).parent()) {
                v["report"] = json!(dir.join("city.json"));
            }
            v
        }
        "geo" => select(
            value,
            &[
                "format",
                "path",
                "triangles",
                "bytes",
                "area_km2",
                "chunks",
                "reused",
            ],
        ),
        "bake" | "project" => {
            let mut v = select(
                value,
                &[
                    "output",
                    "bytes",
                    "triangles",
                    "output_triangles",
                    "size",
                    "crease_edges",
                ],
            );
            v["report"] = file(&value["output"], "report.json");
            if action == "bake" {
                v["glb"] = file(&value["output"], "model.glb");
                if let Some(cache) = value.get("surface_cache") {
                    v["layout_reused"] = cache["layout_reused"].clone();
                    v["reused_slots"] = json!(cache["reused"].as_array().map(Vec::len));
                }
            }
            v
        }
        "mesh" | "batch" => {
            let mut v = select(value, &["primitives", "prepare_s", "worker_s"]);
            if let Ok(opt) = Options::parse(action, args) {
                if let Some(dir) = opt.paths.last() {
                    let root = Path::new(dir);
                    if action == "mesh" {
                        v["glb"] = json!(root.join("repaired.glb"));
                        v["report"] = json!(root.join("report.json"));
                        v["lods"] = json!(value["lods"].as_array().map(Vec::len));
                    } else {
                        v["report"] = json!(root.join("manifest.json"));
                        v["projects"] = json!(value["projects"].as_array().map(Vec::len));
                    }
                }
            }
            v
        }
        "trace" | "studio" | "animate" | "film" if directory.is_string() => {
            let mut v = select(
                value,
                &[
                    "directory",
                    "frames",
                    "rendered_frames",
                    "width",
                    "height",
                    "spp",
                    "study",
                    "mode",
                    "fps",
                    "first_png",
                    "mp4",
                    "exr",
                    "picture_locked",
                ],
            );
            v["report"] = file(directory, "manifest.json");
            if let Some(views) = value["views"].as_array() {
                v["view_count"] = json!(views.len());
            }
            if let Some(bake) = value.get("bake") {
                v["bake"] = select(bake, &["output", "bytes", "output_triangles", "elapsed_s"]);
            }
            if let Some(checked) = value["rig"].get("sole_check") {
                v["sole_check"] = checked.clone();
            }
            if let Some(first) = value["comparisons"].get(0) {
                v["first_comparison"] = first.clone();
            }
            v
        }
        "fit" => select(
            value,
            &[
                "model",
                "recipe",
                "report",
                "checks_passed",
                "failures",
                "stop",
            ],
        ),
        "diagnose" if value["current"].is_object() => diagnosis(value),
        "gait" => select(
            value,
            &[
                "path",
                "frames",
                "fps",
                "bones",
                "step_m",
                "cadence_spm",
                "speed_mps",
                "contact_checked",
                "max_slip_m",
                "max_penetration_m",
                "max_planted_gap_m",
                "max_leg_length_error_m",
            ],
        ),
        "rig" if value.get("bound_nodes").is_some() => {
            let mut v = select(
                value,
                &[
                    "directory",
                    "frames",
                    "fps",
                    "sample_frame",
                    "bound_nodes",
                    "sole_check",
                    "inspection",
                ],
            );
            if let Some(bones) = value["bones"].as_array() {
                v["bone_count"] = json!(bones.len());
            }
            if directory.is_string() {
                v["rigged"] = file(directory, "Rig.glb");
                v["pose"] = file(directory, "Pose.glb");
                v["report"] = file(directory, "rig-report.json");
            }
            v
        }
        _ => return value.clone(),
    };
    for key in [
        "checked_only",
        "geometry_passed",
        "review_required",
        "delivery_allowed",
        "elapsed_s",
    ] {
        if let Some(v) = value.get(key) {
            out[key] = v.clone();
        }
    }
    out
}

pub(super) fn receipt(action: &str, args: &[String], result: &Result<Value>, code: i32) -> Value {
    let mut reply = json!({"schema":1,"command":action,"version":VERSION,"ok":code==0,
        "exit_code":code,"result":result.as_ref().ok().map(|v|summary(action,args,v)),
        "error":result.as_ref().err()});
    if code != 0 {
        let mut topic = action;
        if let Ok(v) = result {
            let report = v.get("inspection").unwrap_or(v);
            if v["sole_check"]["passed"] == false || report["sole_check"]["passed"] == false {
                topic = "rig";
            } else if report["assembly"]["review_required"] == true {
                topic = "assembly";
            } else if report["geometry_passed"] == false {
                topic = "inspect";
            }
        }
        let guide = if tasks().contains_key(topic) {
            json!(["guide", topic, "--json"])
        } else {
            json!(["guide", "--json"])
        };
        let error = result.as_ref().err().map(String::as_str).unwrap_or("");
        let io_kind = error
            .rsplit_once("(os error ")
            .and_then(|(_, s)| s.strip_suffix(')'))
            .and_then(|s| s.parse::<i32>().ok())
            .map(|e| io::Error::from_raw_os_error(e).kind());
        let remedy = if code == 2 {
            "review_result"
        } else if io_kind == Some(io::ErrorKind::AlreadyExists)
            || error.starts_with("Output already exists:")
        {
            "use_new_output"
        } else if error.starts_with("Missing output directory:") {
            "check_output_path"
        } else if io_kind == Some(io::ErrorKind::StorageFull) {
            "check_free_space"
        } else if io_kind == Some(io::ErrorKind::PermissionDenied) {
            "check_permissions"
        } else if io_kind == Some(io::ErrorKind::NotFound) {
            "check_input_paths"
        } else if error.starts_with("Unknown option")
            || error.starts_with("Check arguments")
            || error.starts_with("Missing value for")
        {
            "check_arguments"
        } else if io_kind.is_some() {
            "check_io"
        } else {
            "check_input"
        };
        reply["hint"] = json!({"action":remedy,"guide_argv":guide});
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cards_use_recognized_actions_and_flags() {
        let index = guide(None).unwrap();
        for action in USAGE
            .lines()
            .filter(|line| line.starts_with("  ") && !line.starts_with("   "))
            .filter_map(|line| line.split_whitespace().next())
            .filter(|action| !matches!(*action, "guide" | "mcp"))
        {
            assert_eq!(
                guide(Some(action)).unwrap()["argv"][0],
                action,
                "Missing native guide: {action}"
            );
        }
        for topic in tasks().keys() {
            let card = guide(Some(topic)).unwrap();
            assert!(index["tasks"][topic].is_string());
            if let Some(tool) = card.get("external") {
                assert!(tool["program"].is_string() && tool["requires"].is_string());
                assert!(card.get("argv").is_none());
                continue;
            }
            assert!(card["usage"].is_string(), "{topic}");
            let base = guide(card["argv"][0].as_str()).unwrap();
            assert_eq!(base["device"], card["device"]);
            if card["argv"][0] != topic.as_str() {
                assert!(base["related"].as_array().unwrap().contains(&json!(topic)));
            }
            for (k, v) in card.as_object().unwrap() {
                if !k.ends_with("argv") {
                    continue;
                }
                let argv: Vec<String> = serde_json::from_value(v.clone()).unwrap();
                assert!(tasks().contains_key(&argv[0]));
                let args = argv[1..]
                    .iter()
                    .filter(|s| *s != "--brief")
                    .cloned()
                    .collect::<Vec<_>>();
                Options::parse(&argv[0], &args).unwrap();
            }
        }
        assert!(guide(Some("../file.json")).is_err());
    }
    #[test]
    fn specialized_recipes_generate_real_meshes() {
        for name in ["human", "tree", "fusion"] {
            let recipe = guide(Some(name)).unwrap();
            let bytes = geometry::model(&recipe["input"]).unwrap();
            let metrics = geometry::inspect(&bytes, None).unwrap();
            assert!(metrics["triangles"].as_u64().unwrap() > 0, "{name}");
        }
    }
    #[test]
    fn compact_diagnostics_keep_memory_and_outliers() {
        let short = diagnosis(&json!({"current":{
            "frames":12,"long_frames":[{"frame":10}],
            "profile":{"frames":12,"local_peak_bytes":128,"curve_bytes":[1,2,3]},
            "slowest":{"frame":10,"largest_increase":{"key":"denoise_s"}}
        }}));
        assert_eq!(short["current"]["long_frame_count"], 1);
        assert_eq!(short["current"]["profile"]["local_peak_bytes"], 128);
        assert!(short["current"]["profile"].get("curve_bytes").is_none());
        assert_eq!(
            short["current"]["slowest"]["largest_increase"]["key"],
            "denoise_s"
        );
    }
    #[test]
    fn assembly_review_names_unsupported_parts_without_listing_every_pair() {
        let plan = guide(Some("assembly")).unwrap();
        let mut model = guide(Some("model")).unwrap()["input"].clone();
        model["parts"][0]["origin"] = json!([0, 0, 1]);
        let mesh = geometry::model(&model).unwrap();
        let full = geometry::inspect(&mesh, Some(&plan["input"]));
        let short = receipt("inspect", &[], &full, 2);
        assert_eq!(short["result"]["review_required"], true);
        assert_eq!(
            short["result"]["assembly"]["ungrounded_examples"][0][0],
            "Base"
        );
        assert!(short["result"]["geometry_passed"].is_null());
        let mut blocked = full.unwrap();
        blocked["checked_only"] = json!(true);
        let preflight = receipt("studio", &[], &Ok(blocked.clone()), 2);
        assert_eq!(preflight["result"]["assembly"], short["result"]["assembly"]);
        assert_eq!(preflight["result"]["checked_only"], true);
        assert_eq!(preflight["hint"]["guide_argv"][1], "assembly");
        assert!(preflight["result"].get("nodes").is_none());
        let batch = summary(
            "batch",
            &[],
            &json!({"project_index":2,"inspection":blocked,"review_required":true}),
        );
        assert_eq!(batch["project_index"], 2);
        assert_eq!(batch["inspection"]["assembly"], short["result"]["assembly"]);
        assert!(batch.get("report").is_none());
    }
    #[test]
    fn guide_model_and_inspection_preserve_failures() {
        let model = geometry::model(&guide(Some("model")).unwrap()["input"]).unwrap();
        let mut rules = guide(Some("inspect")).unwrap()["rules"].clone();
        assert_eq!(
            geometry::inspect(&model, Some(&rules)).unwrap()["geometry_passed"],
            true
        );
        rules["rules"][0]["xyz_m"][0] = json!(3.);
        let result = geometry::inspect(&model, Some(&rules));
        let brief = receipt("inspect", &[], &result, 2);
        assert_eq!(brief["ok"], false);
        assert_eq!(brief["result"]["geometry_passed"], false);
        assert_eq!(brief["result"]["delivery_allowed"], false);
        assert_eq!(brief["result"]["issues"][0]["id"], "size");
        assert_eq!(brief["result"]["issues"][0]["expected_m"][0], 3.);
        assert_eq!(brief["result"]["issues"][0]["actual_m"][0], 0.4);
        assert_eq!(brief["hint"]["action"], "review_result");
        assert!(brief["result"].get("nodes").is_none());
        assert!(result.unwrap()["nodes"].is_array());
        let err = receipt("city", &[], &Err("Missing value for --look".into()), 1);
        assert_eq!(
            err["hint"]["guide_argv"],
            json!(["guide", "city", "--json"])
        );
    }
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    #[test]
    fn storage_errors_are_not_plan_errors() {
        let full = io::Error::from_raw_os_error(if cfg!(windows) { 112 } else { 28 });
        let reply = receipt("city", &[], &Err(format!("output: {full}")), 1);
        assert_eq!(reply["hint"]["action"], "check_free_space");
    }
}
