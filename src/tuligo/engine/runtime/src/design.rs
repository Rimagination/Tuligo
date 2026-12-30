//! Architectural studies on the same static GLB read by the renderer.
//! The public API validates the request shape. All distances here are world metres, Z up.
use crate::{edit::Source, model};
use glam::{DMat4, DQuat, DVec3 as V};
use rayon::prelude::*;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::Path,
};

type Result<T> = std::result::Result<T, String>;
type Scene = BTreeMap<String, Part>;
type History = BTreeMap<String, Value>;
const EPS: f64 = 1e-5;

fn xyz(v: &Value) -> V {
    V::from_array(model::array(v, [0.; 3]))
}
fn gltf(p: V) -> V {
    V::new(p.x, p.z, -p.y)
}
fn z_up(p: V) -> V {
    V::new(p.x, -p.z, p.y)
}
fn id(v: &Value) -> &str {
    v.as_str().expect("Validated name")
}

struct Part {
    index: usize,
    world: DMat4,
    lo: V,
    hi: V,
    faces: Vec<[V; 3]>,
}

fn geometry(src: &Source) -> Result<Scene> {
    let (doc, bin, draws) = src.geometry();
    let mut scene = Scene::new();
    for &(mesh, world, index) in draws {
        let name = id(&doc["nodes"][index]["name"]);
        let world = world.as_dmat4();
        let mut lo = V::splat(f64::INFINITY);
        let mut hi = -lo;
        let mut faces = Vec::new();
        for prim in doc["meshes"][mesh]["primitives"].as_array().unwrap() {
            let points = model::xyz(doc, bin, &prim["attributes"]["POSITION"]);
            let indices = if prim["indices"].is_null() {
                (0..points.len() as u32).collect()
            } else {
                model::idx(doc, bin, &prim["indices"])
            };
            let vertex = |i: u32| z_up(world.transform_point3(points[i as usize].as_dvec3()));
            for f in indices.chunks_exact(3) {
                let tri = [vertex(f[0]), vertex(f[1]), vertex(f[2])];
                for p in tri {
                    if !p.is_finite() {
                        return Err(format!("Invalid geometry: {name}"));
                    }
                    lo = lo.min(p);
                    hi = hi.max(p);
                }
                faces.push(tri);
            }
        }
        if faces.is_empty()
            || scene
                .insert(
                    name.to_owned(),
                    Part {
                        index,
                        world,
                        lo,
                        hi,
                        faces,
                    },
                )
                .is_some()
        {
            return Err(format!("Empty or repeated mesh: {name}"));
        }
    }
    Ok(scene)
}

fn get<'a>(s: &'a Scene, n: &str) -> Result<&'a Part> {
    s.get(n).ok_or_else(|| format!("Unknown active mesh: {n}"))
}
fn bounds(scene: &Scene, names: &[Value]) -> Result<[V; 2]> {
    let mut lo = V::splat(f64::INFINITY);
    let mut hi = -lo;
    for name in names {
        let p = get(scene, id(name))?;
        lo = lo.min(p.lo);
        hi = hi.max(p.hi);
    }
    Ok([lo, hi])
}

// Convert an axis-aligned world edit to the node's own scale and parent-space translation.
// A skewed axis would require shear. Do not approximate it with a local scale.
fn convert(
    part: &Part,
    node: &Value,
    old: &Value,
    axis: usize,
    factor: f64,
    anchor: f64,
    shift: V,
) -> Result<Value> {
    let rot = DQuat::from_array(model::array(&node["rotation"], [0., 0., 0., 1.]));
    let local = DMat4::from_scale_rotation_translation(
        V::from_array(model::array(&node["scale"], [1.; 3])),
        rot,
        xyz(&node["translation"]),
    );
    let inverse = local * part.world.inverse();
    if !inverse.is_finite() {
        return Err("Singular transform".into());
    }
    let mut scale = V::from_array(model::array(&old["scale"], [1.; 3]));
    let mut delta = shift;
    if factor != 1. {
        let basis = [V::X, V::Y, V::Z];
        let mut changed = 0;
        for (i, v) in basis.iter().enumerate() {
            let col = z_up(part.world.transform_vector3(gltf(*v))).normalize();
            if col[axis].abs() <= 1e-7 {
                continue;
            }
            if col.cross(basis[axis]).length() > 1e-7 {
                return Err("Axis would shear a rotated part".into());
            }
            scale[i] *= factor;
            changed += 1;
        }
        if changed != 1 {
            return Err("Ambiguous local scale axis".into());
        }
        delta[axis] += (z_up(part.world.w_axis.truncate())[axis] - anchor) * (factor - 1.);
    }
    let offset = xyz(&old["offset_m"]) + z_up(inverse.transform_vector3(gltf(delta)));
    if !scale.is_finite() || !offset.is_finite() || scale.min_element() <= 0. {
        return Err("Invalid transform".into());
    }
    Ok(json!({"offset_m":offset.to_array(),"scale":scale.to_array()}))
}

