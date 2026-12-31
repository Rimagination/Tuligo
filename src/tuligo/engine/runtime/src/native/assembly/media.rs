use super::*;
use std::{collections::HashMap, env, fs, io::Write, process::Command};

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Resolve only fixed program names from the operator's PATH. In particular, do
/// not ask Windows to search the current project before the configured tools.
pub(super) fn tool(name: &str) -> Result<PathBuf> {
    let exe = format!("{name}{}", env::consts::EXE_SUFFIX);
    env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .filter(|d| d.is_absolute() && local(d).is_ok())
        .map(|d| d.join(&exe))
        .find(|p| p.is_file())
        .ok_or_else(|| format!("Install {name} on PATH for local film assembly"))
}

pub(super) fn local(p: &Path) -> Result<()> {
    let s = p
        .to_str()
        .ok_or("Use UTF-8 media paths")?
        .replace('\\', "/");
    // Windows canonicalize() returns \\?\C:\... even for ordinary drive paths.
    let s = s
        .strip_prefix("//?/")
        .filter(|s| s.as_bytes().get(1) == Some(&b':'))
        .unwrap_or(&s);
    let drive = cfg!(windows)
        && s.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && s.get(1..3) == Some(":/");
    if s.is_empty()
        || s.starts_with("//")
        || s.chars().any(char::is_control)
        || s[if drive { 2 } else { 0 }..].contains(':')
    {
        return Err(format!(
            "Use a local media file, without protocols or UNC paths: {s}"
        ));
    }
    Ok(())
}

fn canonical(p: &Path) -> Result<PathBuf> {
    local(p)?;
    let path = fs::canonicalize(p).map_err(|e| format!("{}: {e}", p.display()))?;
    local(&path)?;
    Ok(path)
}

// Force known local demuxers so a renamed playlist, manifest or ffconcat file
// cannot request secondary inputs. No paths go into filter expressions.
fn format(p: &Path) -> Result<&'static str> {
    Ok(
        match p
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "mp4" | "mov" | "m4v" | "m4a" => "mov",
            "mkv" | "webm" => "matroska",
            "avi" => "avi",
            "png" | "jpg" | "jpeg" => "image2",
            "wav" => "wav",
            "aif" | "aiff" => "aiff",
            "mp3" => "mp3",
            "flac" => "flac",
            "opus" | "ogg" => "ogg",
            "aac" => "aac",
            _ => return Err(format!("Unsupported local media type: {}", p.display())),
        },
    )
}

fn run(cmd: &mut Command) -> Result<Vec<u8>> {
    let tool = cmd.get_program().to_string_lossy().into_owned();
    let out = cmd.output().map_err(|e| format!("{tool}: {e}"))?;
    if !out.status.success() {
        let msg = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "{tool} ({}): {}",
            out.status,
            msg.chars().take(3000).collect::<String>()
        ));
    }
    Ok(out.stdout)
}

fn probe(exe: &Path, p: &Path) -> Result<Value> {
    if !p.is_file() {
        return Err(format!("Expected a regular media file: {}", p.display()));
    }
    let mut cmd = Command::new(exe);
    cmd.args(["-v","error","-protocol_whitelist","file","-f",format(p)?,
        "-show_entries","stream=codec_type,codec_name,width,height,avg_frame_rate,nb_frames,duration,sample_rate,channels,pix_fmt,start_pts,duration_ts,time_base:format=duration",
        "-of","json","-i"]).arg(p);
    serde_json::from_slice(&run(&mut cmd)?).map_err(err)
}

fn stream<'a>(doc: &'a Value, kind: &str) -> Result<&'a Value> {
    doc["streams"]
        .as_array()
        .and_then(|a| a.iter().find(|s| s["codec_type"] == kind))
        .ok_or_else(|| format!("Missing {kind} stream"))
}

fn duration(doc: &Value, s: &Value) -> Option<f64> {
    [&s["duration"], &doc["format"]["duration"]]
        .into_iter()
        .filter_map(|v| v.as_str()?.parse::<f64>().ok())
        .find(|n| n.is_finite() && *n > 0.)
}

