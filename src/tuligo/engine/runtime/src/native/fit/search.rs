//! Spatially independent parts contribute to a silhouette by binary union.
//! Keep one layer per adjustable part and one for all fixed parts. Never
//! render a holdout here. Occlusion, landmarks and coupled geometry use the
//! original whole-scene path because their effects cannot be composed this way.
use super::*;
use project::{Mesh, Projection};
use rayon::prelude::*;
type Layer = Vec<Projection>;

pub(super) struct Settings {
    strides: Vec<usize>,
    incremental: bool,
}
impl Settings {
    pub fn parse(plan: &Value) -> Result<Self> {
        let strides = match plan.get("pyramid") {
            None => vec![1],
            Some(_) => items(plan, "pyramid")?
                .iter()
                .map(|v| {
                    v.as_u64()
                        .filter(|n| matches!(n, 1 | 2 | 4 | 8))
                        .map(|n| n as usize)
                        .ok_or("use 8, 4, 2 or 1 in pyramid")
                })
                .collect::<std::result::Result<Vec<_>, _>>()?,
        };
        if strides.last() != Some(&1) || strides.windows(2).any(|x| x[0] <= x[1]) {
            return Err("pyramid must descend to 1".into());
        }
        let incremental = plan.get("incremental").map_or(Ok(true), |v| {
            v.as_bool().ok_or("incremental must be boolean")
        })?;
        Ok(Self {
            strides,
            incremental,
        })
    }

    // Always reserve the last round for unscreened full-resolution search,
    // even if the user asks for fewer rounds than levels.
    pub fn stride(&self, round: usize, rounds: usize) -> usize {
        let levels = rounds.min(self.strides.len());
        self.strides[self.strides.len() - levels + (round - 1) * levels / rounds]
    }
}

fn render(mesh: &Mesh, views: &[&View]) -> Result<Layer> {
    views
        .par_iter()
        .map(|v| mesh.raster(v).map_err(|e| format!("{}: {e}", v.name)))
        .collect()
}
fn merge(dst: &mut Layer, other: &Layer) {
    for (a, b) in dst.iter_mut().zip(other) {
        a.clipped |= b.clipped;
        for (x, y) in a.mask.iter_mut().zip(&b.mask) {
            *x |= *y;
        }
    }
}
fn evaluation(views: &[&View], layer: &Layer) -> Evaluation {
    let scores: Vec<_> = views
        .par_iter()
        .zip(layer)
        .map(|(v, p)| score::score(v, p))
        .collect();
    let loss = scores.iter().map(|s| s.loss).sum::<f64>() / scores.len() as f64;
    let mean_iou = scores.iter().map(|s| s.iou).sum::<f64>() / scores.len() as f64;
    Evaluation {
        scores,
        loss,
        mean_iou,
    }
}

fn isolated(recipe: &Value, parts: Vec<Value>) -> Result<Mesh> {
    if parts.len() == 1 && matches!(parts[0]["kind"].as_str(), Some("oval" | "organic")) {
        return Mesh::skin(&parts[0]);
    }
    let mut section = json!({"metres_per_unit":1,"parts":parts});
    if let Some(materials) = recipe.get("materials") {
        section["materials"] = materials.clone();
    }
    Mesh::read(&geometry::model(&section)?, None, false)
}

fn fallback(
    job: &Job,
    recipe: &Value,
    settings: &Settings,
    adjusted: usize,
) -> Result<Option<&'static str>> {
    if !settings.incremental {
        return Ok(Some("disabled"));
    }
    if adjusted == 0 {
        return Ok(Some("no_adjustments"));
    }
    if job.rules.is_some() {
        return Ok(Some("geometry_rules"));
    }
    let mut pixels = 0;
    for v in job.views.iter().filter(|v| !v.holdout) {
        if !v.checks.visible.is_empty() || !v.checks.landmarks.is_empty() {
            return Ok(Some("named_probes"));
        }
        pixels += v.w * v.h;
    }
    if pixels * (adjusted + 1) > 128 * 1024 * 1024 {
        return Ok(Some("layer_budget"));
    }
    if recipe.get("fusion").is_some()
        || !items(recipe, "contacts")?.is_empty()
        || !items(recipe, "soft_joins")?.is_empty()
        || items(recipe, "parts")?
            .iter()
            .any(|p| p.get("attach").is_some() || p["kind"] == "mirror")
    {
        return Ok(Some("linked_parts"));
    }
    Ok(None)
}

