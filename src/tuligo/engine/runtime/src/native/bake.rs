//! Rust-only orthographic projection and static PBR texture baking.
use super::*;
use glam::{Vec2, Vec3};
use rayon::prelude::*;
use std::time::Instant;
mod asset;
mod atlas;
mod cache;
mod finish;
mod paint;
mod seams;
#[cfg(test)]
mod tests;
mod views;

#[derive(Clone, Copy, Debug)]
struct Tri {
    p: [Vec3; 3],
    n: [Vec3; 3],
    uv: Option<[Vec2; 3]>,
    mat: usize,
    group: usize,
}
#[derive(Debug)]
struct Material {
    name: String,
    color: Vec3,
    rough: f32,
    metal: f32,
    selected: bool,
}
#[derive(Clone, Copy, Default)]
struct Pixel {
    color: [u8; 3],
    mr: [u8; 3],
    normal: [u8; 3],
    dirs: u8,
    edited: bool,
}
fn fields(v: &Value, allowed: &[&str]) -> Result<()> {
    for k in v.as_object().ok_or("expected bake object")?.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(format!("unknown bake field or material {k}"));
        }
    }
    Ok(())
}
fn num(v: &Value, k: &str, default: f32, min: f32, max: f32) -> Result<f32> {
    let Some(value) = v.get(k) else {
        return Ok(default);
    };
    value
        .as_f64()
        .map(|x| x as f32)
        .filter(|x| (min..=max).contains(x))
        .ok_or_else(|| format!("{k} must be in {min}..{max}"))
}
fn interp(v: [Vec3; 3], b: Vec3) -> Vec3 {
    v[0] * b.x + v[1] * b.y + v[2] * b.z
}
fn bary([a, b, c]: [Vec2; 3], p: Vec2) -> Option<Vec3> {
    let (u, v, w) = (b - a, c - a, p - a);
    let d = u.perp_dot(v);
    if d.abs() < 1e-12 {
        return None;
    }
    let x = w.perp_dot(v) / d;
    let y = u.perp_dot(w) / d;
    Some(Vec3::new(1. - x - y, x, y))
}
fn raster(tri: [Vec2; 3], n: usize, mut visit: impl FnMut(usize, Vec3)) {
    let [a, b, c] = tri;
    let lo = (a.min(b).min(c) - Vec2::splat(0.5))
        .ceil()
        .max(Vec2::ZERO)
        .as_uvec2();
    let hi = (a.max(b).max(c) - Vec2::splat(0.5))
        .floor()
        .min(Vec2::splat(n as f32 - 1.))
        .as_ivec2();
    for y in lo.y as i32..=hi.y {
        for x in lo.x as i32..=hi.x {
            if let Some(w) = bary(tri, Vec2::new(x as f32 + 0.5, y as f32 + 0.5)) {
                if w.min_element() >= -1e-6 {
                    visit(y as usize * n + x as usize, w);
                }
            }
        }
    }
}
fn new_dir(out: &Path) -> Result<()> {
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent).map_err(error)?;
    }
    fs::create_dir(out).map_err(|e| format!("use a new output folder {}: {e}", out.display()))
}
pub(super) fn project(o: &Options) -> Result<Value> {
    let t = Instant::now();
    let size = o.int("size", &Value::Null, 512, 2048)? as usize;
    let (tris, _) = asset::decode(&read(&o.paths[0])?, &[])?;
    let cams = views::build(&tris, size)?;
    let out = Path::new(&o.paths[1]);
    new_dir(out)?;
    views::export(&out.join("views"), &cams, &tris)?;
    let r = json!({"output":out,"triangles":tris.len(),"views":views::info(&cams),"elapsed_s":t.elapsed().as_secs_f64()});
    save_json(&out.join("report.json"), &r)?;
    Ok(r)
}

