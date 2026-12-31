//! Validate the Rust surface net as a single outward shell and retain
//! anatomical regions for attachments, contact checks and paint.
use super::*;
use shapes::Mesh;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Fusion<'a> {
    pub names: Vec<&'a str>,
    pub labels: Vec<u32>,
    pub report: Value,
    pub regions: HashMap<&'a str, Mesh>,
}

fn topology(mesh: &Mesh, labels: &[u32], names: &[&str]) -> Result<(Vec<usize>, Value)> {
    let faces = &mesh.indices;
    let n = mesh.points.len();
    if labels.len() != n || labels.iter().any(|&id| id as usize >= names.len()) {
        return Err("invalid fusion region".into());
    }
    let next = |i: usize| if i % 3 == 2 { i - 2 } else { i + 1 };
    let mut outgoing = vec![usize::MAX; n];
    let mut edges = Vec::with_capacity(faces.len());
    let mut owners = Vec::with_capacity(faces.len() / 3);
    let mut visible = vec![false; names.len()];
    let mut volume = 0.;
    let origin = mesh.points[0];
    for (i, face) in faces.chunks_exact(3).enumerate() {
        let [a, b, c] = [face[0], face[1], face[2]].map(|k| k as usize);
        let owner = if labels[b] == labels[c] {
            labels[b]
        } else {
            labels[a]
        } as usize;
        owners.push(owner);
        visible[owner] = true;
        let [x, y, z] = [a, b, c].map(|k| mesh.points[k] - origin);
        let normal = (y - x).cross(z - x);
        if normal == V::ZERO {
            return Err("collapsed fusion triangle".into());
        }
        volume += x.dot(normal);
        for k in 3 * i..3 * i + 3 {
            let (u, v) = (faces[k], faces[next(k)]);
            outgoing[u as usize] = k;
            edges.push((u.min(v), u.max(v), k as u32));
        }
    }
    if volume <= 0. || !volume.is_finite() {
        return Err("expected outward fusion shell".into());
    }
    if visible.contains(&false) {
        return Err("fusion has a fully buried part".into());
    }
    edges.sort_unstable();
    let mut twin = vec![0u32; faces.len()];
    let mut joins = BTreeMap::new();
    let mut previous = None;
    for pair in edges.chunks(2) {
        if pair.len() != 2 {
            return Err("unpaired fusion edge".into());
        }
        let [(a, b, i), (c, d, j)] = [pair[0], pair[1]];
        let (i, j) = (i as usize, j as usize);
        if (a, b) != (c, d) || faces[i] == faces[j] || previous == Some((a, b)) {
            return Err("unwelded or inconsistently oriented fusion edge".into());
        }
        previous = Some((a, b));
        twin[i] = j as u32;
        twin[j] = i as u32;
        let (p, q) = (owners[i / 3], owners[j / 3]);
        if p != q {
            *joins.entry((p.min(q), p.max(q))).or_insert(0usize) += 1;
        }
    }
    drop(edges);
    // Around a manifold vertex every outgoing half-edge belongs to one fan.
    let mut seen = vec![false; faces.len()];
    for start in outgoing {
        if start == usize::MAX {
            return Err("unused fusion vertex".into());
        }
        let mut k = start;
        while !seen[k] {
            seen[k] = true;
            k = next(twin[k] as usize);
        }
        if k != start {
            return Err("inconsistent fusion fan".into());
        }
    }
    if seen.contains(&false) {
        return Err("multiple surface fans at a fusion vertex".into());
    }
    let mut visited = vec![false; owners.len()];
    let mut stack = vec![0usize];
    while let Some(i) = stack.pop() {
        if visited[i] {
            continue;
        }
        visited[i] = true;
        for &j in &twin[i * 3..i * 3 + 3] {
            stack.push(j as usize / 3);
        }
    }
    if visited.contains(&false) {
        return Err("expected one closed fusion shell".into());
    }
    let shared: Vec<_> = joins
        .into_iter()
        .map(|((i, j), n)| json!([names[i], names[j], n]))
        .collect();
    Ok((
        owners,
        json!({"root":names[0],"parts":names,"vertices":n,"triangles":faces.len()/3,
        "edges":faces.len()/2,"closed":1,"open_or_nonmanifold":0,"inconsistent":0,"inward":0,
        "nonmanifold_vertices":0,"shared_edges":shared}),
    ))
}

fn ground(points: &mut [V], labels: &[u32], n: usize, z: f64, cell: f64) -> Result<()> {
    let mut bottoms = vec![f64::INFINITY; n];
    for (p, &k) in points.iter().zip(labels) {
        bottoms[k as usize] = bottoms[k as usize].min(p.z);
    }
    if (bottoms.iter().copied().fold(f64::INFINITY, f64::min) - z).abs() > cell {
        return Err("ground correction exceeds one cell".into());
    }
    for (p, &k) in points.iter_mut().zip(labels) {
        let lo = bottoms[k as usize];
        if (lo - z).abs() <= cell {
            p.z += (z - lo) * (1. - (p.z - lo) / (3. * cell)).clamp(0., 1.);
        }
        p.z = p.z.max(z) as f32 as f64;
    }
    Ok(())
}

