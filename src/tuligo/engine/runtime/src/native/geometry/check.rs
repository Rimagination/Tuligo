use super::*;
use read::{Node, Scene};

fn axis(r: &Value) -> Result<usize> {
    match string(r, "axis")?.to_ascii_lowercase().as_str() {
        "x" => Ok(0),
        "y" => Ok(1),
        "z" => Ok(2),
        _ => Err("expected axis x, y or z".into()),
    }
}
fn rounded(x: f64) -> f64 {
    (x * 1e6).round() / 1e6
}
fn selection<'a>(scene: &'a Scene, pattern: &str) -> Result<Vec<&'a Node>> {
    // Accept only an explicit subset of Python's fullmatch patterns.
    let prefix = pattern.strip_suffix(".*");
    let base = prefix.unwrap_or(pattern);
    if base.contains([
        '.', '*', '+', '[', ']', '?', '^', '$', '(', ')', '|', '{', '}', '\\',
    ]) {
        return Err("native patterns support literal names and a trailing .* only".into());
    }
    let mut found: Vec<_> = scene
        .nodes
        .iter()
        .filter(|n| {
            if prefix.is_some() {
                n.name.starts_with(base)
            } else {
                n.name == base
            }
        })
        .collect();
    found.sort_by_key(|n| &n.name);
    Ok(found)
}

fn measure(scene: &Scene, lookup: &HashMap<&str, &Node>, r: &Value) -> Result<(bool, Value)> {
    let tol = scalar(r, "tol_m", 0.)?;
    if tol < 0. {
        return Err("negative tolerance".into());
    }
    let node = |name: &str| {
        lookup
            .get(name)
            .copied()
            .ok_or_else(|| format!("missing mesh {name}"))
    };
    let bounds = |key: &str| node(string(r, key)?).map(|n| n.bounds);
    let compare = |actual: f64, expected: f64| {
        Ok((
            (actual - expected).abs() <= tol,
            json!({"actual_m":rounded(actual),"expected_m":expected}),
        ))
    };
    let kind = string(r, "kind")?;
    match kind {
        "size" | "position" => {
            let b = bounds("mesh")?;
            let actual = if kind == "size" {
                b.hi - b.lo
            } else {
                match r.get("anchor").map(Value::as_str) {
                    Some(Some("min")) => b.lo,
                    Some(Some("max")) => b.hi,
                    None | Some(Some("center")) => b.center(),
                    _ => return Err("expected anchor min, max or center".into()),
                }
            };
            let expected = list(&r["xyz_m"], 3)?;
            if expected.len() != 3 || expected.iter().all(Value::is_null) {
                return Err("specify one or more xyz_m axes".into());
            }
            let mut ok = true;
            for (a, v) in actual.to_array().into_iter().zip(expected) {
                if !v.is_null() {
                    ok &= (a - number(v)?).abs() <= tol;
                }
            }
            Ok((
                ok,
                json!({"actual_m":actual.to_array().map(rounded),"expected_m":expected}),
            ))
        }
        "level" => {
            let b = bounds("mesh")?;
            let actual = match r.get("face").map(Value::as_str) {
                None | Some(Some("top")) => b.hi.z,
                Some(Some("bottom")) => b.lo.z,
                _ => return Err("expected top or bottom".into()),
            };
            compare(actual, number(&r["z_m"])?)
        }
        "gap" => {
            let i = axis(r)?;
            compare(
                bounds("b")?.lo[i] - bounds("a")?.hi[i],
                number(&r["gap_m"])?,
            )
        }
        "ports" => {
            if r["a"] == r["b"] {
                return Err("expected distinct ports".into());
            }
            let port = |key: &str| {
                scene
                    .ports
                    .get(string(r, key)?)
                    .copied()
                    .ok_or_else(|| format!("missing port {key}"))
            };
            compare(
                port("b")?.distance(port("a")?),
                scalar(r, "distance_m", 0.)?,
            )
        }
        "surface" => {
            let datum = number(&r["datum_m"])?;
            let from = bounds("from")?.hi.z + datum;
            let to = bounds("to")?.hi.z + datum;
            Ok((
                to <= from + tol,
                json!({"up_m":from,"down_m":to,"rise_m":to-from}),
            ))
        }
        "count" | "ring" => {
            let mut nodes = selection(scene, string(r, "pattern")?)?;
            let expected = r["expected"].as_u64().ok_or("expected integer count")?;
            let mut ok = nodes.len() as u64 == expected;
            let mut values = json!({"actual":nodes.len(),"expected":expected});
            if kind == "ring" {
                let [x, y] = array(&r["center_xy_m"])?;
                let radius = positive(r, "radius_m")?;
                if expected < 3 {
                    return Err("ring requires at least three nodes".into());
                }
                let delta = |n: &Node| n.bounds.center().truncate() - glam::DVec2::new(x, y);
                let angle = |n: &Node| delta(n).to_angle();
                nodes.sort_by(|a, b| angle(a).total_cmp(&angle(b)));
                let pitch = std::f64::consts::TAU * radius / expected as f64;
                let mut radii = Vec::new();
                let mut steps = Vec::new();
                for (i, n) in nodes.iter().enumerate() {
                    let d = delta(n).length();
                    let next = nodes
                        .get(i + 1)
                        .map_or_else(|| angle(nodes[0]) + std::f64::consts::TAU, |p| angle(p));
                    let step = (next - angle(n)) * radius;
                    ok &= (d - radius).abs() <= tol && (step - pitch).abs() <= tol;
                    radii.push(d);
                    steps.push(step);
                }
                values["pitch_m"] = json!(pitch);
                values["radii_m"] = json!(radii);
                values["steps_m"] = json!(steps);
            }
            values["names"] = json!(nodes.iter().map(|n| &n.name).collect::<Vec<_>>());
            Ok((ok, values))
        }
        "row" => {
            let pitch = positive(r, "pitch_m")?;
            let mut names = HashSet::new();
            let mut points = Vec::new();
            for v in list(&r["ordered"], 2)? {
                let name = v.as_str().ok_or("expected mesh name")?;
                if !names.insert(name) {
                    return Err("duplicate row mesh".into());
                }
                points.push(node(name)?.bounds.center().truncate());
            }
            let diff = points[points.len() - 1] - points[0];
            let axis = diff.try_normalize().ok_or("coincident ends")?;
            let offset = points
                .iter()
                .map(|p| axis.perp_dot(*p - points[0]).abs())
                .fold(0., f64::max);
            let mut ok = offset <= tol;
            let mut steps = Vec::new();
            for pts in points.windows(2) {
                let d = pts[1] - pts[0];
                ok &= d.dot(axis) > 0. && (d.length() - pitch).abs() <= tol;
                steps.push(d.length());
            }
            Ok((
                ok,
                json!({"centers_m":points.iter().map(|p|p.to_array()).collect::<Vec<_>>(),"steps_m":steps,"pitch_m":pitch,"span_m":diff.length(),"max_offset_m":offset}),
            ))
        }
        "metadata" => {
            let extras = &node(string(r, "mesh")?)?.extras;
            let mut values = json!({});
            let mut ok = true;
            for key in ["aec_id", "aec_class", "aec_source", "aec_state"] {
                let s = extras[key].as_str().unwrap_or("").trim();
                ok &= !s.is_empty();
                values[key] = json!(s);
            }
            ok &= matches!(
                values["aec_state"].as_str(),
                Some("derived" | "documented" | "assumed" | "conflict")
            );
            if let Some(expect) = r.get("expect") {
                for (k, v) in expect.as_object().ok_or("invalid metadata expectations")? {
                    ok &= values.get(k) == Some(v);
                }
            }
            Ok((ok, json!({"fields":values})))
        }
        _ => Err(format!("unsupported native measurement: {kind}")),
    }
}

