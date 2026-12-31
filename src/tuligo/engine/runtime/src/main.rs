mod botanical;
mod deform;
mod design;
mod edit;
mod field;
mod film;
mod finish;
mod forge;
mod garden;
mod environment;
#[path = "bin/glance.rs"]
mod glance;
mod gpu;
mod integrations;
mod model;
mod native;
mod oidn;
mod patina;
mod pbr;
mod scene;
mod settings;
mod sheet;
mod skin;
mod tissue;
mod trace;
mod wake;
use std::{
    env, fs,
    io::{self, BufRead, Write},
    time::Instant,
};
fn main() {
    let start = Instant::now();
    let mut args: Vec<_> = env::args().collect();
    if let Some(code) = native::dispatch(&args[1..]) {
        std::process::exit(code);
    }
    // Only explicit lab invocations can load native code. Never read a library path from scene data.
    let oidn = if args.get(1).is_some_and(|s| s == "--study-oidn") {
        args.remove(1);
        let path = std::path::PathBuf::from(args.remove(1));
        assert!(
            path.is_absolute() && path.is_file(),
            "Expected an absolute OIDN library path"
        );
        Some(path)
    } else {
        None
    };
    let shared = if args.get(1).is_some_and(|s| s == "--oidn-shared") {
        args.remove(1);
        let path = std::path::PathBuf::from(args.remove(1));
        assert!(
            path.is_absolute() && path.is_file() && oidn.is_none(),
            "Supply an absolute trusted OIDN DLL"
        );
        Some(path)
    } else {
        None
    };
    let mut take = |flag: &str| {
        if args.get(1).is_some_and(|s| s == flag) {
            args.remove(1);
            true
        } else {
            false
        }
    };
    let scrambled = take("--sobol");
    let compute = take("--gpu-edits");
    let refit = take("--refit");
    let frames_only = take("--frames-only");
    let sheet_frames = take("--sheet-frames");
    let skin_frames = take("--skin-frames");
    assert!(!skin_frames || (frames_only && !compute));
    let player =
        skin_frames.then(|| native::rig::Player::open().expect("Invalid skeletal playback"));
    let mut pose_index = 0;
    assert!(!sheet_frames || (frames_only && !compute));
    let sheets: Vec<String> = if sheet_frames {
        serde_json::from_slice(&fs::read("sheets.json").unwrap()).unwrap()
    } else {
        Vec::new()
    };
    let moving = args.get(1).is_some_and(|s| s == "--sequence");
    if moving {
        args.remove(1);
    }
    let editing = matches!(
        args.get(1).map(String::as_str),
        Some("--edit" | "--edit-check")
    );
    let check = editing && args.remove(1) == "--edit-check";
    assert!(
        editing || !(compute || refit || frames_only),
        "These options require --edit"
    );
    assert!(!(frames_only && check), "GLB verification requires export");
    match args.get(1).map(String::as_str) {
        Some("--sheet") => {
            if let Err(message) = sheet::run() {
                eprintln!("{message}");
                std::process::exit(2);
            }
            return;
        }
        Some("--softbody") => {
            if let Err(message) = tissue::run() {
                eprintln!("{message}");
                std::process::exit(2);
            }
            return;
        }
        Some("--fuse-skin") => {
            if let Err(message) = skin::run() {
                eprintln!("{message}");
                std::process::exit(2);
            }
            return;
        }
        Some("--pipeline") => {
            if let Err(message) = integrations::compile() {
                eprintln!("{message}");
                std::process::exit(2);
            }
            return;
        }
        Some("--forge" | "--forge-gpu" | "--bake-pbr") => {
            if args.len() != 4 {
                eprintln!("Expected a recipe and an empty output directory");
                std::process::exit(2);
            }
            let result = if args[1] == "--bake-pbr" {
                forge::maps(&args[2], &args[3])
            } else {
                forge::run(&args[2], &args[3], args[1] == "--forge-gpu")
            };
            if let Err(message) = result {
                eprintln!("{message}");
                std::process::exit(2);
            }
            return;
        }
        Some("--design") => {
            if let Err(message) = design::run(&args[2], &args[3]) {
                eprintln!("{message}");
                std::process::exit(2);
            }
            return;
        }
        Some("--assemble") => {
            model::generate();
            return;
        }
        Some("--post-fields") => {
            println!("{}", serde_json::to_string(film::KEYS).unwrap());
            return;
        }
        _ => {}
    }
    let w = args
        .get(1)
        .map(|s| s.parse::<u32>().unwrap())
        .unwrap_or(3840);
    let h = ((w as f64)
        * settings::shot()["height_ratio"]
            .as_f64()
            .unwrap_or(9. / 16.))
    .round() as u32;
    let spp = args.get(2).map(|s| s.parse::<u32>().unwrap()).unwrap_or(96);
    let name = args.get(3).map(|s| s.as_str()).unwrap_or("cache/render");
    let session = args.get(4).map(String::as_str) == Some("--session");
    assert!(
        oidn.is_none() || !session,
        "Use one still for an OIDN study"
    );
    assert!(w > 0 && h > 0 && spp > 0);
    let budget = env::var("TULIGO_LINEAR_MIB")
        .unwrap_or_else(|_| "320".to_owned())
        .parse::<u64>()
        .unwrap();
    let retain = session && env::var_os("GUIDES").is_none();
    let mut previous_format = [w, h, spp];
    let mut target_mark = None;
    let mut linear: Option<film::Linear> = None;
    let mut sampling = serde_json::Value::Null;
    let mut state: Option<(gpu::Gpu, scene::Scene)> = None;
    let mut source: Option<edit::Source> = None;
    let mut previous_camera = serde_json::Value::Null;
    let mut frame = |start: Instant, name: &str| -> bool {
        let stamp = || start.elapsed().as_secs_f64();
        fs::create_dir_all("cache/parts").unwrap();
        if state.is_none()
            && env::var_os("PREVIEW").is_none()
            && settings::shot()["engineering"].is_object()
        {
            model::generate();
        }
        let mut dirty = Vec::new();
        let mut metrics = serde_json::json!({});
        let camera_changed = if moving {
            let pose: serde_json::Value =
                serde_json::from_slice(&fs::read(format!("{name}-view.json")).unwrap()).unwrap();
            let changed = previous_camera != pose;
            previous_camera = pose;
            metrics["camera_changed"] = changed.into();
            metrics["resident"] = state.is_some().into();
            changed
        } else {
            false
        };
        let [w, h, spp] = previous_camera.get("_raster").map_or([w, h, spp], |v| {
            let [width, height, samples]: [u32; 3] =
                serde_json::from_value(v.clone()).expect("Invalid still size");
            assert!(
                !editing
                    && (64..=8192).contains(&width)
                    && (64..=8192).contains(&height)
                    && width * height <= 40_000_000
                    && (1..=4096).contains(&samples)
            );
            [width, height, samples]
        });
        let resized = previous_format != [w, h, spp];
        previous_format = [w, h, spp];
        let keep = retain && film::fits(w, h, budget);
        let glb = std::path::PathBuf::from(format!("{name}.glb"));
        if editing {
            let src = source.get_or_insert_with(|| edit::Source::open("Plant.glb".as_ref(), check));
            let edits =
                serde_json::from_slice(&fs::read(format!("{name}-nodes.json")).unwrap()).unwrap();
            let before = stamp();
            dirty = src.apply(&edits);
            if let Some(take) = &player {
                src.pose(take, pose_index, &mut dirty);
                pose_index += 1;
            }
            if sheet_frames {
                src.update_sheets(
                    &sheets,
                    &fs::read(format!("{name}-sheets.bin")).unwrap(),
                    &mut dirty,
                );
            }
            metrics["transform_s"] = (stamp() - before).into();
            metrics["changed_nodes"] = dirty.len().into();
            let before = stamp();
            if frames_only {
                metrics["export_s"] = 0.0.into();
                metrics["frames_only"] = true.into();
            } else {
                src.save(&glb);
                metrics["export_s"] = (stamp() - before).into();
            }
            metrics["resident"] = state.is_some().into();
        }
        let model = stamp();
        let mut post;
        let mut retone = false;
        if let Some((g, x)) = &mut state {
            let next: serde_json::Value =
                serde_json::from_slice(&fs::read(format!("{name}-art.json")).unwrap()).unwrap();
            let (next, display) = film::split(next);
            post = display;
            retone = !camera_changed && dirty.is_empty() && linear.is_some() && x.current == next;
            if next["review_raw"].as_bool() == Some(true) {
                retone = false;
            }
            if !retone {
                drop(linear.take());
            }
            if !unsafe { x.revise(g, next) } {
                return false;
            }
            if !dirty.is_empty() {
                let before = stamp();
                let use_gpu = g.deform.as_ref().is_some_and(|p| p.supports(&dirty));
                let patch = (!use_gpu || check).then(|| source.as_mut().unwrap().patch(&dirty));
                let packed = stamp();
                let (count, written) = if use_gpu {
                    unsafe { x.compute_patch(g, &dirty, patch.as_ref()) }
                } else {
                    let p = patch.as_ref().unwrap();
                    (
                        unsafe { x.patch(g, p) },
                        p.spans.iter().map(|s| s.src.len()).sum(),
                    )
                };
                metrics["mesh_cpu_s"] = (packed - before).into();
                metrics["patch_gpu_s"] = (stamp() - packed).into();
                metrics[if refit { "blas_refit" } else { "blas_rebuilt" }] = count.into();
                metrics["vertices_written"] = written.into();
                if compute {
                    metrics["gpu_vertices"] = (if use_gpu { written } else { 0 }).into();
                    metrics["device_mesh_checked"] = (use_gpu && check).into();
                }
            }
        } else {
            post = settings::first().1.clone();
            let pending = (source.is_none() && settings::look()["native_model"] == true)
                .then(|| std::thread::spawn(scene::prepare));
            let init = stamp();
            let mut g = unsafe { gpu::Gpu::open(compute, shared.is_some()) };
            metrics["device_open_s"] = (stamp() - init).into();
            g.refit = refit;

            let prepared = pending.map(|p| p.join().expect("Static scene preparation failed"));
            let x = unsafe {
                scene::load(
                    &mut g,
                    w,
                    h,
                    source.as_mut(),
                    prepared,
                    &mut metrics["scene"],
                )
            };
            if compute && g.edit_fp64 {
                let cache = unsafe { deform::Pipeline::new(&mut g, source.as_ref().unwrap()) };
                metrics["source_bytes"] = cache.bytes.into();
                g.deform = Some(cache);
            }
            if let Some(src) = &source {
                metrics["mesh_cpu_s"] = src.initial_mesh_s.into();
            }
            state = Some((g, x));
        }
        if check {
            let before = stamp();
            source.as_ref().unwrap().verify(&glb);
            metrics["mesh_verified"] = true.into();
            metrics["verification_s"] = (stamp() - before).into();
        }
        let camera = if moving {
            &previous_camera
        } else {
            settings::shot()
        };
        post.lens = film::Focus::read(camera);
        post.motion = film::Shutter::read(camera);
        let (g, x) = state.as_mut().unwrap();
        // Keep all scene allocations below this mark. Only the render targets
        // and denoising buffers depend on the still's resolution and samples.
        let mark = *target_mark.get_or_insert_with(|| g.frame_mark());
        if resized {
            unsafe {
                g.d.device_wait_idle().unwrap();
                if let Some(trace) = g.trace.take() {
                    trace.destroy(&g.d);
                }
                if let Some(bridge) = g.bridge.take() {
                    bridge.destroy(&g.d);
                }
                g.end_frame(mark);
            }
            metrics["resized"] = true.into();
        }
        if g.bridge.is_none() {
            if let Some(path) = &shared {
                let begin = stamp();
                g.bridge = Some(unsafe { oidn::Shared::new(g, path, w, h, spp) });
                metrics["oidn_setup_s"] = (stamp() - begin).into();
            }
        }
        post.water_lights(w as _, h as _, camera, &x.current);
        if !retone {
            let begin = stamp();
            let (displaced, foam) = unsafe { x.displace_river(g) };
            if displaced > 0 {
                metrics["wave_vertices"] = displaced.into();
                metrics["foam_vertices"] = foam.into();
                metrics["water_s"] = (stamp() - begin).into();
            }
        }
        if camera_changed {
            // Keep textures, acceleration structures and the scene. Pixel coverage
            // and path histories are invalid for the new projection.
            unsafe { scene::update_camera(g, &x.input, w, h, &previous_camera) };
        }
        let track = session
            && env::var_os("TULIGO_TRACK_MATERIALS").is_some()
            && u64::from(w) * u64::from(h) * 20 <= budget.saturating_mul(1 << 20);
        let mut reuse = serde_json::json!({});
        let ready = stamp();
        println!("Ready {:.3}s", ready);
        let traced;
        if !retone {
            let changed = if dirty.is_empty() && !camera_changed {
                x.changed
            } else {
                u32::MAX
            };
            let review_raw = x.current["review_raw"].as_bool() == Some(true);
            let (layers, stats, clean) = unsafe {
                trace::render(
                    g,
                    w,
                    h,
                    spp,
                    &x.input,
                    &x.current["adaptive"],
                    scrambled,
                    review_raw,
                    track.then_some(changed),
                    &mut reuse,
                )
            };
            sampling = stats;
            traced = stamp();
            if !session {
                state.take();
            }
            if !layers.2.is_empty() {
                let center = (h * w / 2 + w / 2) as usize;
                println!(
                    "Center {:?} d={} normal={:?} base={:?}",
                    layers.0[center], layers.1[center], layers.2[center], layers.3[center]
                );
            }
            if env::var_os("GUIDES").is_some() {
                for (p, data) in [
                    ("albedo", &layers.3),
                    ("norm", &layers.2),
                    ("light", &layers.0),
                ] {
                    image::RgbImage::from_fn(w, h, |x, y| {
                        image::Rgb([0, 1, 2].map(|k| {
                            (255. * data[(y * w + x) as usize][k].max(0.).powf(0.45)) as u8
                        }))
                    })
                    .save(format!("cache/{p}.png"))
                    .unwrap();
                }
            }
            if review_raw {
                film::unfiltered(w as _, h as _, &layers, name, &post);
            }
            if let Some(path) = &oidn {
                metrics["oidn"] = film::compare_oidn(path, w as _, h as _, &layers, name, &post);
            }
            let cleanup = stamp();
            linear = Some(if let Some(pixels) = clean {
                film::from_cuda(pixels, layers.1)
            } else {
                film::develop(w as _, h as _, layers, spp)
            });
            if oidn.is_some() {
                metrics["native_denoise_s"] = (stamp() - cleanup).into();
            }
        } else {
            traced = stamp();
            reuse = serde_json::json!({"traced_pixels":0,"reused_pixels":u64::from(w)*u64::from(h),
                "mode":"post_only"});
            println!("Retone: linear pixels and depth reused, no trace");
        }
        let (encode_s, write_s) =
            film::finish(w as _, h as _, linear.as_ref().unwrap(), name, &post);
        if !keep {
            drop(linear.take());
        }
        let stop = stamp();
        let log = serde_json::json!({"retone":retone,"linear_retained":keep,"width":w,"height":h,"spp":spp,"model_s":model,"build_scene_s":ready-model,"gpu_pipeline_guides_trace_copy_s":traced-ready,"film_and_png_s":stop-traced,"image_phase_s":stop-ready,"to_png_s":stop,"start_ms":std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64-(stop*1000.)as u64});
        let mut log = log;
        log["reuse"] = reuse;
        if shared.is_some() {
            log["oidn_setup_s"] = metrics["oidn_setup_s"].clone();
            log["denoiser"] = "oidn_shared".into();
        }
        log["camera_sampler"] = if scrambled {
            "pbrt-fast-owen-sobol"
        } else {
            "halton"
        }
        .into();
        log["png_encode_s"] = encode_s.into();
        log["png_write_s"] = write_s.into();
        if !sampling.is_null() {
            log["sampling"] = sampling.clone();
        }
        if oidn.is_some() {
            log["study"] = metrics.clone();
        }
        if editing || moving {
            log["edit"] = metrics;
        }
        println!("RESULT {log}");
        fs::write(
            format!("{name}.json"),
            serde_json::to_vec_pretty(&log).unwrap(),
        )
        .unwrap();
        true
    };
    assert!(frame(start, name));
    if session {
        let stdin = io::stdin();
        let mut commands = stdin.lock().lines();
        loop {
            println!("@@FRAME_DONE");
            io::stdout().flush().unwrap();
            let Some(line) = commands.next() else { break };
            let next: String = serde_json::from_str(&line.unwrap()).unwrap();
            if !frame(Instant::now(), &next) {
                println!("@@RELOAD");
                break;
            }
        }
    }
}
