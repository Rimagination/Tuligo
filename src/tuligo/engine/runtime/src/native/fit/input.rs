//! Read references once. Treat camera calibration and every target pixel as immutable.
use super::*;
use sha2::{Digest, Sha256};

pub(super) fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub(super) fn object(root: &Path, spec: &Value) -> Result<Value> {
    if spec.is_object() {
        return Ok(spec.clone());
    }
    let path = root.join(spec.as_str().ok_or("expected JSON object or path")?);
    parse(&fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?)
}

fn mask(
    path: &Path,
    mode: &str,
    cut: u8,
    limit: usize,
) -> Result<(Vec<u8>, usize, usize, String, String)> {
    // Check dimensions before allocating or decoding the image.
    if fs::metadata(path).map_err(error)?.len() > 128 * 1024 * 1024 {
        return Err("reference file exceeds 128 MiB".into());
    }
    let bytes = fs::read(path).map_err(error)?;
    let format = image::guess_format(&bytes).map_err(error)?;
    if !matches!(format, image::ImageFormat::Png | image::ImageFormat::Jpeg) {
        return Err("use a PNG or JPEG reference".into());
    }
    let reader = image::io::Reader::with_format(std::io::Cursor::new(&bytes), format);
    let (w, h) = reader.into_dimensions().map_err(error)?;
    let (w, h) = (w as usize, h as usize);
    if w < 2 || h < 2 || w > 8192 || h > 8192 || w * h > limit {
        return Err("reference must be 2..8192 px per side and fit the 24 MP total budget".into());
    }
    let img = image::load_from_memory_with_format(&bytes, format)
        .map_err(error)?
        .to_rgba8();
    let mode = match mode {
        "auto" if img.pixels().any(|p| p[3] < cut) => "alpha",
        "auto" => "border",
        "light" | "dark" | "alpha" | "border" => mode,
        _ => return Err("expected mode light, dark, alpha, border or auto".into()),
    };
    let mut bg = [0u8; 3];
    if mode == "border" {
        for c in 0..3 {
            let mut rim = Vec::with_capacity(2 * w + 2 * h);
            for x in 0..w {
                for y in [0, h - 1] {
                    rim.push(img[(x as u32, y as u32)][c]);
                }
            }
            for y in 1..h - 1 {
                for x in [0, w - 1] {
                    rim.push(img[(x as u32, y as u32)][c]);
                }
            }
            rim.sort_unstable();
            bg[c] = rim[rim.len() / 2];
        }
    }
    let fg: Vec<u8> = img
        .pixels()
        .map(|p| {
            let luma = (54 * p[0] as u32 + 183 * p[1] as u32 + 19 * p[2] as u32 + 128) / 256;
            u8::from(match mode {
                "alpha" => p[3] >= cut,
                "light" => luma >= cut as u32,
                "dark" => luma < cut as u32,
                _ => (0..3).any(|c| p[c].abs_diff(bg[c]) >= cut),
            })
        })
        .collect();
    if !fg.contains(&0) || !fg.contains(&1) {
        return Err("empty or full mask: check foreground mode and threshold".into());
    }
    Ok((fg, w, h, digest(&bytes), mode.to_string()))
}

