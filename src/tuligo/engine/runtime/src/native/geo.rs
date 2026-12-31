//! Offline city generation. GLB and 3D Tiles are mutually exclusive products.
mod atlas;
pub(super) mod city;
mod crown;
mod draw;
mod facade;
mod glb;
mod grade;
mod osm;
mod shadow;
mod street;
mod terrain;
#[cfg(test)]
mod tests;
mod trees;

use super::{error, geometry, load, parse, save, save_json, Options, Result};
use glam::{DVec2 as P, DVec3 as V};
use osm::{Feature, Kind};
use rayon::prelude::*;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::Instant,
};
use terrain::{Dem, Frame, Grid};

const GREEN: usize = 1;
const WATER: usize = 2;
const ROAD: usize = 3;
const PATH: usize = 4;
const ROOF: usize = 5;
const CREDIT: &str =
    "© OpenStreetMap contributors · ODbL · https://www.openstreetmap.org/copyright";
const SCHEMA: &str = "tuligo-geo-3";
struct Job<'a> {
    level: u32,
    x: usize,
    y: usize,
    detail: u32,
    n: usize,
    lo: P,
    hi: P,
    items: Vec<&'a Feature>,
}
impl Job<'_> {
    fn key(&self) -> String {
        format!("{}-{}-{}", self.level, self.x, self.y)
    }
}
fn visible(a: &Feature, detail: u32, canopy: bool) -> bool {
    match a.kind {
        Kind::Tree(_) => canopy || detail == 0,
        Kind::Road(_, true) => detail == 0,
        Kind::Road(w, false) => detail < 2 || w >= 7.,
        Kind::Block { h, .. } => {
            detail == 0 || h >= (1u32 << detail) as f64 * 3. || (a.hi - a.lo).max_element() > 40.
        }
        _ => true,
    }
}
fn split<'a>(jobs: &mut Vec<Job<'a>>, job: Job<'a>, canopy: bool) {
    if job.detail != 0 {
        let middle = (job.lo + job.hi) * 0.5;
        for dy in 0..2 {
            for dx in 0..2 {
                let lo = P::new(
                    if dx == 0 { job.lo.x } else { middle.x },
                    if dy == 0 { job.lo.y } else { middle.y },
                );
                let hi = P::new(
                    if dx == 0 { middle.x } else { job.hi.x },
                    if dy == 0 { middle.y } else { job.hi.y },
                );
                let items = job
                    .items
                    .iter()
                    .copied()
                    .filter(|a| a.intersects(lo, hi))
                    .collect();
                split(
                    jobs,
                    Job {
                        level: job.level + 1,
                        x: job.x * 2 + dx,
                        y: job.y * 2 + dy,
                        detail: job.detail - 1,
                        lo,
                        hi,
                        n: job.n,
                        items,
                    },
                    canopy,
                );
            }
        }
    }
    let mut job = job;
    job.items.retain(|a| visible(a, job.detail, canopy));
    jobs.push(job)
}