pub(super) fn validate_source(p: &Path, c: &Clip, fps: u64, ffprobe: &Path) -> Result<()> {
    let p = canonical(p)?;
    if p.is_dir() {
        if c.source_in != 0 {
            return Err("Use in_frame only on video files".into());
        }
        for j in 0..c.end - c.start {
            let frame = p.join(format!("{j:06}.png"));
            if !fs::symlink_metadata(&frame).is_ok_and(|m| m.is_file() && m.len() > 0) {
                return Err(format!("Missing or empty PNG {}", frame.display()));
            }
        }
        return Ok(());
    }
    match format(&p)? {
        "image2" if c.source_in == 0 && p.is_file() => Ok(()),
        "image2" => Err("Use in_frame only on video files".into()),
        "mov" | "matroska" | "avi" => {
            let info = probe(ffprobe, &p)?;
            let s = stream(&info, "video")?;
            if duration(&info, s)
                .is_some_and(|d| (d * fps as f64).round() < (c.source_in + c.end - c.start) as f64)
            {
                return Err(format!(
                    "Video is too short for the requested in_frame and frames: {}",
                    p.display()
                ));
            }
            Ok(())
        }
        _ => Err("Use a video, a still or a PNG sequence as the picture source".into()),
    }
}

pub(super) struct Audio {
    file: PathBuf,
    pub(super) start: u64,
    pub(super) source_in: u64,
    pub(super) play: u64,
    pub(super) fade_in: u64,
    pub(super) fade_out: u64,
}

pub(super) fn cues(tracks: &[Audio]) -> Value {
    Value::Array(
        tracks
            .iter()
            .map(|t| {
                json!({"sample_rate":RATE,"start_sample":t.start,
        "end_sample":t.start+t.play,"in_sample":t.source_in,
        "fade_in_samples":t.fade_in,"fade_out_samples":t.fade_out})
            })
            .collect(),
    )
}

pub(super) fn audio(edit: &Edit, base: &Path, ffprobe: &Path) -> Result<Vec<Audio>> {
    let mut lengths = HashMap::new();
    let mut out = vec![];
    for (i, t) in edit.tracks.iter().enumerate() {
        let file = canonical(&base.join(&t.source))?;
        if format(&file)? == "image2" {
            return Err("Expected a local audio or video file".into());
        }
        let total = if let Some(&n) = lengths.get(&file) {
            n
        } else {
            let info = probe(ffprobe, &file)?;
            let s = stream(&info, "audio")?;
            let seconds =
                duration(&info, s).ok_or("Unknown audio duration, use a seekable file")?;
            let n = (seconds * RATE as f64).round() as u64;
            lengths.insert(file.clone(), n);
            n
        };
        let start = edit.samples(t.start);
        let source_in = edit.samples(t.source_in);
        let available = total.saturating_sub(source_in);
        let span = edit.samples(t.end.unwrap_or(edit.frames)) - start;
        // One-sample tolerance covers independent rounding of two frame boundaries.
        if available == 0 || (t.end.is_some() && available < span.saturating_sub(1)) {
            return Err(format!(
                "Audio {} is shorter than its requested range: {}",
                i + 1,
                file.display()
            ));
        }
        let play = available.min(span);
        let fade_in = edit.samples(t.fade_in);
        let fade_out = edit.samples(t.fade_out);
        if fade_in + fade_out > play + 1 {
            return Err(format!(
                "Audio {} ends before its fades can complete",
                i + 1
            ));
        }
        out.push(Audio {
            file,
            start,
            source_in,
            play,
            fade_in: fade_in.min(play),
            fade_out: fade_out.min(play),
        });
    }
    Ok(out)
}

fn input(cmd: &mut Command, p: &Path, fps: u64) -> Result<()> {
    let seq = p.is_dir();
    let demux = if seq { "image2" } else { format(p)? };
    cmd.args(["-protocol_whitelist", "file", "-threads", "1", "-f", demux]);
    if demux == "image2" {
        cmd.args(["-framerate", &fps.to_string()]);
        if seq {
            let root = p.to_str().ok_or("Use UTF-8 paths")?.replace('%', "%%");
            cmd.args(["-start_number", "0", "-start_number_range", "1", "-i"])
                .arg(Path::new(&root).join("%06d.png"));
            return Ok(());
        }
        cmd.args(["-pattern_type", "none", "-loop", "1"]);
    }
    cmd.arg("-i").arg(p);
    Ok(())
}