fn solve(
    src: &Source,
    scene: &Scene,
    revision: &Value,
    history: &History,
    tol: f64,
) -> Result<(Value, Vec<Value>)> {
    let (doc, _, _) = src.geometry();
    let mut state = history[id(&revision["from"])].clone();
    let mut log = Vec::new();
    for op in revision["edits"].as_array().unwrap() {
        let names = op["nodes"].as_array().unwrap();
        let [lo, hi] = bounds(scene, names)?;
        let mut anchor = 0.;
        let mut factor = 1.;
        let mut axis = 0;
        let shift = xyz(&op["move_m"]);
        let mut expected = [lo + shift, hi + shift];
        if let Some(a) = op["axis"].as_str() {
            axis = match a {
                "x" => 0,
                "y" => 1,
                _ => 2,
            };
            let edge = usize::from(op["edge"] == "max");
            anchor = expected[1 - edge][axis];
            let length = hi[axis] - lo[axis];
            let mut size = op["size_m"]
                .as_f64()
                .or_else(|| op["extend_m"].as_f64().map(|x| x + length));
            if let Some(name) = op["align_to"].as_str() {
                let other = get(scene, name)?;
                let end = [other.lo, other.hi][edge][axis];
                let aligned = if edge == 1 {
                    end - anchor
                } else {
                    anchor - end
                };
                if let Some(spec) = size {
                    if (spec - aligned).abs() > tol {
                        return Err(format!("{}: dimension conflicts with {name}; requested span {spec:.6} m, aligned span {aligned:.6} m, difference {:.6} m", op["nodes"],(spec-aligned).abs()));
                    }
                }
                size = Some(aligned);
            }
            let span = size.unwrap();
            if length <= EPS || span <= EPS {
                return Err("Edit collapses or crosses the fixed edge".into());
            }
            factor = span / length;
            expected[edge][axis] = if edge == 1 {
                anchor + span
            } else {
                anchor - span
            };
        }
        for name in names {
            let n = id(name);
            let part = get(scene, n)?;
            let node = &doc["nodes"][part.index];
            if node.get("matrix").is_some()
                || node["children"].as_array().is_some_and(|a| !a.is_empty())
            {
                return Err(format!("Only leaf TRS mesh nodes can be edited: {n}"));
            }
            if let Some(rev) = op["restore"].as_str() {
                if let Some(value) = history[rev].get(n) {
                    state[n] = value.clone();
                } else {
                    state.as_object_mut().unwrap().remove(n);
                }
            } else {
                state[n] = convert(part, node, &state[n], axis, factor, anchor, shift)
                    .map_err(|e| format!("{n}: {e}"))?;
            }
        }
        log.push(json!({"operation":op,"before_m":[lo.to_array(),hi.to_array()],
            "expected_m":if op["restore"].is_null(){json!([expected[0].to_array(),expected[1].to_array()])}else{Value::Null}}));
    }
    Ok((state, log))
}

// Finite segment, double sided. Endpoint skin is excluded so a point on a facade
// can be visible, but another face of that same mesh can still block it.
fn crosses(p: &Part, o: V, d: V, limit: f64) -> bool {
    let (mut near, mut far) = (0_f64, limit);
    for i in 0..3 {
        if d[i].abs() < 1e-15 {
            if o[i] < p.lo[i] - EPS || o[i] > p.hi[i] + EPS {
                return false;
            }
        } else {
            let a = (p.lo[i] - o[i]) / d[i];
            let b = (p.hi[i] - o[i]) / d[i];
            near = near.max(a.min(b));
            far = far.min(a.max(b));
            if near > far + EPS {
                return false;
            }
        }
    }
    true
}

