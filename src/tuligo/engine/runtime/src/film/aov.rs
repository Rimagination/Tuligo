//! A single-part OpenEXR master. Data channels stay out of display transforms.
//! Store the exact internal range separately so readback avoids a second rounding.
use super::{Layers, Linear};
use exr::prelude::*;
use glam::Vec3;
use serde_json::{json, Value};
use std::{fs, path::Path, time::Instant};

pub(crate) struct Passes(Vec<AnyChannel<FlatSamples>>);

pub(crate) fn capture(p: &Layers) -> Passes {
    let mut data = Vec::new();
    for (labels, pixels, half) in [
        (["noisy.R", "noisy.G", "noisy.B"], &p.0, false),
        (["normal.X", "normal.Y", "normal.Z"], &p.2, true),
        (["albedo.R", "albedo.G", "albedo.B"], &p.3, true),
    ] {
        for (k, label) in labels.into_iter().enumerate() {
            let samples = if half {
                FlatSamples::F16(pixels.iter().map(|p| f16::from_f32(p[k])).collect())
            } else {
                FlatSamples::F32(pixels.iter().map(|p| p[k]).collect())
            };
            data.push(AnyChannel::new(label, samples));
        }
    }
    Passes(data)
}
pub(crate) fn write(
    base: &str,
    w: usize,
    h: usize,
    image: &Linear,
    Passes(mut data): Passes,
    scale: f32,
) -> Result<()> {
    for (k, label) in ["R", "G", "B"].into_iter().enumerate() {
        data.push(AnyChannel::new(
            label,
            FlatSamples::F32(image.pixels.iter().map(|p| p[k]).collect()),
        ));
    }
    data.push(AnyChannel::new(
        "Z",
        FlatSamples::F32(
            image
                .depth
                .iter()
                .map(|&d| {
                    if d == 20000. {
                        f32::INFINITY
                    } else {
                        d / scale
                    }
                })
                .collect(),
        ),
    ));
    data.push(AnyChannel::new(
        "waterframe.depth",
        FlatSamples::F32(image.depth.clone()),
    ));
    let mut attributes = LayerAttributes::default();
    attributes.comments=Some(Text::from("Waterframe v1. Linear RGB before lens and tone. Z is radial range in metres. normal and albedo are denoiser guides."));
    let layer = Layer::new(
        (w, h),
        attributes,
        Encoding::FAST_LOSSLESS,
        AnyChannels::sort(data.into()),
    );
    Image::from_layer(layer)
        .write()
        .to_file(format!("{base}.exr"))
}

fn load(path: &Path, w: usize, h: usize) -> Result<Linear> {
    use std::io::Seek;
    let mut file = fs::File::open(path)?;
    let meta = MetaData::read_from_unbuffered(&mut file, true)?;
    if meta.headers.len() != 1
        || meta.headers[0].layer_size != Vec2(w, h)
        || meta.headers[0].channels.list.len() != 14
    {
        return Err(Error::Invalid("Unexpected Waterframe frame format".into()));
    }
    file.rewind()?;
    let frame = read()
        .no_deep_data()
        .largest_resolution_level()
        .specific_channels()
        .required("R")
        .required("G")
        .required("B")
        .required("waterframe.depth")
        .collect_pixels(
            |_, _| Linear {
                pixels: vec![Vec3::ZERO; w * h],
                depth: vec![0.; w * h],
            },
            move |out, pos, (r, g, b, d): (f32, f32, f32, f32)| {
                let i = pos.y() * w + pos.x();
                out.pixels[i] = Vec3::new(r, g, b);
                out.depth[i] = d;
            },
        )
        .first_valid_layer()
        .all_attributes()
        .pedantic()
        .from_unbuffered(file)?;
    Ok(frame.layer_data.channel_data.pixels)
}