fn coordinates(
    tris: &[Tri],
    mats: &[Material],
    n: usize,
    pad: usize,
    mode: &str,
) -> Result<(Vec<[Vec2; 3]>, Value)> {
    let ids: Vec<_> = tris
        .iter()
        .enumerate()
        .filter_map(|(i, t)| mats[t.mat].selected.then_some(i))
        .collect();
    if ids.is_empty() {
        return Err("select at least one used material".into());
    }
    let mut uv = vec![[Vec2::ZERO; 3]; tris.len()];
    let report = match mode {
        "auto" => {
            let active = ids.iter().map(|&i| tris[i]).collect::<Vec<_>>();
            let (charts, r) = atlas::unwrap(&active, n, pad)?;
            for (i, q) in ids.into_iter().zip(charts) {
                uv[i] = q;
            }
            r
        }
        "uv0" => {
            for i in ids {
                let q = tris[i]
                    .uv
                    .ok_or("bake uv0 requires TEXCOORD_0 on selected meshes")?;
                if q.iter()
                    .any(|v| v.min_element() < 0. || v.max_element() > 1.)
                    || (q[1] - q[0]).perp_dot(q[2] - q[0]).abs() < 1e-15
                {
                    return Err("UV0 outside [0,1] or collapsed, choose auto".into());
                }
                uv[i] = q;
            }
            json!({"source":"uv0"})
        }
        _ => return Err("uv must be auto or uv0".into()),
    };
    Ok((uv, report))
}
#[derive(Clone, Copy)]
struct Hit {
    face: u32,
    xy: Vec2,
}
const EMPTY: u32 = u32::MAX;
fn cover(uv: &[[Vec2; 3]], size: usize) -> Result<(Vec<Hit>, usize)> {
    let mut pixels = vec![
        Hit {
            face: EMPTY,
            xy: Vec2::ZERO
        };
        size * size
    ];
    let mut tiny = Vec::new();
    for (i, &q) in uv.iter().enumerate() {
        if q[0] == q[1] && q[0] == q[2] {
            continue;
        }
        let tri = q.map(|p| p * size as f32);
        let mut hits = 0;
        let mut conflict = false;
        raster(tri, size, |j, w| {
            let prev = pixels[j];
            if prev.face != EMPTY
                && w.min_element() > 1e-4
                && prev.xy.min_element() > 1e-4
                && prev.xy.element_sum() < 0.9999
            {
                conflict = true;
            }
            hits += 1;
            pixels[j] = Hit {
                face: i as u32,
                xy: w.truncate(),
            };
        });
        if conflict {
            return Err(format!(
                "UV overlap at triangle {i}, use separate islands or auto"
            ));
        }
        if hits == 0 {
            tiny.push(i);
        }
    }
    let mut missed = 0;
    // Thin triangles can miss every texel centre. Seed an empty pixel
    // without overwriting samples from a neighbour.
    for i in tiny {
        let q = uv[i];
        let p = ((q[0] + q[1] + q[2]) * (size as f32 / 3.)).as_uvec2();
        let j = (p.y as usize).min(size - 1) * size + (p.x as usize).min(size - 1);
        if pixels[j].face == EMPTY {
            pixels[j] = Hit {
                face: i as u32,
                xy: Vec2::splat(1. / 3.),
            };
        } else {
            missed += 1;
        }
    }
    Ok((pixels, missed))
}
// Synchronous propagation: a pixel contributed by this iteration must
// not seed another one until the next ring, independent of scan order.
fn bleed(img: &mut [Pixel], hits: &mut [Hit], size: usize, pad: usize) {
    for _ in 0..pad {
        let mut ring = Vec::new();
        for (i, h) in hits.iter().enumerate() {
            if h.face != EMPTY {
                continue;
            }
            let x = i % size;
            for j in [
                i.wrapping_sub(size),
                i + size,
                if x > 0 { i - 1 } else { i },
                if x + 1 < size { i + 1 } else { i },
            ] {
                if j < hits.len() && hits[j].face != EMPTY {
                    ring.push((i, j));
                    break;
                }
            }
        }
        if ring.is_empty() {
            break;
        }
        for (i, j) in ring {
            img[i] = img[j];
            hits[i] = hits[j];
        }
    }
}
fn png(img: &[Pixel], size: usize, compact: bool, key: fn(&Pixel) -> [u8; 3]) -> Result<Vec<u8>> {
    crate::parallel_png::atlas(img, size, compact, key).map_err(error)
}

