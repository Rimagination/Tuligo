//! Procedural PBR layers in world metres. A single field controls correlated
//! changes in pigment, gloss and relief. Only the final normal uses atlas UVs.
use super::paint::Sample;
use super::*;

mod creases;
mod fit;
#[cfg(test)]
mod tests;
pub(super) struct Set {
    pub layers: Vec<Option<Finish>>,
    targets: Vec<Option<fit::Histogram>>,
    creases: creases::Creases,
    pub report: Value,
}
impl Set {
    pub fn load(
        cfg: &Value,
        mats: &[Material],
        tris: &[Tri],
        root: &Path,
        lib: &mut paint::Library,
        mapped: impl Fn(usize) -> bool,
    ) -> Result<Self> {
        let mut layers = Vec::new();
        let mut targets = Vec::new();
        let mut report = json!({});
        let settings = &cfg["finish"];
        if cfg.get("finish").is_some() && settings != "auto" {
            let names: Vec<_> = mats
                .iter()
                .filter(|m| m.selected)
                .map(|m| m.name.as_str())
                .collect();
            fields(settings, &names)?;
        }
        let mut floors = vec![f32::INFINITY; mats.len()];
        if cfg.get("finish").is_some() {
            for t in tris {
                for p in t.p {
                    floors[t.mat] = floors[t.mat].min(p.z)
                }
            }
        }
        for (id, m) in mats.iter().enumerate() {
            let entry = settings.get(&m.name);
            if !m.selected || settings.is_null() || entry == Some(&Value::Bool(false)) || mapped(id)
            {
                if mapped(id) && entry.is_some_and(|v| v != false) {
                    return Err(format!(
                        "{} already has maps, exclude the slot or remove its finish override",
                        m.name
                    ));
                }
                layers.push(None);
                targets.push(None);
                continue;
            }
            if report.get(&m.name).is_some() {
                return Err(format!("ambiguous finish name {}", m.name));
            }
            let default = json!({});
            let spec = entry.unwrap_or(&default);
            let mut f = Finish::parse(m, spec, floors[id])
                .map_err(|e| format!("finish {}: {e}", m.name))?;
            report[&m.name] = json!({"kind":f.kind(),"scale_m":f.scale,"variation":f.variation,"roughness":f.rough,"metallic":f.metal});
            if let Some(detail) = spec.get("detail") {
                let d = paint::Detail::load(detail, root, lib)
                    .map_err(|e| format!("detail {}: {e}", m.name))?;
                report[&m.name]["detail_sha256"] = json!(d.digest);
                f.detail = Some(d);
            }
            let swatch = if let Some(path) = spec.get("swatch") {
                if cfg.get("views").is_some() {
                    return Err("swatch fitting cannot recolor projected views".into());
                }
                let tex = lib.get(root, path)?;
                Some(fit::Histogram::reference(&tex, spec.get("region"))?)
            } else {
                None
            };
            layers.push(Some(f));
            targets.push(swatch);
        }
        let creases = if layers.iter().flatten().any(Finish::weathered) {
            creases::Creases::new(tris, |id| {
                layers[id].as_ref().is_some_and(Finish::weathered)
            })
        } else {
            Default::default()
        };
        Ok(Self {
            creases,
            layers,
            targets,
            report,
        })
    }

    pub fn edge_count(&self) -> usize {
        self.creases.count
    }

    pub fn shade(&self, f: &Finish, group: usize, p: Vec3, n: Vec3, exposed: bool) -> Sample {
        let mask = if f.weathered() {
            self.creases.sample(group, p, f.width)
        } else {
            Vec2::ZERO
        };
        f.shade(p, n, mask, exposed)
    }

