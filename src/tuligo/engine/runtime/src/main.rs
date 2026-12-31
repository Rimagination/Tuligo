mod botanical;
mod deform;
mod design;
mod edit;
mod environment;
mod field;
mod film;
mod finish;
mod forge;
mod garden;
#[path = "bin/glance.rs"]
mod glance;
mod gpu;
mod integrations;
mod model;
mod native;
mod oidn;
mod parallel_png;
mod patina;
mod pbr;
mod profiler;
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
    let args: Vec<_> = env::args().collect();
    if let Some(code) = native::dispatch(&args[1..]) {
        std::process::exit(code);
    }
    if args
        .get(1..3)
        .is_some_and(|a| a == ["--sobol", "--batch-worker"])
    {
        let root = env::current_dir().unwrap();
        let projects: Vec<[u32; 3]> =
            serde_json::from_slice(&fs::read("batch-worker.json").unwrap()).unwrap();
        let mut gpu = None;
        let mut films = film::Scheduler::default();
        // Only this isolated child changes cwd. No outstanding scene work
        // or postprocessing can cross the render_project boundary.
        for (i, &[w, spp, count]) in projects.iter().enumerate() {
            assert!(count > 0);
            settings::select(i, projects.len());
            env::set_current_dir(root.join(format!("{i:03}"))).unwrap();
            let args = vec![
                args[0].clone(),
                "--sobol".into(),
                "--sequence".into(),
                w.to_string(),
                spp.to_string(),
                "frames/000000".into(),
                "--session".into(),
            ];
            let begin = Instant::now();
            gpu = render_project(args, begin, gpu, Some(count), &mut films);
            fs::write(
                "worker-time.json",
                begin.elapsed().as_secs_f64().to_string(),
            )
            .unwrap();
        }
        return;
    }
    render_project(args, start, None, None, &mut film::Scheduler::default());
}
fn render_project(
    mut args: Vec<String>,
    start: Instant,
    mut device: Option<gpu::Gpu>,
    batch_frames: Option<u32>,
    films: &mut film::Scheduler,
) -> Option<gpu::Gpu> {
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
    let preopen = take("--preopen");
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
            return None;
        }
        Some("--softbody") => {
            if let Err(message) = tissue::run() {
                eprintln!("{message}");
                std::process::exit(2);
            }
            return None;
        }
        Some("--fuse-skin") => {
            if let Err(message) = skin::run() {
                eprintln!("{message}");
                std::process::exit(2);
            }
            return None;
        }
        Some("--pipeline") => {
            if let Err(message) = integrations::compile() {
                eprintln!("{message}");
                std::process::exit(2);
            }
            return None;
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
            return None;
        }
        Some("--design") => {
            if let Err(message) = design::run(&args[2], &args[3]) {
                eprintln!("{message}");
                std::process::exit(2);
            }
            return None;
        }
        Some("--assemble") => {
            model::generate();
            return None;
        }
        Some("--post-fields") => {
            println!("{}", serde_json::to_string(film::KEYS).unwrap());
            return None;
        }
        _ => {}
    }
    // A static native bake launches us before the asset is ready. Keep GPU
    // ownership on the render thread. The marker publishes all scene files.
    let mut early = preopen.then(|| {
        assert!(moving && !editing && !compute);
        let cpu = std::thread::spawn(|| {
            use std::io::Read;
            let mut marker = [0u8];
            io::stdin()
                .lock()
                .read_exact(&mut marker)
                .expect("Baking cancelled");
            assert_eq!(marker, [1]);
            settings::first();
            scene::prepare()
        });
        let t = Instant::now();
        let g = unsafe { gpu::Gpu::open(false, shared.is_some()) };
        let device_s = t.elapsed().as_secs_f64();
        let scene = cpu.join().expect("Static scene preparation failed");
        (g, device_s, scene)
    });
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
    // Only the native frontend queues a complete sequence up front. Interactive
    // SDK clients can read or replace files as soon as they see @@FRAME_DONE.
    let queued = args.get(4).is_some_and(|s| s == "--queued");
    let session = queued || args.get(4).is_some_and(|s| s == "--session");
    let allow_overlap = queued
        || (batch_frames.is_some_and(|n| n > 1) && env::var_os("TULIGO_BATCH_OVERLAP").is_some());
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

    let mut sampling = serde_json::Value::Null;
    let mut state: Option<(gpu::Gpu, scene::Scene)> = None;
    let mut source: Option<edit::Source> = None;
    let mut previous_camera = serde_json::Value::Null;
    let mut frame = |start: Instant, name: &str| -> bool {
        let stamp = move || start.elapsed().as_secs_f64();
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
        // At most 64 bytes/pixel for the additional layers and film scratch.
        let overlap = allow_overlap && w as u64 * h as u64 * 64 <= budget.saturating_mul(1 << 20);
        let mut linear = if !overlap || !camera_changed || resized {
            films.previous()
        } else {
            None
        };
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
            let (mut g, prepared) = if let Some((gpu, seconds, prepared)) = early.take() {
                metrics["device_open_s"] = seconds.into();
                metrics["overlapped_bake"] = true.into();
                (gpu, Some(prepared))
            } else {
                let pending = (source.is_none() && settings::look()["native_model"] == true)
                    .then(|| std::thread::spawn(scene::prepare));
                let init = stamp();
                let reused = device.is_some();
                let g = device
                    .take()
                    .unwrap_or_else(|| unsafe { gpu::Gpu::open(compute, shared.is_some()) });
                metrics["device_reused"] = reused.into();
                metrics["device_open_s"] = (if reused { 0. } else { stamp() - init }).into();
                (
                    g,
                    pending.map(|p| p.join().expect("Static scene preparation failed")),
                )
            };
            g.refit = refit;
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
        let (profile, profile_s);
        let mut input = None;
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
                    films.buffers(linear.take()),
                    &mut reuse,
                )
            };
            sampling = stats;
            traced = stamp();
            profile = g.snapshot();
            profile_s = if profile.is_some() {
                stamp() - traced
            } else {
                0.
            };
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
            input = Some((layers, clean));
        } else {
            traced = stamp();
            profile = g.snapshot();
            profile_s = if profile.is_some() {
                stamp() - traced
            } else {
                0.
            };
            reuse = serde_json::json!({"traced_pixels":0,"reused_pixels":u64::from(w)*u64::from(h),
                "mode":"post_only"});
            println!("Retone: linear pixels and depth reused, no trace");
        }
        // Only one CPU film may be outstanding. A new camera does not need
        // its predecessor's linear image, so trace it before joining. Always
        // drain before project changes and before reusing a previous film.
        films.recycle();
        let cpu_begin = stamp();
        let name = name.to_owned();
        let sampling = sampling.clone();
        let shared_oidn = shared.is_some();
        let study = oidn.is_some();
        let finish = move |ws: &mut film::Workspace| {
            let mut stats = film::Stats::new(
                profile
                    .as_ref()
                    .is_some_and(|p| p["mode"] == "full" || p["mode"] == "verify"),
            );
            let queue_s = if stats.enabled() {
                stamp() - cpu_begin
            } else {
                0.
            };
            let mut denoise_s = 0.;
            let mut exr_s = 0.;
            if let Some((layers, clean)) = input {
                let before = stamp();
                let passes = env::var_os("TULIGO_EXR").map(|_| film::aov::capture(&layers));
                let cleanup = stamp();
                linear = Some(if let Some(pixels) = clean {
                    film::from_cuda(pixels, layers.1)
                } else {
                    film::develop(w as _, h as _, layers, spp, ws, &mut stats)
                });
                denoise_s = stamp() - cleanup;
                if let Some(passes) = passes {
                    film::aov::write(
                        &name,
                        w as usize,
                        h as usize,
                        linear.as_ref().unwrap(),
                        passes,
                        settings::knob("ray_scale", 1.),
                    )
                    .expect("Cannot write the EXR master");
                    exr_s = stamp() - before - denoise_s;
                }
                if study {
                    metrics["native_denoise_s"] = denoise_s.into();
                }
            }
            let tone_begin = stamp();
            let (encode_s, write_s) = film::finish_cached(
                w as _,
                h as _,
                linear.as_ref().unwrap(),
                &name,
                &post,
                ws,
                &mut stats,
            );
            if !keep {
                drop(linear.take());
            }
            let stop = stamp();
            let log = serde_json::json!({"retone":retone,"linear_retained":keep,"width":w,"height":h,"spp":spp,"model_s":model,"build_scene_s":ready-model,"gpu_pipeline_guides_trace_copy_s":traced-ready,"cpu_wait_s":(cpu_begin-traced-profile_s).max(0.),"cpu_async":overlap,"film_and_png_s":stop-cpu_begin,"image_phase_s":stop-ready,"to_png_s":stop,"start_ms":std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64-(stop*1000.)as u64});
            let mut log = log;
            if let Some(v) = profile {
                log["profile"] = v;
                if let Some(mut cpu) = stats.report(ws.bytes()) {
                    cpu["stages_s"]["queue"] = queue_s.into();
                    log["profile"]["cpu"] = cpu;
                }
                log["profile_snapshot_s"] = profile_s.into();
            }
            log["cpu_threads"] = rayon::current_num_threads().into();
            log["reuse"] = reuse;
            if shared_oidn {
                log["oidn_setup_s"] = metrics["oidn_setup_s"].clone();
                log["denoiser"] = "oidn_shared".into();
            }
            log["camera_sampler"] = if scrambled {
                "pbrt-fast-owen-sobol"
            } else {
                "halton"
            }
            .into();
            if exr_s > 0. {
                log["exr_s"] = exr_s.into();
            }
            log["denoise_s"] = denoise_s.into();
            log["tone_resize_s"] = (stop - tone_begin - encode_s - write_s).max(0.).into();
            log["png_encode_s"] = encode_s.into();
            log["png_write_s"] = write_s.into();
            if !sampling.is_null() {
                log["sampling"] = sampling;
            }
            if study {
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

            linear
        };
        films.run(overlap, finish);
        true
    };
    assert!(frame(start, name));
    if let Some(count) = batch_frames {
        for index in 1..count {
            assert!(frame(Instant::now(), &format!("frames/{index:06}")));
        }
        films.drain();
        let (mut gpu, scene) = state.take().unwrap();
        drop(scene);
        unsafe { gpu.reset_project() };
        if let Some(bytes) = gpu.profile().and_then(|p| p.finish_project()) {
            fs::write("profile-reset.json", serde_json::to_vec(&bytes).unwrap()).unwrap();
        }
        return Some(gpu);
    }
    if session {
        let stdin = io::stdin();
        let mut commands = stdin.lock().lines();
        loop {
            if !queued {
                println!("@@FRAME_DONE");
                io::stdout().flush().unwrap();
            }
            let Some(line) = commands.next() else { break };
            let next: String = serde_json::from_str(&line.unwrap()).unwrap();
            if !frame(Instant::now(), &next) {
                println!("@@RELOAD");
                break;
            }
        }
        // Return only after the last PNG and frame report have been written.
        films.drain();
    }
    None
}