struct Cache {
    // With just one moving part, render directly over the fixed mask. Never
    // retain its old silhouette; it cannot be needed by a different part.
    single: bool,
    // A sorted list keeps union order deterministic; None is the fixed layer.
    layers: Vec<(Option<usize>, Layer)>,
}
impl Cache {
    fn new(recipe: &Value, adjusted: &HashSet<usize>, views: &[&View]) -> Result<Self> {
        let mut layers = Vec::new();
        let mut fixed = Vec::new();
        for (i, p) in items(recipe, "parts")?.iter().enumerate() {
            if adjusted.contains(&i) {
                if adjusted.len() > 1 {
                    layers.push((Some(i), render(&isolated(recipe, vec![p.clone()])?, views)?));
                }
            } else {
                fixed.push(p.clone());
            }
        }
        if !fixed.is_empty() {
            layers.push((None, render(&isolated(recipe, fixed)?, views)?));
        }
        Ok(Self {
            layers,
            single: adjusted.len() == 1,
        })
    }

    fn union_except(&self, index: usize) -> Option<Layer> {
        if self.single {
            return None;
        }
        let mut others = self
            .layers
            .iter()
            .filter(|(i, _)| *i != Some(index))
            .map(|(_, l)| l);
        let mut base = others.next()?.clone();
        for l in others {
            merge(&mut base, l);
        }
        Some(base)
    }
}

// Reference, selected model and fixed layers use exactly the same pixel
// centres as the reduced camera. No interpolated silhouettes or camera refit.
pub(super) fn sample(pixels: &[u8], w: usize, stride: usize) -> Vec<u8> {
    pixels
        .chunks_exact(w)
        .skip(stride / 2)
        .step_by(stride)
        .flat_map(|row| row.iter().skip(stride / 2).step_by(stride).copied())
        .collect()
}
pub(super) struct Reduced {
    pub view: View,
    stride: usize,
}
impl Reduced {
    pub fn new(v: &View, stride: usize) -> Option<Self> {
        if v.w.min(v.h) < stride * 8 {
            return None;
        }
        let target = sample(&v.target, v.w, stride);
        // A sampled mask may miss an entire thin structure.
        if !target.contains(&0) || !target.contains(&1) {
            return None;
        }
        let view = View {
            name: v.name.clone(),
            w: (v.w - stride / 2).div_ceil(stride),
            h: (v.h - stride / 2).div_ceil(stride),
            camera: v.camera.subsampled(stride),
            target,
            checks: score::Checks::default(),
            holdout: false,
            source: Value::Null,
            minimum: 0.,
        };
        Some(Self { view, stride })
    }
    fn iou(&self, mask: &[u8]) -> f64 {
        let mut common = 0usize;
        let mut union = 0usize;
        for (&x, &y) in self.view.target.iter().zip(mask) {
            common += (x & y) as usize;
            union += (x | y) as usize;
        }
        common as f64 / union as f64
    }
}

#[derive(Default)]
struct Stats {
    local: usize,
    reused: usize,
    whole: usize,
    screened: usize,
    skipped: usize,
    full: usize,
}

pub(super) struct Evaluator<'a> {
    job: &'a Job,
    views: Vec<&'a View>,
    cache: Option<Cache>,
    fallback: Option<&'static str>,
    selected: Layer,
    reduced: Vec<Option<Reduced>>,
    stats: Stats,
    parts: usize,
}
pub(super) struct Candidate {
    pub score: Evaluation,
    layer: Layer,
    combined: Layer,
}
impl<'a> Evaluator<'a> {
    pub fn new(
        job: &'a Job,
        recipe: &Value,
        slots: &[input::Slot],
        settings: &Settings,
        initial: &[u8],
    ) -> Result<(Self, Evaluation)> {
        let views: Vec<_> = job.views.iter().filter(|v| !v.holdout).collect();
        let selected = render(&job.mesh(initial)?, &views)?;
        let score = evaluation(&views, &selected);
        let adjusted = slots.iter().map(|s| s.index).collect::<HashSet<_>>();
        let fallback = fallback(job, recipe, settings, adjusted.len())?;
        let cache = if fallback.is_none() {
            Some(Cache::new(recipe, &adjusted, &views)?)
        } else {
            None
        };
        Ok((
            Self {
                job,
                views,
                cache,
                fallback,
                selected,
                reduced: Vec::new(),
                stats: Stats::default(),
                parts: items(recipe, "parts")?.len(),
            },
            score,
        ))
    }

