//! Cache only pre-calibration, pre-padding samples. Edges shared between
//! changed and unchanged charts are always reconciled together.
use super::*;
use sha2::{Digest, Sha256};

pub(super) struct Cache {
    key: String,
    specs: Vec<Value>,
    old: Vec<u8>,
    valid: Vec<bool>,
    pub layout: Option<(Vec<[Vec2; 3]>, Value)>,
}
const STRIDE: usize = 11;
impl Cache {
    pub fn open(
        cfg: &Value,
        previous: Option<&Path>,
        data: &[u8],
        mats: &[Material],
        faces: usize,
        size: usize,
        finish_report: &Value,
    ) -> Result<Option<Self>> {
        let enabled = cfg
            .get("cache")
            .map_or(Some(previous.is_some()), Value::as_bool)
            .ok_or("cache must be boolean")?;
        if !enabled {
            if previous.is_some() {
                return Err("--previous conflicts with cache false".into());
            }
            return Ok(None);
        }
        if cfg.get("finish").is_none()
            || cfg.get("views").is_some()
            || cfg.get("materials").is_some()
        {
            return Err("surface cache requires finish without external views or maps".into());
        }
        let mut plan = cfg.clone();
        for name in ["finish", "cache", "export_views", "compression"] {
            plan.as_object_mut().unwrap().remove(name);
        }
        let mut digest = Sha256::new();
        digest.update(b"tuligo-surface-v3");
        digest.update(Sha256::digest(data));
        digest.update(plan.to_string());
        for m in mats {
            digest.update([m.selected as u8]);
        }
        let key = format!("{:x}", digest.finalize());
        let specs: Vec<_> = mats
            .iter()
            .map(|m| {
                let mut v = cfg["finish"].get(&m.name).cloned().unwrap_or(json!({}));
                if let Some(obj) = v.as_object_mut() {
                    obj.remove("swatch");
                    obj.remove("region");
                    if let Some(key) = finish_report[&m.name].get("detail_sha256") {
                        obj.insert("detail_sha256".into(), key.clone());
                    }
                }
                v
            })
            .collect();
        let mut old = Vec::new();
        let mut layout = None;
        let pixels = size * size * STRIDE;
        let expected = pixels + faces * 24;
        let mut valid = vec![false; mats.len()];
        if let Some(dir) = previous {
            let meta = parse(
                &fs::read(dir.join("surface.json"))
                    .map_err(|e| format!("expected previous bake with cache enabled: {e}"))?,
            )?;
            let file = dir.join("surface.bin");
            if meta["key"] == key && file.metadata().is_ok_and(|m| m.len() == expected as u64) {
                let bytes = fs::read(file).map_err(error)?;
                if meta["sha256"] == fingerprint(&key, &meta["specs"], &bytes)
                    && bytes.len() == expected
                {
                    let uv: Vec<[Vec2; 3]> = bytes[pixels..]
                        .chunks_exact(24)
                        .map(|t| {
                            let f = |i: usize| f32::from_le_bytes(t[i..i + 4].try_into().unwrap());
                            std::array::from_fn(|i| Vec2::new(f(i * 8), f(i * 8 + 4)))
                        })
                        .collect();
                    if uv
                        .iter()
                        .flatten()
                        .any(|p| !p.is_finite() || p.min_element() < 0. || p.max_element() > 1.)
                    {
                        return Err("invalid cached UV coordinate".into());
                    }
                    layout = Some((uv, meta["layout"].clone()));
                    for (i, spec) in specs.iter().enumerate() {
                        valid[i] = meta["specs"][i] == *spec;
                    }
                    old = bytes;
                }
            }
        }
        Ok(Some(Self {
            layout,
            key,
            specs,
            old,
            valid,
        }))
    }
    pub fn sample(&self, i: usize, mat: usize) -> Option<Pixel> {
        if !self.valid[mat] {
            return None;
        }
        let a = &self.old[i * STRIDE..][..STRIDE];
        Some(Pixel {
            color: [a[0], a[1], a[2]],
            mr: [a[3], a[4], a[5]],
            normal: [a[6], a[7], a[8]],
            dirs: a[9],
            edited: a[10] != 0,
        })
    }
    pub fn store(
        mut self,
        out: &Path,
        img: &[Pixel],
        mats: &[Material],
        uv: &[[Vec2; 3]],
        layout: &Value,
    ) -> Result<Value> {
        let reused_layout = !self.old.is_empty();
        self.old.clear();
        self.old.reserve(img.len() * STRIDE + uv.len() * 24);
        for p in img {
            self.old.extend_from_slice(&p.color);
            self.old.extend_from_slice(&p.mr);
            self.old.extend_from_slice(&p.normal);
            self.old.extend_from_slice(&[p.dirs, u8::from(p.edited)]);
        }
        for v in uv.iter().flatten() {
            self.old.extend_from_slice(&v.x.to_le_bytes());
            self.old.extend_from_slice(&v.y.to_le_bytes());
        }
        let hash = fingerprint(&self.key, &json!(self.specs), &self.old);
        save(out.join("surface.bin"), &self.old)?;
        save_json(
            &out.join("surface.json"),
            &json!({"key":self.key,"sha256":hash,"specs":self.specs,"layout":layout}),
        )?;
        let names = |flag| {
            mats.iter()
                .enumerate()
                .filter(|(i, m)| m.selected && self.valid[*i] == flag)
                .map(|(_, m)| m.name.as_str())
                .collect::<Vec<_>>()
        };
        Ok(
            json!({"layout_reused":reused_layout,"reused":names(true),"shaded":names(false),"bytes":self.old.len()}),
        )
    }
}

fn fingerprint(key: &str, specs: &Value, data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(key);
    h.update(specs.to_string());
    h.update(data);
    format!("{:x}", h.finalize())
}
