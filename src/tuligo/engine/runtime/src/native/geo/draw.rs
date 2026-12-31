use super::*;
use glb::Mesh;
use osm::Kind;

// Clip each overlay to the same two triangles used by the elevation grid, so
// long park and road faces cannot disappear below a hill or fly over a valley.
fn cut(poly: &[P], normal: P, bias: f64) -> Vec<P> {
    let mut out = Vec::with_capacity(poly.len() + 1);
    let Some(&mut_a) = poly.last() else {
        return out;
    };
    let mut a = mut_a;
    let mut da = a.dot(normal) - bias;
    for &b in poly {
        let db = b.dot(normal) - bias;
        if (da < 0.) != (db < 0.) {
            out.push(a.lerp(b, da / (da - db)))
        }
        if db >= 0. {
            out.push(b)
        }
        a = b;
        da = db;
    }
    out
}
struct Painter<'a> {
    district: Option<&'a facade::District>,
    relief: Option<facade::Relief>,
    frame: &'a Frame,
    grid: &'a Grid,
    mesh: Mesh,
    detail: u32,
    street_surfaces: bool,
}
impl Painter<'_> {
    fn xyz(&self, p: V) -> V {
        self.frame.enu(p.truncate(), p.z)
    }
    fn drape(&mut self, poly: &[P], mat: usize, lift: f64) {
        // Clipping already aligns all layers with the terrain triangles.
        // Keep their order with millimetre offsets in street-level shots.
        let lift = if self.street_surfaces {
            lift * 0.1
        } else {
            lift
        };
        let g = self.grid;
        let (lo, hi) = osm::extents(poly);
        let index = |p: P| ((p - g.lo) / g.step).clamp(P::ZERO, P::splat(g.n as f64));
        let (start, end) = (index(lo).floor().as_uvec2(), index(hi).ceil().as_uvec2());
        for j in start.y..end.y {
            let y = g.lo.y + j as f64 * g.step.y;
            let row = cut(&cut(poly, P::Y, y), -P::Y, -y - g.step.y);
            if row.len() < 3 {
                continue;
            }
            let (a, b) = osm::extents(&row);
            for i in index(a).x.floor() as usize..index(b).x.ceil() as usize {
                let x = g.lo.x + i as f64 * g.step.x;
                let cell = cut(&cut(&row, P::X, x), -P::X, -x - g.step.x);
                if cell.len() < 3 {
                    continue;
                }
                let diag = P::new(g.step.y, -g.step.x);
                for n in [diag, -diag] {
                    let piece = cut(&cell, n, P::new(x, y).dot(n));
                    if piece.len() < 3 {
                        continue;
                    }
                    let points: Vec<_> = piece
                        .iter()
                        .map(|&p| self.frame.enu(p, g.height(p) + lift))
                        .collect();
                    for k in 2..points.len() {
                        let (a, b, c) = (points[0], points[k - 1], points[k]);
                        if (b - a).cross(c - a).z > 0. {
                            self.mesh.face(mat, &[a, b, c], None)
                        } else {
                            self.mesh.face(mat, &[a, c, b], None)
                        }
                    }
                }
            }
        }
    }
    fn terrain(&mut self, skirts: bool) {
        let g = self.grid;
        for y in 0..g.n {
            for x in 0..g.n {
                let [a, b, c, d] = [(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)]
                    .map(|(i, j)| self.xyz(g.point(i, j)));
                self.mesh.face(0, &[a, b, c], None);
                self.mesh.face(0, &[a, c, d], None);
                if skirts {
                    for (edge, u, v) in [
                        (x == 0, d, a),
                        (y == 0, a, b),
                        (x + 1 == g.n, b, c),
                        (y + 1 == g.n, c, d),
                    ] {
                        if edge {
                            let drop = V::Z * (g.step.max_element() * 0.5);
                            self.mesh.face(0, &[u, v, v - drop, u - drop], None)
                        }
                    }
                }
            }
        }
    }
    fn tree(&mut self, p: P, h: f64) {
        let origin = self.frame.enu(p, self.grid.height(p));
        let mat = 7 + ((p.x + p.y).abs() as usize % 3);
        let trunk = h * 0.36;
        let count = 6;
        let circle = |i: usize| {
            let (s, c) = (std::f64::consts::TAU * i as f64 / count as f64).sin_cos();
            V::new(c, s, 0.)
        };
        let point = |d: V, r: f64, z: f64| origin + d * r + V::Z * z;
        for i in 0..count {
            let (u, v) = (circle(i), circle(i + 1));
            let ring = |d: V| {
                [
                    point(d, 0.15, -0.25),
                    point(d, 0.15, trunk),
                    point(d, h * 0.23, trunk),
                    point(d, h * 0.36, h * 0.61),
                    point(d, h * 0.24, h * 0.88),
                ]
            };
            let (a, b) = (ring(u), ring(v));
            for k in [0, 2, 3] {
                self.mesh.face(
                    if k == 0 { 6 } else { mat },
                    &[a[k], b[k], b[k + 1], a[k + 1]],
                    None,
                )
            }
            self.mesh.face(mat, &[a[4], b[4], origin + V::Z * h], None);
            self.mesh
                .face(mat, &[b[2], a[2], origin + V::Z * (h * 0.26)], None);
        }
    }
    fn road(&mut self, feature: &Feature, w: f64, path: bool) {
        let r = &feature.rings[0];
        let markings = self
            .district
            .and_then(|d| d.get(&feature.id))
            .copied()
            .unwrap_or_default();
        let mut previous = None;
        for edge in r.windows(2) {
            let (a, b) = (edge[0], edge[1]);
            let Some(dir) = (b - a).try_normalize() else {
                continue;
            };
            let along = dir * (w * 0.12);
            let n = dir.perp() * w * 0.5;
            let (mat, lift) = if path { (PATH, 0.105) } else { (ROAD, 0.15) };
            self.drape(
                &[a - along - n, b + along - n, b + along + n, a - along + n],
                mat,
                lift,
            );
            if let Some(prev) = previous {
                for s in [-1., 1.] {
                    self.drape(&[a, a + prev * s, a + n * s], mat, lift)
                }
            }
            previous = Some(n);
            if !markings.crossing && (path || markings.lanes < 2) {
                continue;
            }
            let length = a.distance(b);
            // Only generate stripes close to this tile. Compute phase relative
            // to the whole OSM segment to keep markings continuous across tiles.
            let half = self.grid.step * self.grid.n as f64 * 0.5;
            let center_distance = (self.grid.lo + half - a).dot(dir);
            let reach = half.length() + w + 4.;
            let start = (center_distance - reach).max(0.);
            let end = (center_distance + reach).min(length);
            if start >= end {
                continue;
            }
            let mut stripe = |center: P, span: P, side: P, lift: f64| {
                self.drape(
                    &[
                        center - span - side,
                        center + span - side,
                        center + span + side,
                        center - span + side,
                    ],
                    25,
                    lift,
                );
            };
            if markings.crossing {
                for k in start.floor() as usize..end.ceil() as usize {
                    let distance = k as f64 + 0.5;
                    if distance < length - 0.25 {
                        stripe(
                            a + dir * distance,
                            dir * 0.24,
                            dir.perp() * (w * 0.7).min(2.4),
                            0.193,
                        );
                    }
                }
            } else {
                for k in 1..markings.lanes {
                    let offset = n * (2. * f64::from(k) / f64::from(markings.lanes) - 1.);
                    for j in (start / 9.).floor() as usize..(end / 9.).ceil() as usize {
                        let distance = j as f64 * 9. + 4.5;
                        if distance < length - 2.5 {
                            stripe(
                                a + dir * distance + offset,
                                dir * 1.46,
                                dir.perp() * 0.075,
                                0.175,
                            );
                        }
                    }
                }
            }
        }
    }
    fn polygon(&mut self, a: &Feature) -> Result<()> {
        let mut flat = vec![];
        let mut holes = vec![];
        for (i, r) in a.rings.iter().enumerate() {
            if i > 0 {
                holes.push(flat.len() / 2)
            }
            for p in &r[..r.len() - 1] {
                flat.extend(p.to_array())
            }
        }
        let indices = earcutr::earcut(&flat, &holes, 2).map_err(error)?;
        let xy = |i: usize| P::new(flat[2 * i], flat[2 * i + 1]);
        match &a.kind {
            Kind::Area(mat) => {
                for tri in indices.chunks_exact(3) {
                    self.drape(
                        &[xy(tri[0]), xy(tri[1]), xy(tri[2])],
                        *mat,
                        if *mat == GREEN { 0.048 } else { 0.085 },
                    );
                }
            }
            Kind::Block {
                base,
                h,
                min,
                style,
                source,
                bin,
                part,
            } => {
                if indices.is_empty() {
                    return Err(format!("Untriangulable OSM building {}", a.id));
                }
                let top = base + h;
                let bottom = if *min > 0. {
                    base + min
                } else {
                    a.rings
                        .iter()
                        .flatten()
                        .map(|&p| self.grid.height(p))
                        .fold(*base, f64::min)
                        - 0.45
                };
                let roof = |i| self.frame.enu(xy(i), top);
                let first = self.mesh.roof_cursor();
                for t in indices.chunks_exact(3) {
                    self.mesh
                        .face(ROOF, &[roof(t[0]), roof(t[1]), roof(t[2])], None);
                }
                let roof_count = self.mesh.roof_cursor() - first;
                let design = self
                    .district
                    .map(|district| facade::Style::infer(district, a.id, *h, *min, *style));
                if let Some(form) = design.as_ref().filter(|s| s.flat) {
                    let area =
                        |t: &[usize]| (xy(t[1]) - xy(t[0])).perp_dot(xy(t[2]) - xy(t[0])).abs();
                    if let Some(t) = indices
                        .chunks_exact(3)
                        .max_by(|a, b| area(a).total_cmp(&area(b)))
                    {
                        form.equipment(&mut self.mesh, [roof(t[0]), roof(t[1]), roof(t[2])]);
                    }
                }
                if *min > 0. {
                    let under = |i| self.frame.enu(xy(i), bottom);
                    for t in indices.chunks_exact(3) {
                        self.mesh
                            .face(ROOF, &[under(t[2]), under(t[1]), under(t[0])], None)
                    }
                }
                let detail = self.relief.filter(|opt| design.is_some() && opt.applies(a));
                let initial = self.mesh.trim_pieces;
                let initial_openings = self.mesh.openings;
                for (k, r) in a.rings.iter().enumerate() {
                    let reverse =
                        (r.windows(2).map(|w| w[0].perp_dot(w[1])).sum::<f64>() < 0.) ^ (k != 0);
                    for w in r.windows(2) {
                        let (p, q) = if reverse { (w[1], w[0]) } else { (w[0], w[1]) };
                        let uv = (self.detail == 0).then(|| {
                            [
                                (p.distance(q) / 3.1).round().max(1.),
                                ((top - bottom) / 3.35).round().max(1.),
                            ]
                        });
                        let wall = [(p, bottom), (q, bottom), (q, top), (p, top)]
                            .map(|(p, z)| self.frame.enu(p, z));
                        if let Some(form) = &design {
                            form.wall(
                                &mut self.mesh,
                                wall,
                                detail.filter(|opt| k == 0 && opt.near(p, q)),
                                |u| self.grid.height(p.lerp(q, u)) - bottom,
                            )?;
                        } else {
                            self.mesh.face(10 + style, &wall, uv)
                        }
                    }
                }
                if self.detail == 0 {
                    self.mesh.buildings.push(json!({
                        "osm_id":a.id, "part":part, "height_m":h, "height_source":source,
                        "base_m":base, "bin":bin, "roof_first_triangle":first, "roof_triangles":roof_count
                    }));
                    if let Some(counts) = self.mesh.openings.delta(initial_openings) {
                        self.mesh.buildings.last_mut().unwrap()["facade_openings"] = counts;
                    }
                    if self.mesh.trim_pieces > initial {
                        self.mesh.buildings.last_mut().unwrap()["inferred_trim_pieces"] =
                            json!(self.mesh.trim_pieces - initial);
                    }
                    if let Some(form) = design {
                        self.mesh.buildings.last_mut().unwrap()["inferred_facade"] =
                            json!(form.material);
                    }
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }
}
pub(super) fn emit(
    f: &Frame,
    g: &Grid,
    items: &[&Feature],
    detail: u32,
    skirts: bool,
    district: Option<&facade::District>,
    relief: Option<facade::Relief>,
    canopy: bool,
    atlas: Option<atlas::Library>,
    street_surfaces: bool,
) -> Result<Mesh> {
    let mut painter = Painter {
        street_surfaces,
        district,
        relief,
        frame: f,
        grid: g,
        detail,
        mesh: Mesh::new(atlas),
    };
    painter.terrain(skirts);
    for a in items {
        match a.kind {
            Kind::Road(w, path) => painter.road(a, w, path),
            Kind::Tree(h) if canopy => {
                let p = a.center();
                painter.mesh.forest.add(a, f.enu(p, g.height(p)), h as f32);
            }
            Kind::Tree(h) => painter.tree(a.center(), h),
            _ => painter.polygon(a)?,
        }
    }
    Ok(painter.mesh)
}