fn hit([a, b, c]: &[V; 3], o: V, d: V) -> Option<f64> {
    let u = *b - *a;
    let v = *c - *a;
    let h = d.cross(v);
    let det = u.dot(h);
    if det.abs() <= 1e-12 {
        return None;
    }
    let s = o - *a;
    let x = s.dot(h) / det;
    let q = s.cross(u);
    let y = d.dot(q) / det;
    if x < -1e-9 || y < -1e-9 || x + y > 1. + 1e-9 {
        return None;
    }
    let t = v.dot(q) / det;
    (t > EPS).then_some(t)
}

fn first<'a>(
    scene: &'a Scene,
    ignore: &HashSet<&str>,
    o: V,
    d: V,
    length: f64,
) -> Option<(&'a str, f64)> {
    let mut best = length - EPS;
    let mut found = None;
    for (name, part) in scene {
        if ignore.contains(name.as_str()) || !crosses(part, o, d, best) {
            continue;
        }
        for f in &part.faces {
            if let Some(t) = hit(f, o, d) {
                if t < best {
                    best = t;
                    found = Some((name.as_str(), t));
                }
            }
        }
    }
    found
}
fn sight(scene: &Scene, s: &Value) -> Result<Value> {
    let eye = xyz(&s["eye_m"]);
    let target = xyz(&s["target_m"]);
    let ignore: HashSet<_> = s["ignore"].as_array().unwrap().iter().map(id).collect();
    for n in &ignore {
        get(scene, n)?;
    }
    let (nx, ny) = (model::num(&s["cols"]), model::num(&s["rows"]));
    let u = xyz(&s["u_m"]);
    let v = xyz(&s["v_m"]);
    let shot = &s["shot"];
    let camera = shot.is_object().then(|| {
        let forward = (xyz(&shot["target_m"]) - eye).normalize();
        let right = forward.cross(V::Z).normalize();
        let (sin_roll, cos_roll) = shot["roll_deg"].as_f64().unwrap_or(0.).to_radians().sin_cos();
        let right = right * cos_roll + right.cross(forward) * sin_roll;
        let half = shot["sensor_mm"].as_f64().unwrap() / (2. * shot["lens_mm"].as_f64().unwrap());
        (
            forward,
            right,
            right.cross(forward),
            half,
            half * s["ratio"].as_f64().unwrap(),
        )
    });
    let samples:Result<Vec<_>>=(0..nx*ny).into_par_iter().map(|k|{
        let fraction=|i:usize,n:usize|(i as f64+0.5)/n as f64-0.5;
        let point=target+u*fraction(k%nx,nx)+v*fraction(k/nx,ny);
        let dir=point-eye;
        let length=dir.length();
        if length<=2.*EPS || !length.is_finite(){return Err("Invalid sight length".to_owned())}
        let d=dir/length;
        let in_frame=camera.map(|(f,r,up,hx,hy)|{
            let z=dir.dot(f);
            z>0. && dir.dot(r).abs()<=z*hx && dir.dot(up).abs()<=z*hy
        });
        let blocker=first(scene,&ignore,eye,d,length);
        Ok(json!({"target_m":point.to_array(),"distance_m":length,"in_frame":in_frame,
           "blocker":blocker.map(|(name,t)|json!({"node":name,"distance_m":t,"point_m":(eye+d*t).to_array()})),
           "visible":blocker.is_none() && in_frame.unwrap_or(true)}))
    }).collect();
    let samples = samples?;
    let mut blockers = BTreeMap::<&str, usize>::new();
    for row in &samples {
        if let Some(n) = row["blocker"]["node"].as_str() {
            *blockers.entry(n).or_default() += 1;
        }
    }
    let visible = samples.iter().filter(|s| s["visible"] == true).count();
    let clear = samples.iter().filter(|s| s["blocker"].is_null()).count();
    let outside = samples.iter().filter(|s| s["in_frame"] == false).count();
    let total = samples.len();
    Ok(
        json!({"eye_m":eye.to_array(),"cols":nx,"rows":ny,"visible":visible,"clear":clear,"total":total,
        "visible_fraction":visible as f64/total as f64,"out_of_frame":outside,"blockers":blockers,
        "fov_deg":camera.map(|(_,_,_,x,y)|[2.*x.atan().to_degrees(),2.*y.atan().to_degrees()]),
        "samples":samples}),
    )
}