struct Tile {
    bounds: [f64; 6],
    triangles: usize,
    size: usize,
    reused: bool,
    meta: Value,
}
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn reuse(dir: &Path, name: &str, meta: &Value, input: &str) -> Option<(Tile, Vec<u8>)> {
    if meta["source"] != input {
        return None;
    }
    // Never follow a URI supplied by the cache index.
    let path = dir.join(name);
    if !path.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let data = fs::read(path).ok()?;
    if meta["sha256"] != digest(&data) {
        return None;
    }
    let bounds: [f64; 6] = serde_json::from_value(meta["bounds"].clone()).ok()?;
    let triangles = meta["triangles"].as_u64()? as usize;
    Some((
        Tile {
            bounds,
            triangles,
            size: data.len(),
            reused: true,
            meta: meta.clone(),
        },
        data,
    ))
}
struct Build<'a> {
    atlas: Option<atlas::Library>,
    street: Option<street::Library>,
    sun: Option<shadow::Sun>,
    canopy: bool,
    architecture: Option<facade::District>,
    relief: Option<facade::Relief>,
    frame: &'a Frame,
    dem: &'a Dem,
    output: &'a Path,
    tiled: bool,
    previous: Option<PathBuf>,
    cache: Value,
    extra: Value,
    seed: Sha256,
}
impl Build<'_> {
    fn render(&self, j: &Job) -> Result<Tile> {
        let grid = Grid::new(self.frame, self.dem, j.lo, j.hi, j.n);
        let file = format!("{}.glb", j.key());
        let path = if self.tiled {
            self.output.join(&file)
        } else {
            self.output.to_owned()
        };
        let mut hasher = self.seed.clone();
        let district = self.architecture.as_ref().filter(|_| j.detail == 0);
        let street = self.street.as_ref().filter(|_| j.detail == 0);
        let mut extra = self.extra.clone();
        if let Some(lib) = street {
            hasher.update(&lib.digest);
            extra["street_materials"] = json!({"version":street::VERSION,"sha256":lib.digest,
                "grid_axis":lib.axis.to_array(),"inferred":true,"atlas":self.atlas.is_some(),
                "ground":self.sun.is_none()});
        }
        if self.canopy && j.items.iter().any(|a| matches!(a.kind, Kind::Tree(_))) {
            hasher.update(if j.detail == 0 {
                b"canopy-v5"
            } else {
                b"canopy-v2"
            });
            extra["trees"] = json!({"style":"canopy","lod":j.detail.min(2),"assets":"Poly Haven island_tree_01/02 (CC0)"});
        }
        if let Some(d) = district {
            extra["facade"] = json!("midtown-v2");
            if let Some(sheet) = &self.atlas {
                hasher.update(b"midtown-kit-v2");
                hasher.update(&sheet.digest);
                extra["facade_library"] =
                    json!({"layout":"midtown-kit-v1","sha256":sheet.digest,"inferred":true});
            }
            if let Some(relief) = self.relief.filter(|r| j.items.iter().any(|a| r.applies(a))) {
                hasher.update(b"facade-relief-v1");
                hasher.update(relief.key().to_string());
                extra["facade_detail"] = relief.key();
            }
            extra["inferred"] = json!([
                "windows",
                "lobby",
                "roof details",
                "surface finish",
                "marking geometry"
            ]);
            hasher.update(b"midtown-v2");
            for a in &j.items {
                if matches!(a.kind, Kind::Block { .. } | Kind::Road(..)) {
                    hasher.update(format!("{:?}", d.get(&a.id)));
                }
            }
        }
        let shade = self
            .sun
            .as_ref()
            .filter(|_| j.detail == 0)
            .and_then(|s| s.region(&grid, self.frame, &mut hasher));
        hasher.update(format!("{:?}{:?}:{}:{}", j.lo, j.hi, j.n, j.detail));
        hasher.update(bytemuck::cast_slice(&grid.heights));
        for a in &j.items {
            hasher.update(a.digest)
        }
        let input = format!("{:x}", hasher.finalize());
        if let Some((tile, bytes)) = self
            .previous
            .as_ref()
            .and_then(|p| reuse(p, &file, &self.cache[&file], &input))
        {
            save(path, &bytes)?;
            return Ok(tile);
        }
        let mesh = draw::emit(
            self.frame,
            &grid,
            &j.items,
            j.detail,
            self.tiled && (j.level + j.detail) > 0,
            district,
            self.relief,
            self.canopy,
            self.atlas.clone().filter(|_| district.is_some()),
            street.is_some() && self.sun.is_none(),
        )?;
        let map = shade.map(|s| s.bake()).transpose()?;
        let (bytes, triangles, bounds) = mesh.encode(
            extra,
            self.tiled,
            j.detail.min(2) as usize,
            map.as_ref(),
            street.filter(|_| self.sun.is_none()),
        )?;
        save(path, &bytes)?;
        Ok(Tile {
            bounds,
            triangles,
            size: bytes.len(),
            reused: false,
            meta: json!({"source":input,"sha256":digest(&bytes),"bounds":bounds,"triangles":triangles}),
        })
    }
}
fn branch(
    tiles: &BTreeMap<String, Tile>,
    l: u32,
    x: usize,
    y: usize,
    d: u32,
    span: f64,
) -> (Value, [f64; 6]) {
    let key = format!("{l}-{x}-{y}");
    let mut bounds = tiles[&key].bounds;
    let mut node = json!({"refine":"REPLACE","geometricError":if d==0{0.}else{(span/90.).max(3.*(1u32<<d) as f64)},
        "content":{"uri":format!("{key}.glb")}});
    if d > 0 {
        let mut children = vec![];
        for dy in 0..2 {
            for dx in 0..2 {
                let (child, b) = branch(tiles, l + 1, x * 2 + dx, y * 2 + dy, d - 1, span * 0.5);
                for i in 0..3 {
                    bounds[i] = bounds[i].min(b[i]);
                    bounds[i + 3] = bounds[i + 3].max(b[i + 3])
                }
                children.push(child)
            }
        }
        node["children"] = json!(children);
    }
    let [a, b, c, u, v, w] = bounds;
    node["boundingVolume"] = json!({"box":[(a+u)/2.,(b+v)/2.,(c+w)/2.,(u-a)/2.+0.01,0.,0.,0.,(v-b)/2.+0.01,0.,0.,0.,(w-c)/2.+0.01]});
    (node, bounds)
}
fn bounds(plan: &Value, osm: &Value) -> Result<[f64; 4]> {
    if let Some(b) = plan.get("bounds") {
        return serde_json::from_value(b.clone()).map_err(error);
    }
    let b = &osm["bounds"];
    serde_json::from_value(json!([b["minlon"], b["minlat"], b["maxlon"], b["maxlat"]]))
        .map_err(|_| "Set bounds [west,south,east,north] or supply OSM map bounds".into())
}
pub(super) fn run(opt: &Options) -> Result<Value> {
    build(opt, load(&opt.paths[0])?)
}
fn build(opt: &Options, plan: Value) -> Result<Value> {
    let start = Instant::now();
    let tiled = match opt.value("format").unwrap_or("glb") {
        "glb" => false,
        "3dtiles" | "cesium" => true,
        _ => return Err("Choose one --format glb or 3dtiles".into()),
    };
    let output = Path::new(&opt.paths[1]);
    if output.exists() {
        return Err("Use a new geo output path".into());
    }
    let previous = opt.value("previous").map(PathBuf::from);
    let is_glb = output
        .extension()
        .is_some_and(|v| v.eq_ignore_ascii_case("glb"));
    if tiled == is_glb || (!tiled && previous.is_some()) {
        return Err("Use MODEL.glb or OUTPUT_DIR --format 3dtiles [--previous OLD_DIR]".into());
    }
    for key in plan.as_object().ok_or("Expected a geo plan object")?.keys() {
        if !matches!(
            key.as_str(),
            "bounds"
                | "osm"
                | "dem"
                | "vertical_offset_m"
                | "tile_size_m"
                | "terrain_step_m"
                | "road_profile"
                | "dem_credit"
                | "facade"
                | "facade_library"
                | "street_materials"
                | "facade_detail"
                | "trees"
                | "tree_sun_enu"
        ) {
            return Err(format!("Unknown geo plan key {key}"));
        }
    }
    let canopy = match plan.get("trees").map(Value::as_str) {
        None | Some(Some("simple")) => false,
        Some(Some("canopy")) => true,
        _ => return Err("Use trees simple or canopy".into()),
    };
    let dir = Path::new(&opt.paths[0]).parent().unwrap_or(Path::new("."));
    let input = |key: &str| {
        plan[key]
            .as_str()
            .map(|s| dir.join(s))
            .ok_or_else(|| format!("Expected {key} file"))
    };
    let number = |key: &str, default: f64| {
        plan.get(key).map_or(Ok(default), |v| {
            v.as_f64().ok_or_else(|| format!("Expected numeric {key}"))
        })
    };
    let offset = number("vertical_offset_m", 0.)?;
    let step = number("terrain_step_m", 12.)?;
    let tile = number("tile_size_m", 400.)?;
    if !(1.0..=500.).contains(&step) || !(50.0..=10000.).contains(&tile) {
        return Err("Use terrain_step_m 1..500 and tile_size_m 50..10000".into());
    }
    let osm_path = input("osm")?;
    let doc = fs::read(&osm_path)
        .map_err(error)
        .and_then(|bytes| parse(&bytes))
        .map_err(|e| format!("{}: {e}", osm_path.display()))?;
    let b = bounds(&plan, &doc)?;
    let frame = Frame::new(b, offset)?;
    let dem_path = input("dem")?;
    let dem_text =
        fs::read_to_string(&dem_path).map_err(|e| format!("{}: {e}", dem_path.display()))?;
    let mut dem = Dem::parse(&dem_text, &frame)?;
    drop(dem_text);
    let (features, counts) = osm::read(&doc, &frame, &dem)?;
    match plan.get("road_profile").map(Value::as_str) {
        Some(Some("drape")) => {}
        None | Some(Some("smooth")) => {
            dem.roads = Some(grade::Corridors::new(&doc, &features, &frame, &dem, step));
        }
        _ => return Err("Use road_profile drape or smooth".into()),
    }
    let architecture = match plan.get("facade").map(Value::as_str) {
        None | Some(Some("procedural")) => None,
        Some(Some("midtown")) => Some(facade::district(&doc)),
        _ => return Err("Use facade procedural or midtown".into()),
    };
    let street = if plan.get("street_materials").is_some() {
        Some(street::Library::load(
            &input("street_materials")?,
            &features,
        )?)
    } else {
        None
    };
    let atlas = if plan.get("facade_library").is_some() {
        if architecture.is_none() {
            return Err("facade_library requires facade midtown".into());
        }
        Some(atlas::Atlas::load(
            &input("facade_library")?,
            street.as_ref(),
        )?)
    } else {
        None
    };
    let relief = if let Some(detail) = plan.get("facade_detail") {
        if architecture.is_none() {
            return Err("facade_detail requires facade midtown".into());
        }
        Some(facade::Relief::read(detail, &frame)?)
    } else {
        None
    };
    drop(doc);
    let span = frame.half.max_element() * 2.;
    let depth = if tiled {
        (span / tile).log2().ceil().max(0.) as u32
    } else {
        0
    };
    if depth > 7 {
        return Err("Increase tile_size_m for at most 128 x 128 leaf tiles".into());
    }
    let n = (span / ((1u32 << depth) as f64 * step)).ceil().max(2.) as usize;
    if n > if tiled { 256 } else { 700 } {
        return Err(
            "Terrain grid too large. Increase terrain_step_m or use smaller 3D Tiles".into(),
        );
    }
    let mut jobs = vec![];
    split(
        &mut jobs,
        Job {
            level: 0,
            x: 0,
            y: 0,
            detail: depth,
            n,
            lo: -frame.half,
            hi: frame.half,
            items: features.iter().collect(),
        },
        canopy,
    );
    let mut extra = json!({"wgs84_bounds":b,"origin_lon_lat_height":[frame.center.x,frame.center.y,offset],
        "enu_to_ecef":frame.transform.to_cols_array(),"dem_credit":plan["dem_credit"],"facade":"procedural"});
    if dem.roads.is_some() {
        extra["road_profile"] = json!("smooth-v1");
    }
    let cache = if let Some(p) = &previous {
        let mut index = parse(&fs::read(p.join("tileset.json")).map_err(error)?)?;
        if index["extras"]["generator"] != SCHEMA {
            return Err("Expected a Tuligo 3D Tiles cache".into());
        }
        index["extras"]["tiles"].take()
    } else {
        Value::Null
    };
    let mut seed = Sha256::new();
    seed.update(SCHEMA);
    seed.update(extra.to_string());
    seed.update([u8::from(depth > 0)]);
    let sun = match plan.get("tree_sun_enu") {
        None => None,
        Some(_) if !canopy => return Err("tree_sun_enu requires trees canopy".into()),
        Some(v) => Some(shadow::Sun::new(
            serde_json::from_value(v.clone()).map_err(error)?,
            &jobs,
            &frame,
            &dem,
        )?),
    };
    if opt.has("check") {
        return Ok(
            json!({"scope":"geo","format":if tiled{"3dtiles"}else{"glb"},
            "bounds":b,"area_km2":frame.half.x*frame.half.y*4e-6,"counts":counts,
            "levels":depth+1,"chunks":jobs.len(),"road_profile":if dem.roads.is_some(){"smooth"}else{"drape"}}),
        );
    }
    let build = Build {
        atlas,
        street,
        sun,
        canopy,
        architecture,
        relief,
        frame: &frame,
        dem: &dem,
        output,
        tiled,
        previous,
        cache,
        extra,
        seed,
    };
    let loaded = start.elapsed().as_secs_f64();
    if tiled {
        fs::create_dir(output).map_err(error)?
    }
    let tiles: BTreeMap<_, _> = jobs
        .par_iter()
        .map(|job| build.render(job).map(|t| (job.key(), t)))
        .collect::<Result<_>>()?;
    let mut bytes = tiles.values().map(|v| v.size).sum::<usize>();
    if tiled {
        if let Some(atlas) = &build.atlas {
            bytes += atlas.save_shared(output)?;
        }
        if let Some(lib) = build.street.as_ref().filter(|_| build.sun.is_none()) {
            bytes += lib.save_shared(output)?;
        }
        if canopy {
            for model in 0..2 {
                if features
                    .iter()
                    .any(|a| matches!(a.kind, Kind::Tree(_)) && trees::model(a) == model)
                {
                    save(output.join(trees::bark_filename(model)), trees::BARK[model])?;
                    bytes += trees::BARK[model].len();
                    for lod in 0..=depth.min(2) as usize {
                        let data = trees::PNG[model][lod];
                        save(output.join(trees::filename(model, lod)), data)?;
                        bytes += data.len();
                    }
                }
            }
        }
        let (mut root, _) = branch(&tiles, 0, 0, 0, depth, span);
        root["transform"] = json!(frame.transform.to_cols_array());
        let cache: BTreeMap<_, _> = tiles
            .iter()
            .map(|(key, t)| (format!("{key}.glb"), &t.meta))
            .collect();
        let path = output.join("tileset.json");
        save_json(
            &path,
            &json!({"asset":{"version":"1.1"},"geometricError":span,"root":root,
            "extras":{"generator":SCHEMA,"copyright":CREDIT,"geo":build.extra,"tiles":cache,"counts":counts}}),
        )?;
        bytes += path.metadata().map_err(error)?.len() as usize;
    }
    let reused = tiles.values().filter(|t| t.reused).count();
    let elapsed = start.elapsed().as_secs_f64();
    Ok(
        json!({"format":if tiled{"3dtiles"}else{"glb"},"path":output,"bounds":b,"area_km2":frame.half.x*frame.half.y*4e-6,
        "counts":counts,"bytes":bytes,"triangles":tiles.values().map(|t|t.triangles).sum::<usize>(),
        "leaf_triangles":jobs.iter().filter(|j|j.detail==0).map(|j|tiles[&j.key()].triangles).sum::<usize>(),
        "levels":depth+1,"chunks":tiles.len(),"reused":reused,"built":tiles.len()-reused,
        "load_s":loaded,"build_write_s":elapsed-loaded,"elapsed_s":elapsed,"delivery_allowed":false}),
    )
}
