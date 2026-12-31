//! Frame-accurate local edit decisions. Only typed values reach the filter graph.
//! FFmpeg receives file paths as individual arguments, never through a shell.
mod media;

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, String>;
const RATE: u64 = 48_000;
const MAX_FRAMES: u64 = 100_000;

struct Clip {
    start: u64,
    end: u64,
    source_in: u64,
    transition: String,
    overlap: u64,
    cover: bool,
}

struct Track {
    source: PathBuf,
    start: u64,
    end: Option<u64>,
    source_in: u64,
    fade_in: u64,
    fade_out: u64,
    gain_db: f64,
}

struct Edit {
    width: u64,
    height: u64,
    fps: u64,
    frames: u64,
    clips: Vec<Clip>,
    tracks: Vec<Track>,
}

fn int(v: &Value, k: &str, min: u64, max: u64) -> Result<u64> {
    v[k].as_u64()
        .filter(|x| (min..=max).contains(x))
        .ok_or_else(|| format!("Expected integer {k} in {min}..{max}"))
}

fn optional(v: &Value, k: &str) -> Result<u64> {
    if v.get(k).is_some() {
        int(v, k, 0, MAX_FRAMES)
    } else {
        Ok(0)
    }
}

fn fields(v: &Value, names: &[&str]) -> Result<()> {
    for k in v.as_object().ok_or("Expected an object")?.keys() {
        if !names.contains(&k.as_str()) {
            return Err(format!("Unsupported field {k}"));
        }
    }
    Ok(())
}

fn transition(clip: &Value, fps: u64) -> Result<(String, u64)> {
    let Some(t) = clip.get("transition") else {
        return Ok(("cut".into(), 0));
    };
    if t == "cut" {
        return Ok(("cut".into(), 0));
    }
    fields(t, &["type", "frames"])?;
    match t["type"].as_str() {
        Some("cut") if optional(t, "frames")? == 0 => Ok(("cut".into(), 0)),
        Some(
            kind @ ("fade" | "dissolve" | "fadeblack" | "fadewhite" | "wipeleft" | "wiperight"
            | "slideleft" | "slideright"),
        ) => Ok((kind.to_owned(), int(t, "frames", 1, 60 * fps)?)),
        _ => Err("Expected cut or a supported transition with overlap frames".into()),
    }
}