fn update(art: &mut Value, changes: &Value) -> std::result::Result<(), String> {
    let dst = art.as_object_mut().ok_or("Invalid saved art")?;
    for (key, val) in changes.as_object().ok_or("Expected post settings object")? {
        if !super::KEYS.contains(&key.as_str())
            || !val.as_f64().is_some_and(|v| (v as f32).is_finite())
        {
            return Err(format!("Expected numeric post setting, found {key}. Scene, light and camera changes need a new trace."));
        }
        dst.insert(key.clone(), val.clone());
    }
    Ok(())
}

pub(crate) fn develop(
    dir: &Path,
    changes: Value,
    output: &Path,
) -> std::result::Result<Value, String> {
    let start = Instant::now();
    let json_file = |file: &str| -> std::result::Result<Value, String> {
        serde_json::from_slice(&fs::read(dir.join(file)).map_err(|e| format!("{file}: {e}"))?)
            .map_err(|e| e.to_string())
    };
    if !output
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("png"))
    {
        return Err("Use a new .png output".into());
    }
    let m = json_file("manifest.json")?;
    if m["exr"]["schema"] != 1 || m["frames"] != 1 {
        return Err("Expected output from trace --exr".into());
    }
    let size = |k: &str| {
        m[k].as_u64()
            .filter(|v| (64..=8192).contains(v))
            .map(|v| v as usize)
            .ok_or("Invalid dimensions")
    };
    let (w, h) = (size("width")?, size("height")?);
    if w * h > 40_000_000 {
        return Err("Frame too large".into());
    }
    let mut art = json_file("art.json")?;
    update(&mut art, &changes)?;
    let shot = json_file("frames/000000-view.json")?;
    let camera =
        crate::native::checked_camera(&json!({"shot":shot}), [[0.; 3]; 2], h as f64 / w as f64)?;
    let master = dir.join("frames/000000.exr");
    if m["exr"]["bytes"].as_u64() != Some(master.metadata().map_err(|e| e.to_string())?.len()) {
        return Err("Saved EXR size does not match the manifest".into());
    }
    let scale = art["ray_scale"].as_f64().unwrap_or(1.) as f32;
    if !scale.is_finite() || scale <= 0. {
        return Err("Invalid saved ray scale".into());
    }
    let (trace, mut post) = super::split(art);
    post.lens = super::Focus::scaled(&camera, scale);
    post.motion = super::Shutter::scaled(&camera, scale);
    post.water_lights(w, h, &camera, &trace);
    let right = camera["sun_from_right"].as_bool().unwrap_or(false);
    let linear = load(&master, w, h).map_err(|e| e.to_string())?;
    let loaded = start.elapsed().as_secs_f64();
    super::finish_to(
        w,
        h,
        &linear,
        &post,
        &mut super::Workspace::default(),
        &mut super::Stats::default(),
        right,
        output,
        true,
    )
    .map_err(|e| e.to_string())?;
    let (width, height) = ::image::image_dimensions(output).map_err(|e| e.to_string())?;
    Ok(
        json!({"png":output,"width":width,"height":height,"traced_pixels":0,
        "read_s":loaded,"elapsed_s":start.elapsed().as_secs_f64(),"delivery_allowed":false}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn film_master_exact_reuse() {
        let base = std::env::temp_dir().join(format!("tuligo-exr-{}", std::process::id()));
        let raw = vec![Vec3::new(0.00011, 0.75, 19.314159); 15];
        let original = Linear {
            pixels: raw.clone(),
            depth: (0..15).map(|i| 0.3745 * i as f32 + 1.).collect(),
        };
        let passes = capture(&(raw.clone(), vec![], raw.clone(), raw));
        write(base.to_str().unwrap(), 5, 3, &original, passes, 16.).unwrap();
        let path = base.with_extension("exr");
        let saved = load(&path, 5, 3).unwrap();
        assert_eq!(original.depth, saved.depth);
        assert_eq!(original.pixels, saved.pixels);
        assert!(load(&path, 3, 5).is_err());
        fs::remove_file(path).unwrap();
        assert!(update(&mut json!({}), &json!({"direct":5})).is_err());
        assert!(update(&mut json!({}), &json!({"exposure":1.3})).is_ok());
    }
}