    pub fn calibrate(
        &mut self,
        img: &mut [Pixel],
        hits: &[Hit],
        tris: &[Tri],
        mats: &[Material],
    ) -> Result<()> {
        if self.targets.iter().all(Option::is_none) {
            return Ok(());
        }
        let mut source: Vec<_> = self
            .targets
            .iter()
            .map(|t| t.as_ref().map(|_| fit::Histogram::new()))
            .collect();
        for (p, h) in img.iter().zip(hits) {
            if h.face != EMPTY {
                if let Some(a) = &mut source[tris[h.face as usize].mat] {
                    a.add(p.color)
                }
            }
        }
        let mut tables = Vec::new();
        for (id, hist) in source.iter().enumerate() {
            let table = if let (Some(hist), Some(target)) = (hist, &self.targets[id]) {
                let (table, metrics) = hist.fit(target)?;
                self.report[&mats[id].name]["fit"] = metrics;
                Some(table)
            } else {
                None
            };
            tables.push(table);
        }
        for (p, h) in img.iter_mut().zip(hits) {
            if h.face == EMPTY {
                continue;
            }
            if let Some(table) = &tables[tris[h.face as usize].mat] {
                for i in 0..3 {
                    p.color[i] = table[i][p.color[i] as usize]
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Glaze,
    Metal,
    Stone,
    Wood,
    Fabric,
    Matte,
}
impl Kind {
    fn infer(m: &Material) -> Self {
        let label = m.name.to_lowercase();
        let has = |words: &[&str]| words.iter().any(|s| label.contains(s));
        if has(&["wood", "oak", "walnut", "timber", "木"]) {
            Self::Wood
        } else if has(&[
            "linen", "fabric", "cloth", "velvet", "weave", "cotton", "布", "织",
        ]) {
            Self::Fabric
        } else if has(&[
            "glaze",
            "ceramic",
            "enamel",
            "porcelain",
            "stoneware",
            "陶",
            "瓷",
            "釉",
        ]) {
            Self::Glaze
        } else if has(&[
            "marble",
            "concrete",
            "plaster",
            "granite",
            "stone",
            "brick",
            "石",
            "混凝土",
        ]) {
            Self::Stone
        } else if has(&[
            "metal", "brass", "steel", "bronze", "copper", "chrome", "iron", "铜", "钢", "铝",
        ]) || m.metal > 0.6
        {
            Self::Metal
        } else if m.rough < 0.4 {
            Self::Glaze
        } else {
            Self::Matte
        }
    }
}

pub(super) struct Finish {
    kind: Kind,
    scale: f32,
    variation: f32,
    relief: f32,
    dust: f32,
    foot: f32,
    seed: u32,
    floor: f32,
    rough: f32,
    metal: f32,
    color: Vec3,
    detail: Option<paint::Detail>,
    detail_mix: f32,
    wear: f32,
    grime: f32,
    width: f32,
}

// Continuous value noise and its analytic derivative. No texture seams at axis
// changes and no need for extra samples when computing a bump normal.
fn field(p: Vec3, seed: u32) -> (f32, Vec3) {
    let cell = p.floor();
    let i = cell.as_ivec3().as_uvec3();
    let t = p - cell;
    let q = t * t * (Vec3::splat(3.) - t * 2.);
    let dq = 6. * t * (Vec3::ONE - t);
    let hash = |x: u32, y: u32, z: u32| {
        let mut v = (i.x.wrapping_add(x)).wrapping_mul(1597334677)
            ^ (i.y.wrapping_add(y)).wrapping_mul(3812015801)
            ^ (i.z.wrapping_add(z)).wrapping_mul(2798796415)
            ^ seed;
        v = (v ^ (v >> 16)).wrapping_mul(0x7feb352d);
        v = (v ^ (v >> 15)).wrapping_mul(0x846ca68b);
        ((v ^ (v >> 16)) >> 8) as f32 * (2. / 16777216.) - 1.
    };
    let row = |y, z| {
        let a = hash(0, y, z);
        let d = hash(1, y, z) - a;
        Vec3::new(a + d * q.x, d * dq.x, 0.)
    };
    let plane = |z| {
        let a = row(0, z);
        let b = row(1, z);
        let mut c = a.lerp(b, q.y);
        c.z = (b.x - a.x) * dq.y;
        c
    };
    let a = plane(0);
    let b = plane(1);
    let v = a.lerp(b, q.z);
    (v.x, Vec3::new(v.y, v.z, (b.x - a.x) * dq.z))
}

impl Finish {
    pub fn parse(m: &Material, cfg: &Value, floor: f32) -> Result<Self> {
        fields(
            cfg,
            &[
                "kind",
                "scale_m",
                "variation",
                "relief",
                "dust",
                "foot_m",
                "seed",
                "roughness",
                "metallic",
                "color",
                "swatch",
                "region",
                "detail",
                "detail_mix",
                "wear",
                "grime",
                "edge_m",
            ],
        )?;
        if cfg.get("region").is_some() && cfg.get("swatch").is_none() {
            return Err("region requires swatch".into());
        }
        if cfg.get("detail_mix").is_some() && cfg.get("detail").is_none() {
            return Err("detail_mix requires detail maps".into());
        }
        let kind = match cfg.get("kind").map(Value::as_str) {
            None | Some(Some("auto")) => Kind::infer(m),
            Some(Some("wood")) => Kind::Wood,
            Some(Some("metal")) => Kind::Metal,
            Some(Some("stone")) => Kind::Stone,
            Some(Some("glaze")) => Kind::Glaze,
            Some(Some("fabric")) => Kind::Fabric,
            Some(Some("matte")) => Kind::Matte,
            _ => {
                return Err(
                    "finish kind must be auto, wood, metal, stone, glaze, fabric or matte".into(),
                )
            }
        };
        let (scale, variation, relief) = match kind {
            Kind::Glaze => (0.034, 0.29, 0.033),
            Kind::Metal => (0.055, 0.19, 0.034),
            Kind::Stone => (0.18, 0.46, 0.12),
            Kind::Wood => (0.14, 0.72, 0.075),
            Kind::Fabric => (0.09, 0.41, 0.15),
            Kind::Matte => (0.1, 0.13, 0.045),
        };
        let seed = cfg
            .get("seed")
            .map_or(Some(17), Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .ok_or("expected unsigned 32-bit finish seed")?;
        let color = if let Some(c) = cfg.get("color") {
            let rgb: [f32; 3] = serde_json::from_value(c.clone()).map_err(error)?;
            if !rgb.iter().all(|v| (0.0..=1.0).contains(v)) {
                return Err("finish color must be sRGB in 0..1".into());
            }
            Vec3::from_array(rgb.map(|v| {
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            }))
        } else {
            m.color
        };
        let scale = num(cfg, "scale_m", scale, 0.001, 1000.)?;
        Ok(Self {
            kind,
            detail: None,
            detail_mix: num(cfg, "detail_mix", 0.65, 0., 1.)?,
            wear: num(cfg, "wear", 0., 0., 1.)?,
            grime: num(cfg, "grime", 0., 0., 1.)?,
            width: num(
                cfg,
                "edge_m",
                (scale * 0.05).clamp(0.001, 0.025),
                0.00001,
                2.,
            )?,
            floor,
            seed,
            color,
            scale,
            variation: num(cfg, "variation", variation, 0., 2.)?,
            relief: num(cfg, "relief", relief, 0., 1.)?,
            dust: num(cfg, "dust", 0., 0., 1.)?,
            foot: num(cfg, "foot_m", 0., 0., 100.)?,
            rough: num(cfg, "roughness", m.rough, 0., 1.)?,
            metal: num(cfg, "metallic", m.metal, 0., 1.)?,
        })
    }
    pub fn kind(&self) -> String {
        format!("{:?}", self.kind).to_lowercase()
    }
    fn weathered(&self) -> bool {
        self.wear > 0. || self.grime > 0.
    }
    fn shade(&self, p: Vec3, n: Vec3, edges: Vec2, exposed: bool) -> Sample {
        let q = p / self.scale;
        let (cloud, grad) = field(q, self.seed);
        let (mid, _) = field(q * 4.31, self.seed ^ 914);
        let (grain, fine) = field(q * 13.2, self.seed ^ 271);
        let streak = match self.kind {
            Kind::Wood => {
                // Vary ring width while carrying pores along the long grain.
                let z = q.z * 0.18;
                let (bend, _) = field(Vec3::new(q.x, q.y, z) * 0.72, self.seed ^ 453);
                let x = q.x + 0.18 * bend + 0.032 * cloud;
                let y = q.y + 0.09 * bend + 0.018 * mid;
                let r = Vec2::new(x + 0.73, y - 0.58).length();
                let (ring, _) = field(Vec3::new(r * 7.3, z * 0.62, 0.1), self.seed ^ 727);
                let (fiber, g) = field(Vec3::new(x * 13., y * 12., z * 2.8), self.seed ^ 817);
                let (pore, _) = field(Vec3::new(x * 33., y * 33., z * 8.), self.seed ^ 239);
                (
                    0.57 * bend + 0.46 * ring + 0.47 * fiber + 0.13 * grain
                        - 1.45 * (pore - 0.27).max(0.),
                    g * Vec3::new(0.82, 0.82, 0.06) + fine * 0.21,
                )
            }
            Kind::Metal => {
                let (v, g) = field(q * Vec3::new(0.9, 1.1, 45.), self.seed ^ 591);
                (cloud * 0.28 + v + grain * 0.25, Vec3::Z * g.z + fine * 0.25)
            }
            Kind::Fabric => {
                // Blend warp/weft on the dominant planes so that sloped
                // cloth does not stretch into a single concentric pattern.
                let w = q * 172. + grad * 0.43 + Vec3::splat(0.55 * mid + grain * 0.28);
                let s = Vec3::new(w.x.sin(), w.y.sin(), w.z.sin());
                let c = Vec3::new(w.x.cos(), w.y.cos(), w.z.cos());
                let (warp, _) = field(q * Vec3::new(41., 2.4, 3.3), self.seed ^ 901);
                let (weft, _) = field(q * Vec3::new(3., 39., 4.2), self.seed ^ 69);
                let tangent = Vec3::ONE - n * n;
                let yarn = Vec3::new(0.53 + 0.24 * warp, 0.39 + 0.22 * weft, 0.47);
                let weave = tangent.dot(yarn * c);
                (
                    0.13 * cloud + 0.40 * weave + 0.33 * grain + 0.54 * warp + 0.36 * weft,
                    -s * yarn * tangent + fine * 0.54,
                )
            }
            Kind::Stone => (
                0.81 * cloud + 0.56 * mid + 0.42 * grain - 1.6 * (grain - 0.50).max(0.),
                fine * 0.64 + grad * 0.17,
            ),
            Kind::Glaze => (
                0.64 * cloud + 0.36 * mid + 0.47 * grain - 3.8 * (grain - 0.54).max(0.),
                fine * 0.67 + grad * 0.24,
            ),
            Kind::Matte => (0.53 * cloud + 0.47 * grain, fine * 0.67),
        };
        let mix = if self.detail.is_some() {
            self.detail_mix
        } else {
            0.
        };
        let tone = streak.0 * self.variation * (1. - 0.72 * mix);
        let dust = (self.dust
            * n.z.max(0.).powi(3)
            * (0.84 + cloud * 0.25 + grain * 0.14)
            * if exposed { 1. } else { 0.18 })
        .clamp(0., 1.);
        let soil = if self.foot > 0. {
            (1. - (p.z - self.floor) / self.foot + 0.22 * mid)
                .clamp(0., 1.)
                .powi(2)
        } else {
            0.
        };
        let mut sample = Sample {
            base: self.color * (1. + tone).max(0.),
            rough: self.rough - 0.19 * tone,
            metal: self.metal,
            slope: -streak.1 * self.relief * (1. - 0.55 * mix),
        };
        if let Some(detail) = &self.detail {
            detail.modulate(p, n, &mut sample, mix);
        }
        let patch = (0.77 + 0.53 * grain + 0.36 * mid + 0.21 * cloud).clamp(0., 1.);
        let wear = self.wear * edges.x * patch;
        let dirt = self.grime * edges.y * (0.66 + 0.34 * patch);
        let worn = if self.metal > 0.5 {
            Vec3::new(0.88, 0.72, 0.48)
        } else {
            sample.base.lerp(Vec3::new(0.67, 0.56, 0.4), 0.45)
        };
        sample.base = sample.base.lerp(worn, wear) * (1. - 0.58 * soil) * (1. - 0.76 * dirt);
        sample.base = sample
            .base
            .lerp(Vec3::new(0.51, 0.44, 0.34), dust)
            .clamp(Vec3::ZERO, Vec3::ONE);
        let rough = (sample.rough + 0.12 * soil + 0.32 * dirt - 0.25 * wear).clamp(0.045, 1.);
        sample.rough = rough + (0.9 - rough) * dust;
        sample.metal *= (1. - dust) * (1. - soil * 0.56) * (1. - dirt * 0.86);
        sample.slope *= 1. - wear * 0.7;
        sample
    }
}