pub(super) fn report(scene: Scene, rules: Option<&Value>) -> Result<Value> {
    let lookup: HashMap<_, _> = scene.nodes.iter().map(|n| (n.name.as_str(), n)).collect();
    let mut bounds = Bounds::new();
    let mut nodes = Vec::new();
    for node in &scene.nodes {
        bounds.extend(node.bounds.lo);
        bounds.extend(node.bounds.hi);
        nodes.push(
            json!({"name":node.name,"bounds":node.bounds.report(),"triangles":node.triangles}),
        );
    }
    let mut rows = Vec::new();
    let mut counts = json!({"match":0,"mismatch":0,"review":0,"unmeasured":0});
    if let Some(cfg) = rules {
        if number(&cfg["metres_per_unit"])? != 1. {
            return Err("expected metres_per_unit = 1".into());
        }
        if cfg
            .get("coverage")
            .is_some_and(|v| !v.as_array().is_some_and(Vec::is_empty))
        {
            return Err("native inspector cannot verify a coverage contract".into());
        }
        let mut ids = HashSet::new();
        for rule in list(&cfg["rules"], usize::from(cfg.get("assembly").is_none()))? {
            let id = string(rule, "id")?;
            if !ids.insert(id) {
                return Err(format!("duplicate rule {id}"));
            }
            string(rule, "source")?;
            let (state, mut row) = match measure(&scene, &lookup, rule) {
                Ok((true, v)) => ("match", v),
                Ok((false, v)) if rule["advisory"] == true || rule["kind"] == "surface" => {
                    ("review", v)
                }
                Ok((false, v)) => ("mismatch", v),
                Err(e) => ("unmeasured", json!({"error":e})),
            };
            row["id"] = json!(id);
            row["state"] = json!(state);
            row["rule"] = rule.clone();
            rows.push(row);
            counts[state] = json!(counts[state].as_u64().unwrap_or(0) + 1);
        }
    }
    Ok(
        json!({"reader":"static GLB 2.0","metres_per_unit":1.0,"bounds":bounds.report(),"nodes":nodes,
        "triangles":scene.triangles,"geometry_passed":rules.filter(|_|!rows.is_empty()).map(|_|counts["match"]==rows.len()),
        "delivery_allowed":false,
        "summary":{"counts":counts,"scene_objects":nodes.len(),"triangles":scene.triangles,
            "frame":rules.map(|cfg|&cfg["frame"]),"missing_image_files":0},"missing":[],"rules":rows}),
    )
}