pub(super) fn views(cfg: &Value, root: &Path) -> Result<Vec<View>> {
    let rows = cfg["views"]
        .as_array()
        .filter(|a| (1..=16).contains(&a.len()))
        .ok_or("expected 1..16 fixed views")?;
    let mut names = HashSet::new();
    let mut remaining = 24_000_000;
    let mut seen_masks = HashMap::new();
    let mut result = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        fields(
            row,
            &[
                "name",
                "shot",
                "mask",
                "image",
                "reference",
                "mode",
                "threshold",
                "holdout",
                "min_iou",
                "foreground",
                "background",
                "regions",
                "landmarks",
                "visible",
            ],
        )?;
        let name = if row.get("name").is_some() {
            text(row, "name")?.to_string()
        } else {
            format!("view-{}", i + 1)
        };
        if !names.insert(name.clone()) {
            return Err(format!("duplicate view {name}"));
        }
        let holdout = row
            .get("holdout")
            .map_or(Ok(false), |v| v.as_bool().ok_or("holdout must be boolean"))?;
        let keys: Vec<_> = ["mask", "image", "reference"]
            .into_iter()
            .filter(|k| row.get(k).is_some())
            .collect();
        if keys.len() != 1 {
            return Err(format!(
                "{name}: supply exactly one mask, image or reference"
            ));
        }
        let source = root.join(text(row, keys[0])?);
        let legacy = keys[0] == "reference" && source.is_dir();
        let mut meta = Value::Null;
        let file = if legacy {
            meta = parse(&fs::read(source.join("reference.json")).map_err(error)?)?;
            if row.get("mode").is_some() || row.get("threshold").is_some() {
                return Err("locked mask cannot be rethresholded".into());
            }
            source.join("mask.png")
        } else {
            source
        };
        let default = if legacy || keys[0] == "mask" {
            "light"
        } else {
            "auto"
        };
        let mode = row.get("mode").map_or(Ok(default), |_| text(row, "mode"))?;
        let cut = integer(row, "threshold", 128, 1, 255)? as u8;
        let (target, w, h, hash, mode) = mask(&file, mode, cut, remaining)
            .map_err(|e| format!("{name} ({}): {e}", file.display()))?;
        remaining -= w * h;
        if legacy && (meta["mask_sha256"] != hash || meta["size"] != json!([w, h])) {
            return Err(format!(
                "{name}: legacy mask hash or dimensions differ from reference.json"
            ));
        }
        let shot = if let Some(raw) = row.get("shot") {
            let camera = object(root, raw)?;
            if !meta["shot"].is_null() && meta["shot"] != camera {
                return Err(format!("{name}: cannot override locked shot"));
            }
            camera
        } else {
            meta["shot"].clone()
        };
        let camera = project::Camera::new(&shot, w, h).map_err(|e| format!("{name}: {e}"))?;
        // A second projection of a symmetric subject may use identical pixels.
        // An identical image and identical camera cannot be a holdout split.
        let key = (digest(&target), camera.key());
        if seen_masks
            .insert(key, holdout)
            .is_some_and(|old| old != holdout)
        {
            return Err(format!(
                "{name}: training and holdout share a mask and camera"
            ));
        }
        let minimum = field(row, "min_iou", 0.)?;
        if !(0.0..=1.).contains(&minimum) {
            return Err(format!("invalid min_iou in {name}"));
        }
        let checks = score::Checks::load(row, w, h, &target).map_err(|e| format!("{name}: {e}"))?;
        let source =
            json!({"file":file,"sha256":hash,"size":[w,h],"mode":mode,"threshold":cut,"shot":shot});
        result.push(View {
            name,
            w,
            h,
            camera,
            source,
            holdout,
            minimum,
            checks,
            target,
        });
    }
    if result.iter().all(|v| v.holdout) {
        return Err("expected at least one training view".into());
    }
    Ok(result)
}

pub(super) struct Slot {
    pub index: usize,
    pub part: String,
    pub path: Value,
    pub pointer: String,
    pub min: f64,
    pub max: f64,
    pub step: f64,
}
impl Slot {
    pub fn value(&self, recipe: &Value) -> Result<f64> {
        number(
            recipe
                .pointer(&self.pointer)
                .ok_or("missing adjustable field")?,
        )
    }
    pub fn set(&self, recipe: &mut Value, value: f64) -> Result<()> {
        *recipe
            .pointer_mut(&self.pointer)
            .ok_or("missing adjustable field")? = json!(value);
        Ok(())
    }
}
pub(super) fn slots(cfg: &Value, recipe: &Value) -> Result<Vec<Slot>> {
    let specs = items(cfg, "adjust")?;
    if specs.len() > 64 {
        return Err("use at most 64 adjustable fields".into());
    }
    let parts = recipe["parts"].as_array().ok_or("recipe needs parts")?;
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for s in specs {
        fields(s, &["part", "path", "min", "max", "step"])?;
        let part = text(s, "part")?;
        let matching: Vec<_> = parts
            .iter()
            .enumerate()
            .filter(|(_, p)| p["name"] == part)
            .collect();
        if matching.len() != 1 {
            return Err(format!("unknown or duplicate part {part}"));
        }
        let (index, mut node) = matching[0];
        let path = items(s, "path")?;
        if !matches!(
            path.first().and_then(Value::as_str),
            Some("params" | "origin" | "rotation_deg" | "array" | "attach")
        ) {
            return Err(format!("{part}: adjust continuous geometry fields only"));
        }
        let mut pointer = format!("/parts/{index}");
        for token in path {
            if let Some(k) = token.as_str() {
                if !node.is_object()
                    || matches!(
                        k,
                        "count" | "segments" | "steps" | "subdivisions" | "parent" | "of"
                    )
                    || k.contains(['~', '/'])
                {
                    return Err(format!("invalid or discrete adjustable field {k}"));
                }
                node = node
                    .get(k)
                    .ok_or_else(|| format!("{part}: unknown property {k}"))?;
                pointer.push('/');
                pointer.push_str(k);
            } else {
                let i = token
                    .as_u64()
                    .and_then(|i| usize::try_from(i).ok())
                    .ok_or("invalid array index")?;
                node = node.get(i).ok_or("invalid array index")?;
                pointer.push_str(&format!("/{i}"));
            }
        }
        if !seen.insert(pointer.clone()) {
            return Err(format!("duplicate parameter {pointer}"));
        }
        let (min, max, step) = (number(&s["min"])?, number(&s["max"])?, number(&s["step"])?);
        let value = number(node)?;
        if min >= max || !(min..=max).contains(&value) || step <= 0. || !(max - min).is_finite() {
            return Err(format!(
                "{pointer}: use positive step and finite bounds enclosing the initial value"
            ));
        }
        result.push(Slot {
            index,
            part: part.into(),
            path: s["path"].clone(),
            pointer,
            min,
            max,
            step,
        });
    }
    Ok(result)
}