pub(super) fn run(o: &Options) -> Result<Value> {
    let start = Instant::now();
    let data = read(&o.paths[0])?;
    bake_inner(
        data,
        &o.paths[1],
        Path::new(&o.paths[2]),
        start,
        o.value("previous").map(Path::new),
    )
    .map(|(_, report)| report)
}
pub(super) fn bake(data: Vec<u8>, plan: &str, out: &Path, t0: Instant) -> Result<(Vec<u8>, Value)> {
    bake_inner(data, plan, out, t0, None)
}
fn bake_inner(
    data: Vec<u8>,
    plan: &str,
    out: &Path,
    t0: Instant,
    previous: Option<&Path>,
) -> Result<(Vec<u8>, Value)> {
    let cfg = load(plan)?;
    fields(
        &cfg,
        &[
            "size",
            "view_size",
            "padding",
            "select",
            "uv",
            "power",
            "deghost",
            "compression",
            "finish",
            "cache",
            "materials",
            "views",
            "export_views",
        ],
    )?;
    let root = Path::new(plan).parent().unwrap_or_else(|| Path::new("."));
    if out.try_exists().map_err(error)? {
        return Err("bake needs a new output directory".into());
    }
    let int = |k: &str, default, min, max| -> Result<usize> {
        let v = cfg
            .get(k)
            .map_or(Some(default), Value::as_u64)
            .filter(|v| (min..=max).contains(v))
            .ok_or_else(|| format!("{k} must be {min}..{max}"))?;
        Ok(v as usize)
    };
    let compact = match cfg.get("compression").map(Value::as_str) {
        None | Some(Some("compact")) => true,
        Some(Some("fast")) => false,
        _ => return Err("compression must be compact or fast".into()),
    };
    let size = int("size", 1024, 32, 4096)?;
    let pad = int("padding", 4, 0, 16)?;
    let view_size = int("view_size", 512, 16, 2048)?;
    let mode = cfg
        .get("uv")
        .map_or(Some("auto"), Value::as_str)
        .ok_or("invalid uv")?;
    let export = cfg
        .get("export_views")
        .map_or(Some(false), Value::as_bool)
        .ok_or("expected boolean export_views")?;
    let names: Vec<String> = cfg
        .get("select")
        .map(|v| serde_json::from_value(v.clone()).map_err(error))
        .transpose()?
        .unwrap_or_default();
    if cfg.get("select").is_some() && names.is_empty() {
        return Err("empty material selection".into());
    }
    let (tris, mut mats) = asset::decode(&data, &names)?;
    let mut paint = paint::Paint::load(&data, &mats, root, &cfg, &tris)?;
    // Preserve existing textures and authored UVs outside the generated layers.
    if cfg.get("finish").is_some() && cfg.get("views").is_none() {
        for (id, m) in mats.iter_mut().enumerate() {
            if paint.finishes.layers[id].is_none() && cfg["materials"].get(&m.name).is_none() {
                m.selected = false;
            }
        }
        if !mats.iter().any(|m| m.selected) {
            return Err(
                "no eligible finish slots, mapped or disabled surfaces are preserved".into(),
            );
        }
    }
    let mut cache = cache::Cache::open(
        &cfg,
        previous,
        &data,
        &mats,
        tris.len(),
        size,
        &paint.finishes.report,
    )?;
    let saved = cache.as_mut().and_then(|c| c.layout.take());
    let start = Instant::now();
    let (cams, layout) = rayon::join(
        || views::build(&tris, view_size),
        || match saved {
            Some(layout) => Ok(layout),
            None => coordinates(&tris, &mats, size, pad, mode),
        },
    );
    let (cams, (uv, layout)) = (cams?, layout?);
    let raster_start = Instant::now();
    let (mut hits, missed) = cover(&uv, size)?;
    let shade_start = Instant::now();
    let mut img: Vec<_> = hits
        .par_iter()
        .enumerate()
        .map(|(index, h)| {
            if h.face == EMPTY {
                return Pixel {
                    normal: [128, 128, 255],
                    mr: [255, 128, 0],
                    ..Pixel::default()
                };
            }
            let i = h.face as usize;
            let tr = &tris[i];
            if let Some(p) = cache.as_ref().and_then(|c| c.sample(index, tr.mat)) {
                return p;
            }
            let b = h.xy.extend(1. - h.xy.element_sum());
            paint.shade(i, tr, &mats[tr.mat], b, uv[i], &cams)
        })
        .collect();
    let mut covered = 0usize;
    let mut hidden = 0usize;
    let mut edited = 0usize;
    let mut multi = 0usize;
    for (p, h) in img.iter().zip(&hits) {
        if h.face == EMPTY {
            continue;
        }
        covered += 1;
        hidden += usize::from(p.dirs == 0);
        edited += usize::from(p.edited);
        multi += usize::from(p.dirs.count_ones() > 1);
    }
    if covered == 0 {
        return Err("no texture coverage".into());
    }
    let cache_report = if let Some(c) = cache {
        new_dir(out)?;
        Some(c.store(out, &img, &mats, &uv, &layout)?)
    } else {
        None
    };
    paint.finishes.calibrate(&mut img, &hits, &tris, &mats)?;
    bleed(&mut img, &mut hits, size, pad);
    let matched = if mode == "auto" && pad >= 2 {
        seams::reconcile(&mut img, &hits, &tris, &uv, size)
    } else {
        0
    };
    drop(hits);
    let encode = Instant::now();
    let (a, (b, c)) = rayon::join(
        || png(&img, size, compact, |p| p.color),
        || {
            rayon::join(
                || png(&img, size, compact, |p| p.mr),
                || png(&img, size, compact, |p| p.normal),
            )
        },
    );
    let (color, mr, normal) = (a?, b?, c?);
    let packed = Instant::now();
    let result = asset::encode(&data, &tris, &uv, [&color, &mr, &normal])?;
    let check = geometry::inspect(&result, None)?;
    if cache_report.is_none() {
        new_dir(out)?;
    }
    for (path, bytes) in [
        ("basecolor.png", &color),
        ("mr.png", &mr),
        ("normal.png", &normal),
        ("model.glb", &result),
    ] {
        save(out.join(path), bytes)?;
    }
    if export {
        views::export(&out.join("views"), &cams, &tris)?;
    }
    let report = json!({"output":out,"triangles":tris.len(),"output_triangles":check["triangles"],"bytes":result.len(),"size":size,"padding":pad,"uv":mode,"layout":layout,
        "deghost":cfg["deghost"].as_f64().unwrap_or(1.),"compression":if compact {"compact"} else {"fast"},"texture_bytes":color.len()+mr.len()+normal.len(),
        "selected":mats.iter().filter(|m|m.selected).map(|m|&m.name).collect::<Vec<_>>(),
        "views":views::info(&cams),"exported_views":export,
        "matched_seams":matched,"coverage":{"texels":covered,"multi_view":multi,"hidden":hidden,"painted":edited,"subpixel_faces_without_own_texel":missed},
        "timing":{"load_s":(start-t0).as_secs_f64(),"project_and_layout_s":(raster_start-start).as_secs_f64(),"raster_s":(shade_start-raster_start).as_secs_f64(),"shade_pad_s":(encode-shade_start).as_secs_f64(),"png_s":(packed-encode).as_secs_f64(),"pack_write_s":packed.elapsed().as_secs_f64()},
        "elapsed_s":t0.elapsed().as_secs_f64(),"delivery_allowed":false});
    let mut report = report;
    if cfg.get("finish").is_some() {
        report["crease_edges"] = json!(paint.finishes.edge_count());
        report["finish"] = paint.finishes.report;
    }
    if let Some(meta) = cache_report {
        report["surface_cache"] = meta;
    }
    save_json(&out.join("report.json"), &report)?;
    Ok((result, report))
}
