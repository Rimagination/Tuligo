//! OSM API 0.6 JSON or Overpass out body with referenced nodes / out geom.
use super::*;
use std::collections::{HashMap, HashSet};

#[derive(Debug)]
pub(super) enum Kind {
    Block {
        h: f64,
        base: f64,
        min: f64,
        style: usize,
        source: &'static str,
        bin: String,
        part: bool,
    },
    Area(usize),
    Road(f64, bool),
    Tree(f64),
}
pub(super) struct Feature {
    pub id: i64,
    pub kind: Kind,
    pub rings: Vec<Vec<P>>,
    pub lo: P,
    pub hi: P,
    pub digest: [u8; 32],
}
impl Feature {
    pub fn center(&self) -> P {
        (self.lo + self.hi) * 0.5
    }
    pub fn intersects(&self, lo: P, hi: P) -> bool {
        if matches!(self.kind, Kind::Tree(_) | Kind::Block { .. }) {
            let p = self.center();
            return p.cmpge(lo).all() && p.cmplt(hi).all();
        }
        self.lo.cmplt(hi).all() && self.hi.cmpgt(lo).all()
    }
    fn build(id: i64, kind: Kind, rings: Vec<Vec<P>>) -> Self {
        let (mut lo, mut hi) = extents(&rings[0]);
        if let Kind::Road(w, _) = kind {
            lo -= P::splat(w);
            hi += P::splat(w)
        }
        let mut hash = Sha256::new();
        hash.update(format!("{id}:{kind:?}"));
        for r in &rings {
            hash.update(r.len().to_le_bytes());
            for p in r {
                hash.update(p.x.to_le_bytes());
                hash.update(p.y.to_le_bytes())
            }
        }
        Self {
            id,
            kind,
            rings,
            lo,
            hi,
            digest: hash.finalize().into(),
        }
    }
}
pub(super) fn extents(points: &[P]) -> (P, P) {
    points.iter().fold(
        (P::splat(f64::INFINITY), P::splat(f64::NEG_INFINITY)),
        |(lo, hi), &v| (lo.min(v), hi.max(v)),
    )
}
fn tag<'a>(t: &'a Value, k: &str) -> &'a str {
    t[k].as_str().unwrap_or("")
}
fn yes(t: &Value, k: &str) -> bool {
    !matches!(tag(t, k), "" | "no" | "0" | "false")
}
fn metric(t: &Value, k: &str) -> Option<f64> {
    let s = tag(t, k).trim();
    let n = if let Some(v) = s.strip_suffix("ft").or_else(|| s.strip_suffix('\'')) {
        v.trim().parse::<f64>().ok()? * 0.3048
    } else {
        t[k].as_f64()
            .or_else(|| s.trim_end_matches('m').trim().parse().ok())?
    };
    (n > 0. && n < 1500.).then_some(n)
}
fn closed(p: &[P]) -> bool {
    p.len() >= 4 && p.first() == p.last()
}
fn inside(p: P, r: &[P]) -> bool {
    r.windows(2).fold(false, |v, w| {
        let (a, b) = (w[0], w[1]);
        v ^ ((a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x)
    })
}
fn joined(mut lines: Vec<Vec<P>>) -> Option<Vec<Vec<P>>> {
    let mut rings = vec![];
    while let Some(mut ring) = lines.pop() {
        while ring.first() != ring.last() {
            let i = lines
                .iter()
                .position(|v| v.first() == ring.last() || v.last() == ring.last())?;
            let mut next = lines.swap_remove(i);
            if next.first() != ring.last() {
                next.reverse()
            }
            ring.extend_from_slice(&next[1..]);
        }
        if !closed(&ring) {
            return None;
        }
        rings.push(ring);
    }
    Some(rings)
}
fn position(f: &Frame, n: &Value) -> Option<P> {
    let p = P::new(n["lon"].as_f64()?, n["lat"].as_f64()?);
    (p.x.abs() <= 180. && p.y.abs() <= 90.).then(|| f.xy(p))
}
fn way(f: &Frame, nodes: &HashMap<i64, P>, w: &Value) -> Option<Vec<P>> {
    let mut v = if let Some(a) = w["geometry"].as_array() {
        a.iter()
            .map(|n| position(f, n))
            .collect::<Option<Vec<_>>>()?
    } else {
        w["nodes"]
            .as_array()?
            .iter()
            .map(|k| nodes.get(&k.as_i64()?).copied())
            .collect::<Option<Vec<_>>>()?
    };
    v.dedup();
    (v.len() >= 2).then_some(v)
}
fn block(t: &Value, id: i64, base: f64) -> Kind {
    let (h, source) = if let Some(m) = metric(t, "height") {
        (m, "height")
    } else if let Some(n) = metric(t, "building:levels").filter(|&x| x <= 300.) {
        (n * 3.2, "levels")
    } else {
        (
            match tag(t, "building") {
                "garage" | "garages" | "shed" | "roof" => 3.5,
                "house" | "detached" => 7.,
                "apartments" | "office" => 18.,
                _ => 10.,
            },
            "default",
        )
    };
    let min = metric(t, "min_height")
        .or_else(|| metric(t, "building:min_level").map(|n| n * 3.2))
        .filter(|m| *m < h)
        .unwrap_or(0.);
    let color = tag(t, "building:colour");
    let style = match tag(t, "building:material") {
        "glass" => 4,
        "brick" => 3,
        "concrete" => 1,
        _ if color == "black" => 5,
        _ if color == "white" => 0,
        _ if color.starts_with('#') && color.len() == 7 && color.is_ascii() => {
            let c = u32::from_str_radix(&color[1..], 16).unwrap_or(0xc0b8af);
            let (r, g, b) = (c >> 16, (c >> 8) & 255, c & 255);
            if r + g + b < 255 {
                5
            } else if r > b + 49 {
                3
            } else if b > r + 8 {
                4
            } else if r + g + b > 620 {
                0
            } else if r > b + 19 {
                2
            } else {
                1
            }
        }
        _ if h > 100. => 4,
        _ => id.unsigned_abs() as usize % 4,
    };
    Kind::Block {
        h,
        min,
        style,
        base,
        source,
        bin: tag(t, "nycdoitt:bin").into(),
        part: yes(t, "building:part"),
    }
}
fn area(t: &Value) -> Option<usize> {
    if tag(t, "natural") == "water"
        || tag(t, "waterway") == "riverbank"
        || tag(t, "landuse") == "reservoir"
    {
        Some(WATER)
    } else if matches!(
        tag(t, "leisure"),
        "garden" | "park" | "golf_course" | "recreation_ground" | "pitch"
    ) || matches!(
        tag(t, "landuse"),
        "grass" | "forest" | "meadow" | "recreation_ground" | "village_green"
    ) || matches!(tag(t, "natural"), "wood" | "grassland" | "scrub")
    {
        Some(GREEN)
    } else {
        None
    }
}
fn road(t: &Value) -> Option<Kind> {
    if yes(t, "tunnel") || tag(t, "layer").starts_with('-') || yes(t, "area") {
        return None;
    }
    let (w, path) = match tag(t, "highway") {
        "motorway" | "trunk" | "primary" => (14., false),
        "secondary" => (11., false),
        "tertiary" => (9., false),
        "residential" | "living_street" | "unclassified" => (7., false),
        "service" | "track" => (4., false),
        s if s.ends_with("_link") => (5., false),
        "pedestrian" => (4., true),
        "cycleway" | "footway" | "steps" | "path" | "bridleway" => (2., true),
        _ => return None,
    };
    Some(Kind::Road(
        metric(t, "width")
            .or_else(|| metric(t, "lanes").map(|n| n * 3.3 + 1.))
            .unwrap_or(w)
            .clamp(0.5, 65.),
        path,
    ))
}

pub(super) fn read(doc: &Value, f: &Frame, dem: &Dem) -> Result<(Vec<Feature>, Value)> {
    let elements = doc["elements"]
        .as_array()
        .ok_or("Expected OSM JSON elements[]")?;
    let mut nodes = HashMap::new();
    let mut ways = HashMap::new();
    let mut features = vec![];
    let mut incomplete = 0;
    let mut edge = 0;
    let mut clipped_bases = Vec::new();
    let mut outlines = HashSet::new();
    let mut used = HashSet::new();
    for e in elements {
        if e["type"] != "node" {
            continue;
        }
        let id = e["id"].as_i64().ok_or("Missing OSM node id")?;
        let p = position(f, e).ok_or("Bad OSM node coordinates")?;
        nodes.insert(id, p);
        if e["tags"]["natural"] == "tree" && p.abs().cmplt(f.half).all() {
            let h = metric(&e["tags"], "height")
                .unwrap_or(6. + (id.unsigned_abs() % 7) as f64)
                .min(55.);
            features.push(Feature::build(id, Kind::Tree(h), vec![vec![p]]))
        }
    }
    for e in elements.iter().filter(|e| e["type"] == "way") {
        let id = e["id"].as_i64().ok_or("Missing OSM way id")?;
        if let Some(v) = way(f, &nodes, e) {
            ways.insert(id, v);
        } else {
            incomplete += 1
        }
    }
    let mut polygon = |id: i64, t: &Value, rings: Vec<Vec<P>>| {
        let (lo, hi) = extents(&rings[0]);
        if lo.cmpge(f.half).any() || hi.cmple(-f.half).any() {
            return;
        }
        if yes(t, "building") || yes(t, "building:part") {
            // Keep complete solids only. Neighbouring tile volumes may overlap.
            if lo.cmplt(-f.half).any() || hi.cmpgt(f.half).any() {
                edge += 1;
                clipped_bases.push((lo, hi));
                return;
            }
            let base = dem.sample(f, (lo + hi) * 0.5);
            features.push(Feature::build(id, block(t, id, base), rings));
        } else if let Some(mat) = area(t) {
            features.push(Feature::build(id, Kind::Area(mat), rings))
        }
    };
    for e in elements.iter().filter(|e| e["type"] == "relation") {
        let t = &e["tags"];
        let Some(members) = e["members"].as_array() else {
            continue;
        };
        if t["type"] == "building"
            && members.iter().any(|m| {
                m["role"] == "part" && m["ref"].as_i64().is_some_and(|id| ways.contains_key(&id))
            })
        {
            outlines.extend(
                members
                    .iter()
                    .filter(|m| m["role"] == "outline")
                    .filter_map(|m| m["ref"].as_i64()),
            );
        }
        if t["type"] != "multipolygon"
            || !(yes(t, "building") || yes(t, "building:part") || area(t).is_some())
        {
            continue;
        }
        let mut outer = vec![];
        let mut inner = vec![];
        let mut refs = vec![];
        let mut ok = true;
        for m in members.iter().filter(|m| m["type"] == "way") {
            let id = m["ref"].as_i64().ok_or("Bad multipolygon member")?;
            let Some(v) = ways.get(&id).cloned().or_else(|| way(f, &nodes, m)) else {
                ok = false;
                break;
            };
            if m["role"] == "inner" {
                inner.push(v)
            } else {
                outer.push(v);
                refs.push(id)
            }
        }
        let (Some(os), Some(mut holes)) = (joined(outer), joined(inner)) else {
            incomplete += 1;
            continue;
        };
        if !ok || os.is_empty() {
            incomplete += 1;
            continue;
        }
        used.extend(refs);
        for outer in os {
            let mut rings = vec![outer];
            for i in (0..holes.len()).rev() {
                if inside(holes[i][0], &rings[0]) {
                    rings.push(holes.swap_remove(i))
                }
            }
            polygon(
                -e["id"].as_i64().ok_or("Bad relation id")?.saturating_abs(),
                t,
                rings,
            )
        }
    }
    let mut roads = vec![];
    for e in elements.iter().filter(|e| e["type"] == "way") {
        let id = e["id"].as_i64().unwrap();
        let Some(p) = ways.get(&id) else { continue };
        let t = &e["tags"];
        if closed(p) && !used.contains(&id) {
            polygon(id, t, vec![p.clone()])
        }
        if let Some(k) = road(t) {
            let road = Feature::build(id, k, vec![p.clone()]);
            if road.intersects(-f.half, f.half) {
                roads.push(road)
            }
        }
    }
    features.extend(roads);
    // Unrelated outlines often lack type=building relations. Prefer detailed parts
    // only when substantial footprint coverage exists, not for a lone awning.
    let cell = |p: P| (p / 100.).floor().as_ivec2();
    let mut parts: HashMap<_, Vec<(P, f64)>> = HashMap::new();
    let area_m2 = |r: &[P]| r.windows(2).map(|s| s[0].perp_dot(s[1])).sum::<f64>().abs() * 0.5;
    for a in &features {
        if matches!(a.kind, Kind::Block { part: true, .. }) {
            parts
                .entry(cell(a.center()))
                .or_default()
                .push((a.center(), area_m2(&a.rings[0])));
        }
    }
    let mut replaced = 0;
    features.retain(|a| {
        if !matches!(a.kind, Kind::Block { part: false, .. }) {
            return true;
        }
        let mut coverage = 0.;
        let (lo, hi) = (cell(a.lo), cell(a.hi));
        for y in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                if let Some(candidates) = parts.get(&glam::IVec2::new(x, y)) {
                    for &(p, size) in candidates {
                        if inside(p, &a.rings[0]) {
                            coverage += size
                        }
                    }
                }
            }
        }
        if (outlines.contains(&a.id) && coverage > 0.) || coverage > area_m2(&a.rings[0]) * 0.65 {
            replaced += 1;
            false
        } else {
            true
        }
    });
    // A roof may be wholly inside the crop while the only building supporting
    // it crosses the edge. Traverse from ground level so stacks are handled too.
    let mut solids: Vec<_> = features
        .iter()
        .enumerate()
        .filter_map(|(i, a)| {
            if let Kind::Block { min, h, .. } = a.kind {
                Some((i, min, h))
            } else {
                None
            }
        })
        .collect();
    solids.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut kept = vec![];
    let mut orphaned = HashSet::new();
    for (i, min, h) in solids {
        let a = &features[i];
        let overlaps = |(lo, hi): (P, P)| a.lo.cmplt(hi).all() && a.hi.cmpgt(lo).all();
        if min > 0.
            && clipped_bases.iter().copied().any(overlaps)
            && !kept
                .iter()
                .any(|&(lo, hi, top)| top >= min - 0.5 && overlaps((lo, hi)))
        {
            orphaned.insert(i);
            edge += 1;
        } else {
            kept.push((a.lo, a.hi, h))
        }
    }
    let features: Vec<_> = features
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| (!orphaned.contains(&i)).then_some(a))
        .collect();
    let (
        mut count,
        mut heights,
        mut levels,
        mut part_count,
        mut road_count,
        mut trees,
        mut parks,
        mut water,
    ) = (0, 0, 0, 0, 0, 0, 0, 0);
    for a in &features {
        match a.kind {
            Kind::Block { source, part, .. } => {
                count += 1;
                heights += i32::from(source == "height");
                levels += i32::from(source == "levels");
                part_count += i32::from(part)
            }
            Kind::Tree(_) => trees += 1,
            Kind::Road(..) => road_count += 1,
            Kind::Area(WATER) => water += 1,
            Kind::Area(_) => parks += 1,
        }
    }
    if features.is_empty() {
        return Err("No usable OSM features inside bounds".into());
    }
    Ok((
        features,
        json!({"building_solids":count,"including_parts":part_count,"tagged_height":heights,"from_levels":levels,"default_height":count-heights-levels,"outlines_replaced":replaced,"edge_buildings_omitted":edge,"roads_and_paths":road_count,"trees":trees,"green_areas":parks,"water_areas":water,"incomplete_ways_or_relations":incomplete}),
    ))
}