fn verify(edit: &Edit, info: &Value, picture_only: bool) -> Result<()> {
    let v = stream(info, "video")?;
    let seconds = edit.frames as f64 / edit.fps as f64;
    let check_time = |s: &Value, tolerance: f64| {
        s["duration"]
            .as_str()
            .and_then(|n| n.parse::<f64>().ok())
            .is_some_and(|d| (seconds - d).abs() <= tolerance)
    };
    if v["codec_name"] != "h264"
        || v["pix_fmt"] != "yuv420p"
        || v["width"] != edit.width
        || v["height"] != edit.height
        || v["avg_frame_rate"] != format!("{}/1", edit.fps)
        || v["nb_frames"] != edit.frames.to_string()
        || !check_time(v, 1e-5)
    {
        return Err(format!(
            "Unexpected video stream, expected {} frames at {} fps: {v}",
            edit.frames, edit.fps
        ));
    }
    if picture_only {
        return Ok(());
    }
    if !edit.tracks.is_empty() {
        let a = stream(info, "audio")?;
        if a["codec_name"] != "aac"
            || a["sample_rate"] != RATE.to_string()
            || a["channels"] != 2
            || !check_time(a, 0.0011)
        {
            return Err(format!(
                "Unexpected audio stream, expected {seconds:.6} seconds: {a}"
            ));
        }
    } else if stream(info, "audio").is_ok() {
        return Err("Unexpected audio in silent render".into());
    }
    Ok(())
}

pub(super) fn prior_stream(edit: &Edit, prior: &Path, ffprobe: &Path) -> Result<Value> {
    let info = probe(ffprobe, &canonical(prior)?)?;
    verify(edit, &info, true)?;
    Ok(stream(&info, "video")?.clone())
}

pub(super) fn encode(
    edit: &Edit,
    base: &Path,
    out: &Path,
    clips: &[PathBuf],
    prior: Option<&Path>,
) -> Result<Value> {
    let ffprobe = tool("ffprobe")?;
    let mut cmd = Command::new(tool("ffmpeg")?);
    cmd.args([
        "-nostdin",
        "-n",
        "-v",
        "error",
        "-xerror",
        "-filter_complex_threads",
        "2",
    ]);
    let original = prior.map(|p| prior_stream(edit, p, &ffprobe)).transpose()?;
    if let Some(p) = prior {
        cmd.arg("-copyts");
        input(&mut cmd, &canonical(p)?, edit.fps)?;
    }
    for (i, (file, c)) in clips.iter().zip(&edit.clips).enumerate() {
        validate_source(file, c, edit.fps, &ffprobe).map_err(|e| format!("Clip {}: {e}", i + 1))?;
        input(&mut cmd, &canonical(file)?, edit.fps)?;
    }
    let audio = audio(edit, base, &ffprobe)?;
    for a in &audio {
        input(&mut cmd, &a.file, edit.fps)?;
    }
    let dir = canonical(out)?;
    let final_path = dir.join("film.mp4");
    let temp = dir.join("film.partial.mp4");
    if final_path.try_exists().map_err(err)? || temp.try_exists().map_err(err)? {
        return Err("Use a fresh output directory for film assembly".into());
    }
    // Keep the generated, path-free graph with the job. Large timelines can
    // exceed the Windows command-line limit when passed as a single argument.
    let filters = edit.graph(&audio, prior.is_some());
    if !filters.is_empty() {
        let graph = dir.join("edit.ffgraph");
        fs::File::create_new(&graph)
            .map_err(err)?
            .write_all(filters.as_bytes())
            .map_err(err)?;
        cmd.arg("-/filter_complex").arg(&graph);
    }
    if prior.is_some() {
        cmd.args(["-map", "0:v:0", "-c:v", "copy", "-copytb", "1"]);
    } else {
        cmd.args([
            "-map",
            "[picture]",
            "-fps_mode",
            "passthrough",
            "-c:v",
            "libx264",
            "-preset",
            "fast",
            "-crf",
            "16",
            "-pix_fmt",
            "yuv420p",
        ]);
    }
    if audio.is_empty() {
        cmd.arg("-an");
    } else {
        cmd.args([
            "-map", "[mix]", "-c:a", "aac", "-b:a", "256k", "-ar", "48000", "-ac", "2",
        ]);
    }
    cmd.args([
        "-map_metadata",
        "-1",
        "-map_chapters",
        "-1",
        "-movflags",
        "+faststart",
    ])
    .arg(&temp);
    run(&mut cmd)?;
    let info = probe(&ffprobe, &temp)?;
    verify(edit, &info, false)?;
    if let Some(v) = original {
        let copied = stream(&info, "video")?;
        if ["time_base", "start_pts", "duration_ts"]
            .iter()
            .any(|&k| v[k] != copied[k])
        {
            return Err("Video timestamps changed during audio replacement".into());
        }
    }
    fs::rename(&temp, &final_path).map_err(err)?;
    let mut report = edit.report();
    report["path"] = json!(out.join("film.mp4"));
    report["audio"] = cues(&audio);
    report["streams"] = info["streams"].clone();
    report["verified"] = json!(true);
    report["picture_copied"] = json!(prior.is_some());
    Ok(report)
}