    pub fn set_level(&mut self, stride: usize) {
        self.reduced = if stride == 1 {
            Vec::new()
        } else {
            self.views.iter().map(|v| Reduced::new(v, stride)).collect()
        };
    }
    pub fn base(&self, index: usize) -> Option<Layer> {
        self.cache.as_ref().and_then(|c| c.union_except(index))
    }
    pub fn try_part(
        &mut self,
        recipe: &Value,
        index: usize,
        base: Option<&Layer>,
        trial: &mut Value,
    ) -> Result<Option<Candidate>> {
        let mesh = if self.cache.is_some() {
            self.stats.local += 1;
            self.stats.reused += self.parts - 1;
            isolated(recipe, vec![recipe["parts"][index].clone()])?
        } else {
            self.stats.whole += 1;
            self.job.mesh(&geometry::model(recipe)?)?
        };
        let fixed = self
            .cache
            .as_ref()
            .filter(|c| c.single)
            .and_then(|c| c.layers.first())
            .map(|(_, l)| l);
        // A coarse pass can only discard a candidate. Accepting a move always
        // requires all original pixel, region, landmark and visibility checks.
        if self.reduced.iter().any(Option::is_some) {
            self.stats.screened += 1;
            for (i, level) in self.reduced.iter().enumerate() {
                let Some(r) = level else {
                    continue;
                };
                let w = self.views[i].w;
                let mut p = mesh.raster(&r.view)?;
                if let Some(base) = fixed.or(base) {
                    for (x, y) in p.mask.iter_mut().zip(sample(&base[i].mask, w, r.stride)) {
                        *x |= y;
                    }
                }
                let old = r.iou(&sample(&self.selected[i].mask, w, r.stride));
                let new = r.iou(&p.mask);
                // Allow small changes through; short or disjoint silhouettes
                // are particularly sensitive to coarse sampling.
                if old > 0. && new + 0.005 < old {
                    self.stats.skipped += 1;
                    trial["rejected"] = json!("coarse_screen");
                    trial["screen"] =
                        json!({"view":r.view.name,"before_iou":old,"candidate_iou":new});
                    return Ok(None);
                }
            }
        }
        self.stats.full += 1;
        let mut combined = match fixed {
            None => render(&mesh, &self.views)?,
            Some(layer) => self
                .views
                .par_iter()
                .zip(layer)
                .map(|(v, p)| {
                    mesh.raster_over(v, Some(p))
                        .map_err(|e| format!("{}: {e}", v.name))
                })
                .collect::<Result<Layer>>()?,
        };
        let layer = if let Some(base) = base {
            let active = combined.clone();
            merge(&mut combined, base);
            active
        } else {
            Vec::new()
        };
        let score = evaluation(&self.views, &combined);
        Ok(Some(Candidate {
            score,
            layer,
            combined,
        }))
    }
    pub fn accept(&mut self, index: usize, c: Candidate) -> Evaluation {
        if let Some(cache) = self.cache.as_mut().filter(|c| !c.single) {
            let (_, layer) = cache
                .layers
                .iter_mut()
                .find(|(i, _)| *i == Some(index))
                .unwrap();
            *layer = c.layer;
        }
        self.selected = c.combined;
        c.score
    }
    pub fn report(&self, settings: &Settings) -> Value {
        let s = &self.stats;
        json!({"pyramid":settings.strides,"incremental":self.cache.is_some(),"fallback":self.fallback,
            "local_builds":s.local,"whole_builds":s.whole,"reused_parts":s.reused,
            "coarse_trials":s.screened,"screened_out":s.skipped,"full_trials":s.full})
    }
}