pub(super) fn prepare<'a>(
    recipe: &'a Value,
    meshes: &mut HashMap<&'a str, Mesh>,
    links: &[joins::Pair<'a>],
) -> Result<Fusion<'a>> {
    let Some(cfg) = recipe.get("fusion") else {
        return Ok(Fusion::default());
    };
    fields(
        cfg,
        &[
            "parts", "cell_m", "radius_m", "joints", "ground_m", "tint", "backend", "surface",
        ],
    )?;
    let mut names = Vec::new();
    for item in list(&cfg["parts"], 2)? {
        let name = item.as_str().ok_or("expected fusion part name")?;
        if names.len() >= 128 || names.contains(&name) || !meshes.contains_key(name) {
            return Err("fuse 2..128 distinct organic skins".into());
        }
        names.push(name);
    }
    if let Some(joints) = cfg.get("joints") {
        fields(joints, &names[1..])?;
    }
    let radius = number(&cfg["radius_m"])?;
    let cell = positive(cfg, "cell_m")?;
    if radius < 0. {
        return Err("negative fusion radius".into());
    }
    let mut header = Vec::new();
    let mut raw = Vec::<[f32; 3]>::new();
    for (i, &name) in names.iter().enumerate() {
        let mesh = &meshes[name];
        if raw.len() + mesh.indices.len() > 6_000_000 {
            return Err("reduce fusion input to 2M triangles".into());
        }
        let settings = &cfg["joints"][name];
        if cfg["joints"].get(name).is_some() {
            fields(settings, &["radius_m", "center_m", "reach_m"])?;
            if settings.get("center_m").is_some() != settings.get("reach_m").is_some()
                || settings.get("center_m").is_some() && settings.get("radius_m").is_none()
            {
                return Err("provide joint radius_m and optional center_m + reach_m".into());
            }
        }
        let r = scalar(settings, "radius_m", if i == 0 { 0. } else { radius })?;
        let mut part = json!({"faces":mesh.indices.len()/3,"radius_m":r});
        if let Some(c) = settings.get("center_m") {
            part["center_m"] = json!(point(c)?.to_array());
            part["reach_m"] = json!(positive(settings, "reach_m")?);
            part["base_m"] = json!(r.min(radius));
        }
        header.push(part);
        raw.extend(
            mesh.indices
                .iter()
                .map(|&k| mesh.points[k as usize].as_vec3().to_array()),
        );
    }
    for &(a, b) in links {
        if names.contains(&a) && names.contains(&b) {
            joins::verify(&meshes[a], &meshes[b], (a, b))?;
        }
    }
    let mut plan = json!({"cell_m":cell,"parts":header});
    for key in ["surface", "backend"] {
        if let Some(v) = cfg.get(key) {
            plan[key] = v.clone();
        }
    }
    let net = crate::skin::fuse(&plan, bytemuck::cast_slice(&raw))?;
    drop(raw);
    let mut mesh = Mesh {
        points: net.xyz.into_iter().map(|v| v.as_dvec3()).collect(),
        indices: net.faces.into_flattened(),
    };
    if let Some(z) = cfg.get("ground_m") {
        ground(&mut mesh.points, &net.labels, names.len(), number(z)?, cell)?;
    }
    let (owners, mut report) = topology(&mesh, &net.labels, &names)?;
    report["cell_m"] = json!(cell);
    report["sampling"] = net.stats;
    let mut regions = HashMap::new();
    for &(a, b) in links {
        match (names.contains(&a), names.contains(&b)) {
            (true, true) => {
                let shared = list(&report["shared_edges"], 0)?;
                if !shared
                    .iter()
                    .any(|p| (p[0] == a && p[1] == b) || (p[0] == b && p[1] == a))
                {
                    return Err(format!("no shared fusion edge for {a} and {b}"));
                }
            }
            (true, false) => {
                regions.insert(a, Mesh::default());
            }
            (false, true) => {
                regions.insert(b, Mesh::default());
            }
            _ => (),
        }
    }
    // Store only the regions needed for post-fusion contact checks with external parts.
    if !regions.is_empty() {
        let mut remap = HashMap::new();
        for (tri, owner) in mesh.indices.chunks_exact(3).zip(owners) {
            if let Some(region) = regions.get_mut(names[owner]) {
                for &k in tri {
                    let i = remap.entry((owner, k)).or_insert_with(|| {
                        region.points.push(mesh.points[k as usize]);
                        region.points.len() as u32 - 1
                    });
                    region.indices.push(*i);
                }
            }
        }
    }
    for name in &names[1..] {
        meshes.remove(name);
    }
    meshes.insert(names[0], mesh);
    Ok(Fusion {
        names,
        labels: net.labels,
        report,
        regions,
    })
}