fn track(v: &Value, frames: u64) -> Result<Track> {
    if v.is_string() {
        return track(&json!({"source":v}), frames);
    }
    fields(
        v,
        &[
            "source",
            "start_frame",
            "end_frame",
            "in_frame",
            "fade_in_frames",
            "fade_out_frames",
            "gain_db",
        ],
    )?;
    let source = PathBuf::from(
        v["source"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("Missing audio source")?,
    );
    media::local(&source)?;
    let start = optional(v, "start_frame")?;
    if start >= frames {
        return Err("Audio starts beyond the film".into());
    }
    let end = v
        .get("end_frame")
        .map(|_| int(v, "end_frame", start + 1, frames))
        .transpose()?;
    let fade_in = optional(v, "fade_in_frames")?;
    let fade_out = optional(v, "fade_out_frames")?;
    if fade_in + fade_out > end.unwrap_or(frames) - start {
        return Err("Audio fades exceed the playable range".into());
    }
    let gain_db = v
        .get("gain_db")
        .map_or(Some(0.), Value::as_f64)
        .filter(|n| (-96.0..=24.0).contains(n))
        .ok_or("Use gain_db in -96..24")?;
    Ok(Track {
        source,
        start,
        end,
        source_in: optional(v, "in_frame")?,
        fade_in,
        fade_out,
        gain_db,
    })
}

impl Edit {
    fn parse(v: &Value) -> Result<Self> {
        let width = int(v, "width", 2, 8192)?;
        let height = int(v, "height", 2, 8192)?;
        if width % 2 != 0 || height % 2 != 0 {
            return Err("H.264 needs even width and height".into());
        }
        let fps = int(v, "fps", 1, 120)?;
        let list = v["clips"]
            .as_array()
            .filter(|a| (1..=64).contains(&a.len()))
            .ok_or("Use 1..64 clips per film")?;
        let mut clips: Vec<Clip> = Vec::with_capacity(list.len());
        let mut frames = 0;
        for (i, c) in list.iter().enumerate() {
            if let Some(p) = c.get("source") {
                media::local(Path::new(p.as_str().ok_or("Expected a local source path")?))?;
            }
            let n = int(c, "frames", 1, MAX_FRAMES)?;
            let (transition, overlap) =
                transition(c, fps).map_err(|e| format!("Clip {}: {e}", i + 1))?;
            let previous = clips.last().map_or(0, |p| p.end - p.start - p.overlap);
            if overlap > 0 && (overlap >= previous || overlap >= n) {
                return Err(format!("Clip {}: an incoming transition needs two clips with at least one non-overlapped frame each",i+1));
            }
            let start = frames - overlap;
            frames = start + n;
            if frames > MAX_FRAMES {
                return Err(format!("Film exceeds {MAX_FRAMES} frames"));
            }
            let cover = match c.get("fit").map(Value::as_str) {
                None | Some(Some("contain")) => false,
                Some(Some("cover")) => true,
                _ => return Err("Use fit contain or cover".into()),
            };
            clips.push(Clip {
                start,
                end: frames,
                overlap,
                transition,
                cover,
                source_in: optional(c, "in_frame")?,
            });
        }
        let mut tracks = vec![];
        if let Some(a) = v.get("audio") {
            let audio = a
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(std::slice::from_ref(a));
            if audio.len() > 128 {
                return Err("Use up to 128 audio tracks".into());
            }
            for (i, t) in audio.iter().enumerate() {
                tracks.push(track(t, frames).map_err(|e| format!("Audio {}: {e}", i + 1))?);
            }
        }
        Ok(Self {
            width,
            height,
            fps,
            frames,
            clips,
            tracks,
        })
    }

    fn report(&self) -> Value {
        let spans: Vec<_> = self
            .clips
            .iter()
            .map(|c| {
                json!({
                    "start_frame":c.start,"end_frame":c.end,"transition":c.transition,
                    "transition_frames":c.overlap,"in_frame":c.source_in
                })
            })
            .collect();
        json!({"width":self.width,"height":self.height,"fps":self.fps,"frames":self.frames,
            "duration_s":self.frames as f64/self.fps as f64,"clips":spans,"audio_tracks":self.tracks.len()})
    }

    // Round absolute frame boundaries. At 29 or 59 fps a constant number of
    // samples per frame would drift by several milliseconds over a long take.
    fn samples(&self, frame: u64) -> u64 {
        (frame * RATE + self.fps / 2) / self.fps
    }

    fn picture(&self) -> Vec<String> {
        let (w, h, f) = (self.width, self.height, self.fps);
        let mut graph = vec![];
        for (i, c) in self.clips.iter().enumerate() {
            let start = c.source_in;
            let end = start + c.end - c.start;
            let (ar, fit) = if c.cover {
                ("increase", format!("crop={w}:{h}"))
            } else {
                ("decrease", format!("pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:black"))
            };
            graph.push(format!(
                "[{i}:v:0]setpts=PTS-STARTPTS,fps={f},trim=start_frame={start}:end_frame={end},settb=1/{f},setpts=N,scale={w}:{h}:force_original_aspect_ratio={ar}:force_divisible_by=2:reset_sar=1:flags=lanczos,{fit},setsar=1,format=yuv444p[v{i}]"
            ));
        }
        let mut label = "v0".to_string();
        for (i, c) in self.clips.iter().enumerate().skip(1) {
            let effect = if c.overlap == 0 {
                "concat=n=2:v=1:a=0".to_owned()
            } else {
                format!(
                    "xfade=transition={}:duration={:.9}:offset={:.9}",
                    c.transition,
                    c.overlap as f64 / f as f64,
                    c.start as f64 / f as f64
                )
            };
            graph.push(format!(
                "[{label}][v{i}]{effect},settb=1/{f},setpts=N[j{i}]"
            ));
            label = format!("j{i}");
        }
        graph.push(format!("[{label}]format=yuv420p[picture]"));
        graph
    }
    fn graph(&self, audio: &[media::Audio], copy_picture: bool) -> String {
        let mut graph = if copy_picture { vec![] } else { self.picture() };
        let first_audio = if copy_picture { 1 } else { self.clips.len() };
        if !audio.is_empty() {
            let mut inputs = String::new();
            for (i, (track, a)) in self.tracks.iter().zip(audio).enumerate() {
                let src = first_audio + i;
                let mut fx=format!("[{src}:a:0]aresample={RATE},aformat=sample_fmts=fltp:channel_layouts=stereo,atrim=start_sample={}:end_sample={},asetpts=N/SR/TB,volume={}dB",a.source_in,a.source_in+a.play,track.gain_db);
                if a.fade_in > 0 {
                    fx.push_str(&format!(",afade=t=in:ss=0:ns={}", a.fade_in));
                }
                if a.fade_out > 0 {
                    fx.push_str(&format!(
                        ",afade=t=out:ss={}:ns={}",
                        a.play - a.fade_out,
                        a.fade_out
                    ));
                }
                fx.push_str(&format!(",adelay={}S:all=1[a{i}]", a.start));
                graph.push(fx);
                inputs.push_str(&format!("[a{i}]"));
            }
            let total = self.samples(self.frames);
            // Preserve relative gains when another sound ends. Compensate the
            // lookahead limiter so hits stay aligned with the video frame.
            graph.push(format!("{inputs}amix=inputs={}:duration=longest:dropout_transition=0:normalize=0,apad=whole_len={total},alimiter=limit=0.94:level=0:latency=1,atrim=end_sample={total},asetpts=N/SR/TB[mix]",audio.len()));
        }
        graph.join(";\n")
    }
}

pub(super) fn layout(plan: &Value) -> Result<Value> {
    Ok(Edit::parse(plan)?.report())
}

pub(super) fn preflight(plan: &Value, base: &Path) -> Result<Value> {
    let edit = Edit::parse(plan)?;
    let _ = media::tool("ffmpeg")?;
    let probe = media::tool("ffprobe")?;
    for (i, c) in edit.clips.iter().enumerate() {
        if let Some(source) = plan["clips"][i]["source"].as_str() {
            media::validate_source(&base.join(source), c, edit.fps, &probe)
                .map_err(|e| format!("Clip {}: {e}", i + 1))?;
        }
    }
    let audio = media::audio(&edit, base, &probe)?;
    let mut report = edit.report();
    report["audio"] = media::cues(&audio);
    Ok(report)
}

pub(super) fn assemble(plan: &Value, base: &Path, out: &Path, clips: &[PathBuf]) -> Result<Value> {
    let edit = Edit::parse(plan)?;
    if clips.len() != edit.clips.len() {
        return Err("One local input per timeline clip is required".into());
    }
    media::encode(&edit, base, out, clips, None)
}

pub(super) fn preflight_remix(plan: &Value, base: &Path, prior: &Path) -> Result<Value> {
    let edit = Edit::parse(plan)?;
    let _ = media::tool("ffmpeg")?;
    let probe = media::tool("ffprobe")?;
    media::prior_stream(&edit, prior, &probe)?;
    let audio = media::audio(&edit, base, &probe)?;
    let mut report = edit.report();
    report["audio"] = media::cues(&audio);
    Ok(report)
}

pub(super) fn remix(plan: &Value, base: &Path, out: &Path, prior: &Path) -> Result<Value> {
    media::encode(&Edit::parse(plan)?, base, out, &[], Some(prior))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan() -> Value {
        json!({"width":320,"height":180,"fps":24,"clips":[
            {"frames":24},{"frames":24,"transition":{"type":"fade","frames":6}},
            {"frames":18},{"frames":12,"transition":{"type":"wipeleft","frames":4}}
        ]})
    }

    #[test]
    fn overlap_changes_both_timeline_and_render_offsets() {
        let doc = plan();
        let report = layout(&doc).unwrap();
        assert_eq!(report["frames"], 68);
        assert_eq!(report["clips"][1]["start_frame"], 18);
        assert_eq!(report["clips"][2]["start_frame"], 42);
        assert_eq!(report["clips"][3]["start_frame"], 56);
        let edit = Edit::parse(&doc).unwrap();
        let graph = edit.graph(&[], false);
        assert!(graph.contains("fade:duration=0.250000000:offset=0.750000000"));
        assert!(graph.contains("wipeleft:duration=0.166666667:offset=2.333333333"));
        assert!(graph.contains("concat=n=2"));
        assert!(edit.graph(&[], true).is_empty());
    }

    #[test]
    fn reject_invalid_cuts_and_untrusted_filter_text() {
        let mut doc = plan();
        doc["clips"][2]["transition"] = json!({"type":"fade","frames":14});
        assert!(layout(&doc).is_err()); // The third clip would have no clean frame.
        doc["clips"][2]["transition"] = json!({"type":"fade;movie=local.mp4","frames":3});
        assert!(layout(&doc).is_err());
        doc["clips"][2]["transition"] = json!({"type":"fade","frames":2,"filter":"ignored"});
        assert!(layout(&doc).is_err());
        doc["clips"][2]["transition"] = json!("cut");
        doc["clips"][0]["transition"] = json!({"type":"fade","frames":2});
        assert!(layout(&doc).is_err());
        let mut linked = plan();
        linked["clips"][0]["source"] = json!("https://example.test/movie.mp4");
        assert!(layout(&linked).is_err());
    }

    #[test]
    fn audio_is_sample_aligned_and_never_becomes_a_filter() {
        let mut doc = plan();
        doc["fps"] = json!(29);
        doc["audio"] = json!(["音频 A.wav",{"source":"fx.wav","start_frame":18,
            "fade_in_frames":2,"fade_out_frames":2,"end_frame":22,"gain_db":-6}]);
        let edit = Edit::parse(&doc).unwrap();
        assert_eq!(edit.tracks.len(), 2);
        assert_eq!(edit.samples(29), 48_000);
        assert_eq!(edit.samples(58), 96_000);
        doc["audio"][1]["end_frame"] = json!(21);
        assert!(layout(&doc).is_err());
        for s in [
            "https://example.test/a.wav",
            "file:secret.wav",
            "//server/a.wav",
            "pipe:0",
            "concat:a|b",
        ] {
            doc["audio"] = json!(s);
            assert!(layout(&doc).is_err());
        }
        doc["audio"] = json!({"source":"a.wav","gain_db":"0dB,volume=10"});
        assert!(layout(&doc).is_err());
    }
}
