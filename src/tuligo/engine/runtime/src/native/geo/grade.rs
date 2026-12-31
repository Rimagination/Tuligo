//! Shape the shared ground mesh from road cross sections before clipping any overlays.
//! Metres in the district plane. No per-tile fitting or extra triangles.
use super::*;
use std::collections::{HashMap, HashSet};

const REACH: f64 = 32.;
const PROFILE: f64 = 42.;
const BLEND: f64 = 22.;
const CELL: f64 = 40.;

struct Station {
    center: P,
    tangent: P,
    elevation: f64,
    half_width: f64,
    weight: f64,
}

pub(super) struct Corridors {
    stations: Vec<Station>,
    cells: HashMap<glam::IVec2, Vec<usize>>,
    shoulder: f64,
}

fn cell(p: P) -> glam::IVec2 {
    (p / CELL).floor().as_ivec2()
}

fn smooth(x: f64) -> f64 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

impl Corridors {
    pub fn new(doc: &Value, features: &[Feature], frame: &Frame, dem: &Dem, step: f64) -> Self {
        // The terrain sample outside a curb can still be a vertex of a road triangle.
        let mut field = Self {
            stations: vec![],
            cells: HashMap::new(),
            shoulder: (0.6 * step).min(6.),
        };
        let excluded: HashSet<_> = doc["elements"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|e| e["type"] == "way")
            .filter(|e| {
                let tags = &e["tags"];
                !matches!(tags["bridge"].as_str(), None | Some("no" | "false" | "0"))
                    || tags["layer"]
                        .as_str()
                        .and_then(|s| s.parse::<i32>().ok())
                        .unwrap_or(0)
                        != 0
                    || matches!(tags["highway"].as_str(), Some("service" | "track"))
            })
            .filter_map(|e| e["id"].as_i64())
            .collect();
        for road in features {
            let Kind::Road(w, false) = road.kind else {
                continue;
            };
            if excluded.contains(&road.id) {
                continue;
            }
            for pair in road.rings[0].windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let Some(tangent) = (b - a).try_normalize() else {
                    continue;
                };
                let lateral = w * 0.5 + field.shoulder + BLEND;
                let bounds =
                    (tangent.abs() * REACH + tangent.perp().abs() * lateral).max(P::splat(PROFILE));
                // Clip long source ways to the district plus the smoothing support.
                let limit = frame.half + bounds;
                let span = limit.dot(tangent.abs());
                let mid = -a.dot(tangent);
                let start = (mid - span).max(0.);
                let end = (mid + span).min(a.distance(b));
                if end <= start {
                    continue;
                }
                let n = ((end - start) / 5.).ceil() as usize;
                let ds = (end - start) / n as f64;
                for k in 0..n {
                    let center = a + tangent * (start + (k as f64 + 0.5) * ds);
                    if center.abs().cmpgt(limit).any() {
                        continue;
                    }
                    let id = field.stations.len();
                    field.stations.push(Station {
                        center,
                        tangent,
                        half_width: w * 0.5,
                        elevation: dem.sample(frame, center),
                        // Integral of (1-u²)² over [-1,1] is 16/15. Weight by
                        // length so dense OSM vertices don't bias junction heights.
                        weight: ds * 15. / (16. * REACH),
                    });
                    let (lo, hi) = (cell(center - bounds), cell(center + bounds));
                    for y in lo.y..=hi.y {
                        for x in lo.x..=hi.x {
                            field
                                .cells
                                .entry(glam::IVec2::new(x, y))
                                .or_default()
                                .push(id);
                        }
                    }
                }
            }
        }
        // Share a longitudinal profile through way splits and junctions. Filter
        // all stations from the same input, so road ordering never feeds back.
        let heights: Vec<_> = field
            .stations
            .iter()
            .map(|s| {
                let mut total = 0.;
                let mut sum = 0.;
                for &id in &field.cells[&cell(s.center)] {
                    let other = &field.stations[id];
                    let r2 = other.center.distance_squared(s.center) / PROFILE.powi(2);
                    if r2 >= 1. {
                        continue;
                    }
                    let w = other.weight * (1. - r2).powi(2);
                    sum += w * other.elevation;
                    total += w;
                }
                // Keep the measured centerline influential on steep approaches.
                0.5 * (s.elevation + sum / total)
            })
            .collect();
        for (station, h) in field.stations.iter_mut().zip(heights) {
            station.elevation = h;
        }
        field
    }

    pub fn height(&self, p: P, raw: f64) -> f64 {
        let Some(ids) = self.cells.get(&cell(p)) else {
            return raw;
        };
        let (mut sum, mut total, mut cover) = (0., 0., 0.);
        for &id in ids {
            let s = &self.stations[id];
            let d = p - s.center;
            let u = d.dot(s.tangent) / REACH;
            if u.abs() >= 1. {
                continue;
            }
            let lateral = d.perp_dot(s.tangent).abs();
            let fade = 1. - ((lateral - s.half_width - self.shoulder) / BLEND).clamp(0., 1.);
            if fade == 0. {
                continue;
            }
            let influence = s.weight * (1. - u * u).powi(2) * fade;
            cover += influence;
            // Prefer the closer centerline where a side street meets a main road.
            // Its shoulder still participates in the wider terrain transition.
            let w = influence / (1. + (lateral / (s.half_width + 2.)).powi(4));
            // Parabolic crown, reaching a nominal 1.5% slope at the curb.
            let x = lateral.min(s.half_width);
            let drop = 0.0075 * x * x / s.half_width;
            sum += w * (s.elevation - drop);
            total += w;
        }
        // Overlapping approaches share one surface. Ease back into the DEM
        // beyond the shoulder and at unconnected road ends.
        if total <= 0. {
            raw
        } else {
            raw + (sum / total - raw) * smooth(cover / 0.94)
        }
    }
}
