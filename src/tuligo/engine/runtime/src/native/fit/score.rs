use super::*;
use glam::DVec2 as P;

pub(super) struct Target {
    pub part: String,
    pub xy: P,
    tolerance: f64,
}
struct Region {
    id: String,
    rect: [usize; 4],
    min_iou: f64,
    max_pixels: usize,
    edge: Option<(String, f64)>,
}
#[derive(Default)]
pub(super) struct Checks {
    pub landmarks: Vec<Target>,
    pub visible: Vec<Target>,
    probes: Vec<(usize, usize, u8)>,
    regions: Vec<Region>,
}
fn xy(v: &Value, w: usize, h: usize, integer: bool) -> Result<P> {
    let a = v
        .as_array()
        .filter(|p| p.len() == 2)
        .ok_or("expected [x,y] point")?;
    let p = P::new(number(&a[0])?, number(&a[1])?);
    if p.x < 0. || p.y < 0. || p.x >= w as f64 || p.y >= h as f64 || integer && p.fract() != P::ZERO
    {
        return Err("expected in-frame coordinate (integer for probes)".into());
    }
    Ok(p)
}
impl Checks {
    pub fn load(row: &Value, w: usize, h: usize, target: &[u8]) -> Result<Self> {
        let mut probes = Vec::new();
        for (key, wanted) in [("foreground", 1), ("background", 0)] {
            for v in items(row, key)? {
                let p = xy(v, w, h, true)?;
                let (x, y) = (p.x as usize, p.y as usize);
                if target[y * w + x] != wanted {
                    return Err(format!("mask conflicts with {key} at ({x},{y})"));
                }
                probes.push((x, y, wanted));
            }
        }
        let points = |key: &str| -> Result<Vec<Target>> {
            let visible = key == "visible";
            let mut points = Vec::new();
            for t in items(row, key)? {
                if visible {
                    fields(t, &["part", "xy"])?;
                } else {
                    fields(t, &["part", "xy", "tol_px"])?;
                }
                let p = xy(&t["xy"], w, h, visible)?;
                if visible && target[p.y as usize * w + p.x as usize] != 1 {
                    return Err("visibility location must be inside foreground".into());
                }
                let tolerance = if visible { 1. } else { number(&t["tol_px"])? };
                if tolerance <= 0. {
                    return Err("positive landmark tolerance required".into());
                }
                points.push(Target {
                    part: text(t, "part")?.to_string(),
                    xy: p,
                    tolerance,
                });
            }
            if points.len() > 128 {
                return Err("use at most 128 point checks per kind".into());
            }
            Ok(points)
        };
        let mut names = HashSet::new();
        let mut regions = Vec::new();
        for spec in items(row, "regions")? {
            fields(
                spec,
                &[
                    "id",
                    "box_xyxy",
                    "min_iou",
                    "max_mismatch_px",
                    "edge",
                    "max_error_px",
                ],
            )?;
            let id = text(spec, "id")?;
            if !names.insert(id) || names.len() > 64 {
                return Err("use up to 64 uniquely named regions".into());
            }
            let rect: [usize; 4] = serde_json::from_value(spec["box_xyxy"].clone())
                .map_err(|_| "expected box_xyxy: [x,y,right,bottom]")?;
            let [x, y, r, b] = rect;
            if x >= r || y >= b || r > w || b > h {
                return Err(format!("invalid half-open rectangle for {id}"));
            }
            let area = (r - x) * (b - y);
            let min_iou = field(spec, "min_iou", 0.)?;
            let max_pixels = integer(spec, "max_mismatch_px", area, 0, area)?;
            if !(0.0..=1.).contains(&min_iou) {
                return Err("region min_iou must be in [0,1]".into());
            }
            let edge = if spec.get("edge").is_some() || spec.get("max_error_px").is_some() {
                let side = text(spec, "edge")?;
                let limit = number(&spec["max_error_px"])?;
                if !matches!(side, "left" | "right" | "top" | "bottom") || limit < 0. {
                    return Err("invalid profile edge or tolerance".into());
                }
                let fg = (y..b)
                    .map(|k| {
                        target[k * w + x..k * w + r]
                            .iter()
                            .map(|&v| v as usize)
                            .sum::<usize>()
                    })
                    .sum::<usize>();
                if fg == 0 || fg == area {
                    return Err(format!(
                        "edge region {id} must contain foreground and background"
                    ));
                }
                Some((side.into(), limit))
            } else {
                None
            };
            if edge.is_none() && min_iou == 0. && max_pixels == area {
                return Err("region needs a meaningful threshold".into());
            }
            regions.push(Region {
                id: id.into(),
                rect,
                min_iou,
                max_pixels,
                edge,
            });
        }
        Ok(Self {
            probes,
            regions,
            landmarks: points("landmarks")?,
            visible: points("visible")?,
        })
    }
}

