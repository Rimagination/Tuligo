//! Static GLB editing. Work per primitive so a collapse never crosses a material.
//! Endpoints retain their original attribute tuples and indices are compacted on write.
use super::*;
use glam::DVec3 as V;
use rayon::prelude::ParallelSliceMut;
use std::collections::{HashMap, HashSet};
pub(super) mod author;
mod glb;
mod repair;
mod simplify;
mod surface;
use surface::{Face, Mesh, Stream};
#[cfg(test)]
mod tests;

#[derive(Default)]
struct Stats {
    triangles: usize,
    vertices: usize,
    boundary: usize,
    nonmanifold: usize,
    inconsistent: usize,
    components: usize,
    inward: usize,
}
impl Stats {
    fn json(&self) -> Value {
        json!({"triangles":self.triangles, "vertices":self.vertices,
        "boundary_edges":self.boundary,"nonmanifold_edges":self.nonmanifold,
        "inconsistent_edges":self.inconsistent,"components":self.components,"inward":self.inward})
    }
}
fn measure(meshes: &[Mesh]) -> Result<Value> {
    let mut stats = Stats::default();
    for mesh in meshes {
        mesh.topology(&mut stats)?;
    }
    if stats.nonmanifold + stats.inconsistent + stats.inward > 0 {
        return Err("invalid resulting mesh topology".into());
    }
    Ok(stats.json())
}
fn levels(s: Option<&str>) -> Result<Vec<f64>> {
    let mut ratios = vec![];
    if let Some(s) = s {
        let mut last = 1.0;
        for item in s.split(',') {
            let v = item.parse::<f64>().map_err(error)?;
            if !(v > 0. && v < last) || ratios.len() >= 8 {
                return Err("use up to 8 descending LOD ratios between 0 and 1".into());
            }
            ratios.push(v);
            last = v;
        }
    }
    Ok(ratios)
}
pub(super) fn run(opt: &Options) -> Result<Value> {
    let start = std::time::Instant::now();
    let ratios = levels(opt.value("lod"))?;
    let fill = if opt.has("fill") {
        opt.int("fill", &Value::Null, 0, 64)? as usize
    } else {
        0
    };
    let islands = if opt.has("islands") {
        opt.int("islands", &Value::Null, 0, 1_000_000)? as usize
    } else {
        0
    };
    if (1..3).contains(&fill) {
        return Err("--fill expects 3..64".into());
    }
    let dir = Path::new(&opt.paths[1]);
    if dir.exists() {
        return Err("mesh needs a new output directory".into());
    }
    let input = read(&opt.paths[0])?;
    let buf = geometry::Buffer::parse(&input)?;
    let mut meshes = glb::decode(&buf)?;
    let mut before = Stats::default();
    let mut changes = repair::Changes::default();
    for mesh in &mut meshes {
        mesh.repair(&mut before, &mut changes, fill, islands)?;
    }
    let mut repaired = measure(&meshes)?;
    let original: Vec<usize> = meshes.iter().map(|m| m.faces.len()).collect();
    let repaired_bytes = glb::encode(&buf, &meshes)?;
    fs::create_dir(dir).map_err(error)?;
    save(dir.join("repaired.glb"), &repaired_bytes)?;
    repaired["bytes"] = json!(repaired_bytes.len());
    drop(repaired_bytes);
    repaired["elapsed_s"] = json!(start.elapsed().as_secs_f64());
    let mut lods = Vec::new();
    let mut quadrics = Vec::new();
    for (i, ratio) in ratios.iter().enumerate() {
        let t = std::time::Instant::now();
        if quadrics.is_empty() {
            quadrics = meshes.iter().map(Mesh::quadrics).collect();
        }
        let mut requested = 0;
        for ((m, q), n) in meshes.iter_mut().zip(&mut quadrics).zip(&original) {
            let goal = ((*n as f64 * ratio).round() as usize).max(1);
            requested += goal;
            m.simplify(q, goal);
        }
        let mut stats = measure(&meshes)?;
        let path = format!("lod-{}.glb", i + 1);
        let bytes = glb::encode(&buf, &meshes)?;
        save(dir.join(&path), &bytes)?;
        stats["path"] = json!(path);
        stats["ratio"] = json!(ratio);
        stats["target_triangles"] = json!(requested);
        stats["bytes"] = json!(bytes.len());
        stats["elapsed_s"] = json!(t.elapsed().as_secs_f64());
        lods.push(stats);
    }
    let report = json!({"before":before.json(),"repaired":repaired,"changes":changes.json(),"lods":lods,
        "primitives":meshes.len(),"elapsed_s":start.elapsed().as_secs_f64(),"delivery_allowed":false});
    save_json(&dir.join("report.json"), &report)?;
    Ok(report)
}