pub fn run(input: &str, request: &str) -> Result<()> {
    let cfg: Value = serde_json::from_slice(&fs::read(request).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let mut src = Source::open(Path::new(input), false);
    let tol = cfg["tolerance_m"].as_f64().unwrap();
    let mut history = History::from([("base".into(), json!({}))]);
    let mut reports = Vec::new();
    for (i, rev) in cfg["variants"].as_array().unwrap().iter().enumerate() {
        let name = id(&rev["id"]);
        let parent = id(&rev["from"]);
        src.apply(&history[parent]);
        let before = geometry(&src)?;
        let (state, mut log) =
            solve(&src, &before, rev, &history, tol).map_err(|e| format!("{name}: {e}"))?;
        let after = if state == history[parent] {
            before
        } else {
            drop(before);
            src.apply(&state);
            geometry(&src)?
        };
        for item in &mut log {
            let [a, b] = bounds(&after, item["operation"]["nodes"].as_array().unwrap())?;
            item["after_m"] = json!([a.to_array(), b.to_array()]);
            let expected = &item["expected_m"];
            if !expected.is_null()
                && ((a - xyz(&expected[0])).abs().max_element() > tol
                    || (b - xyz(&expected[1])).abs().max_element() > tol)
            {
                return Err(format!("{name}: fixed edge or target missed tolerance"));
            }
        }
        let mut sights = json!({});
        for (key, spec) in cfg["sights"].as_object().unwrap() {
            sights[key] = sight(&after, spec).map_err(|e| format!("{key}: {e}"))?;
        }
        let file = format!("model-{i:04}.glb");
        if i != 0 {
            src.save(Path::new(&file));
        }
        reports.push(json!({"id":name,"from":parent,"model":file,"nodes":state,
            "changes":log,"sights":sights,"parts":after.len()}));
        history.insert(name.into(), state);
    }
    println!("{}", Value::Array(reports));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn plane(z: f64) -> Part {
        Part {
            index: 0,
            world: DMat4::IDENTITY,
            lo: V::new(-1., -1., z),
            hi: V::new(1., 1., z),
            faces: vec![[V::new(-1., -1., z), V::new(1., -1., z), V::new(0., 1., z)]],
        }
    }
    #[test]
    fn nearest_surface_not_endpoint() {
        let scene = Scene::from([("A".to_owned(), plane(3.)), ("Z".to_owned(), plane(1.))]);
        let mut ignore = HashSet::new();
        assert_eq!(first(&scene, &ignore, V::ZERO, V::Z, 4.), Some(("Z", 1.)));
        ignore.insert("Z");
        assert_eq!(first(&scene, &ignore, V::ZERO, V::Z, 3.), None);
        assert_eq!(
            first(&scene, &ignore, V::Z * 4., -V::Z, 2.),
            Some(("A", 1.))
        );
        assert_eq!(first(&scene, &ignore, V::X * 2., V::Z, 10.), None);
    }
    #[test]
    fn rotated_parent_translation_and_scale() {
        let mut part = plane(0.);
        part.world = DMat4::from_rotation_y(std::f64::consts::FRAC_PI_2);
        let op = convert(&part, &json!({}), &Value::Null, 1, 2., 3., V::ZERO).unwrap();
        assert_eq!(op["scale"], json!([2., 1., 1.]));
        assert!((xyz(&op["offset_m"]) + V::X * 3.).length() < 1e-9);
        part.world = DMat4::from_rotation_y(0.7);
        assert!(convert(&part, &json!({}), &Value::Null, 1, 2., 3., V::ZERO).is_err());
    }
}