#[derive(Default)]
struct Overlap {
    common: usize,
    missing: usize,
    excess: usize,
}
impl Overlap {
    fn measure(view: &View, mask: &[u8], [x, y, r, b]: [usize; 4]) -> Self {
        let mut out = Self::default();
        for j in y..b {
            let range = j * view.w + x..j * view.w + r;
            for (&a, &b) in view.target[range.clone()].iter().zip(&mask[range]) {
                out.common += (a & b) as usize;
                out.missing += (a & !b) as usize;
                out.excess += (b & !a) as usize;
            }
        }
        out
    }
    fn iou(&self) -> f64 {
        let union = self.common + self.missing + self.excess;
        if union == 0 {
            1.
        } else {
            self.common as f64 / union as f64
        }
    }
}
fn profile(view: &View, mask: &[u8], rect: [usize; 4], side: &str) -> (usize, f64, usize) {
    let [x, y, r, b] = rect;
    let vertical = matches!(side, "top" | "bottom");
    let reverse = matches!(side, "right" | "bottom");
    let (lines, span) = if vertical {
        (r - x, b - y)
    } else {
        (b - y, r - x)
    };
    let first = |data: &[u8], line: usize| {
        (0..span).find(|&k| {
            let d = if reverse { span - 1 - k } else { k };
            let (u, v) = if vertical {
                (x + line, y + d)
            } else {
                (x + d, y + line)
            };
            data[v * view.w + u] != 0
        })
    };
    let (mut max, mut sum, mut count, mut unmatched) = (0, 0, 0, 0);
    for i in 0..lines {
        let error = match (first(&view.target, i), first(mask, i)) {
            (Some(a), Some(b)) => a.abs_diff(b),
            (None, None) => continue,
            _ => {
                unmatched += 1;
                span
            }
        };
        max = max.max(error);
        sum += error;
        count += 1;
    }
    (max, sum as f64 / count.max(1) as f64, unmatched)
}

#[derive(Debug)]
pub(super) struct Score {
    pub loss: f64,
    pub iou: f64,
    pub failures: Vec<String>,
    pub details: Value,
}

pub(super) fn score(view: &View, projection: &project::Projection) -> Score {
    let mask = &projection.mask;
    let global = Overlap::measure(view, mask, [0, 0, view.w, view.h]);
    let iou = global.iou();
    let mut loss = 1. - iou;
    let mut failures = Vec::new();
    // IoU is flat when the model starts entirely beside the reference.
    // Use foreground centroids only until the first overlapping pixel.
    if global.common == 0 {
        failures.push("no_overlap".to_owned());
        let centroid = |pixels: &[u8]| {
            let (mut x, mut y, mut n) = (0u64, 0u64, 0u64);
            for (i, &bit) in pixels.iter().enumerate() {
                if bit != 0 {
                    x += (i % view.w) as u64;
                    y += (i / view.w) as u64;
                    n += 1;
                }
            }
            (n > 0).then(|| P::new(x as f64, y as f64) / n as f64)
        };
        loss += match (centroid(&view.target), centroid(mask)) {
            (Some(a), Some(b)) => a.distance(b) / view.w.max(view.h) as f64,
            _ => 2.,
        };
    }
    if projection.clipped {
        failures.push("clipping".to_string());
        loss += 1.;
    }
    if iou < view.minimum {
        failures.push("silhouette".to_string());
    }
    for &(x, y, wanted) in &view.checks.probes {
        if mask[y * view.w + x] != wanted {
            failures.push(format!("mask/{x},{y}"));
            loss += 1.;
        }
    }
    let mut regions = Vec::new();
    for rule in &view.checks.regions {
        let local = Overlap::measure(view, mask, rule.rect);
        let [x, y, r, b] = rule.rect;
        let mut failed = Vec::new();
        if local.iou() < rule.min_iou {
            failed.push("min_iou");
        }
        if local.missing + local.excess > rule.max_pixels {
            failed.push("max_mismatch_px");
        }
        loss += (local.missing + local.excess) as f64 / ((r - x) * (b - y)) as f64;
        let mut row = json!({"id":rule.id,"iou":local.iou(),"missing_px":local.missing,"excess_px":local.excess});
        if let Some((side, tolerance)) = &rule.edge {
            let (max, mean, unmatched) = profile(view, mask, rule.rect, side);
            row["max_error_px"] = json!(max);
            row["mean_error_px"] = json!(mean);
            row["unmatched_lines"] = json!(unmatched);
            if max as f64 > *tolerance || unmatched > 0 {
                failed.push("max_error_px");
            }
            loss += mean / (r - x).max(b - y) as f64;
        }
        for metric in &failed {
            failures.push(format!("region/{}/{metric}", rule.id));
        }
        row["failed"] = json!(failed);
        regions.push(row);
    }
    let mut landmarks = Vec::new();
    for (i, t) in view.checks.landmarks.iter().enumerate() {
        let actual = projection.landmarks[i];
        let err = t.xy.distance(actual);
        if err > t.tolerance {
            failures.push(format!("landmark/{i}/{}", t.part));
        }
        loss += err / view.w.max(view.h) as f64;
        landmarks.push(json!({"part":t.part,"xy":t.xy.to_array(),"tol_px":t.tolerance,"actual":actual.to_array(),"error_px":err}));
    }
    let mut visible = Vec::new();
    for (i, t) in view.checks.visible.iter().enumerate() {
        let actual = &projection.visible[i];
        if actual.as_deref() != Some(&t.part) {
            failures.push(format!("visibility/{i}/{}", t.part));
            loss += 1.;
        }
        visible.push(json!({"part":t.part,"xy":t.xy.to_array(),"actual":actual}));
    }
    let details = json!({"iou":iou,"loss":loss,"missing_px":global.missing,"excess_px":global.excess,
        "intersection_px":global.common,"clipped":projection.clipped,"regions":regions,
        "visible":visible,"landmarks":landmarks,"failures":failures});
    Score {
        loss,
        iou,
        failures,
        details,
    }
}
