//! Local authoring document. Revisions retain evaluated branches by Arc.
//! User and agent commands validate on a candidate graph before publication.
use super::*;
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, io::BufRead, sync::Arc, time::Instant};

mod ops;
mod selection;
#[cfg(test)]
mod tests;

fn fields_only(v: &Value, keys: &[&str]) -> Result<()> {
    for k in v.as_object().ok_or("Expected an object")?.keys() {
        if !keys.contains(&k.as_str()) {
            return Err(format!("Unexpected field {k}"));
        }
    }
    Ok(())
}
fn num(v: &Value, k: &str, lo: f64, hi: f64) -> Result<f64> {
    v[k].as_f64()
        .filter(|x| (lo..=hi).contains(x))
        .ok_or_else(|| format!("Expected {k} in {lo}..{hi}"))
}
fn optional(v: &Value, k: &str, default: f64, lo: f64, hi: f64) -> Result<f64> {
    if v.get(k).is_some() {
        num(v, k, lo, hi)
    } else {
        Ok(default)
    }
}
fn integer(v: &Value, k: &str, lo: usize, hi: usize) -> Result<usize> {
    v[k].as_u64()
        .filter(|x| (lo as u64..=hi as u64).contains(x))
        .map(|x| x as usize)
        .ok_or_else(|| format!("Expected integer {k} in {lo}..{hi}"))
}
fn vec3(v: &Value) -> Result<V> {
    let [x, y, z]: [f64; 3] = serde_json::from_value(v.clone()).map_err(error)?;
    if x.abs().max(y.abs()).max(z.abs()) > 1e7 {
        return Err("Vector out of range".into());
    }
    Ok(V::new(x, z, -y))
}
fn zup(v: V) -> V {
    V::new(v.x, -v.z, v.y)
}
fn pair(v: &Value) -> Result<[V; 2]> {
    let a = v
        .as_array()
        .filter(|x| x.len() == 2)
        .ok_or("Expected two vectors")?;
    Ok([vec3(&a[0])?, vec3(&a[1])?])
}
#[derive(Clone)]
struct Output {
    token: u64,
    mesh: Arc<Mesh>,
}
struct Node {
    spec: Value,
    primitive: usize,
    inputs: [u64; 2],
    output: Output,
}
struct Stage {
    label: String,
    nodes: Vec<Arc<Node>>,
    heads: Vec<Output>,
}
struct Part {
    names: Vec<String>,
    source: Output,
}
pub(in crate::native) struct Editor {
    raw: Vec<u8>,
    key: String,
    parts: Vec<Part>,
    history: Vec<Stage>,
    cursor: usize,
    serial: u64,
    revision: u64,
}
const SCHEMA: &str = "tuligo.edit/1";
const MAX_LIVE: usize = 384 * 1024 * 1024;
const MAX_HISTORY: usize = 192 * 1024 * 1024;

impl Editor {
    pub(in crate::native) fn open(raw: Vec<u8>) -> Result<Self> {
        let buf = geometry::Buffer::parse(&raw)?;
        let meshes = glb::decode(&buf)?;
        let mut parts = Vec::new();
        let mut iter = meshes.into_iter();
        let mut labels: HashMap<usize, BTreeSet<String>> = HashMap::new();
        for node in buf.doc["nodes"].as_array().ok_or("Expected nodes")? {
            if let (Some(i), Some(s)) = (node["mesh"].as_u64(), node["name"].as_str()) {
                labels.entry(i as usize).or_default().insert(s.into());
            }
        }
        for (index, mesh) in buf.doc["meshes"].as_array().unwrap().iter().enumerate() {
            let names = labels.entry(index).or_default();
            if let Some(name) = mesh["name"].as_str() {
                names.insert(name.into());
            }
            for _ in mesh["primitives"].as_array().unwrap() {
                let source = Output {
                    token: parts.len() as u64 + 1,
                    mesh: Arc::new(iter.next().unwrap()),
                };
                parts.push(Part {
                    names: names.iter().cloned().collect(),
                    source,
                });
            }
        }
        if parts.is_empty() || parts.len() > 8192 {
            return Err("Expected 1..8192 primitives".into());
        }
        let serial = parts.len() as u64;
        let base = Stage {
            label: "source".into(),
            nodes: vec![],
            heads: parts.iter().map(|p| p.source.clone()).collect(),
        };
        let key = format!("{:x}", Sha256::digest(&raw));
        Ok(Self {
            raw,
            key,
            parts,
            history: vec![base],
            cursor: 0,
            serial,
            revision: 0,
        })
    }
    fn current(&self) -> &Stage {
        &self.history[self.cursor]
    }
    fn target(&self, key: &Value) -> Result<usize> {
        if let Some(i) = key.as_u64().filter(|&i| i < self.parts.len() as u64) {
            return Ok(i as usize);
        }
        if let Some(name) = key.as_str() {
            let mut found = self
                .parts
                .iter()
                .enumerate()
                .filter(|(_, p)| p.names.iter().any(|n| n == name));
            if let Some((i, _)) = found.next() {
                if found.next().is_some() {
                    return Err("Ambiguous name, use primitive index".into());
                }
                return Ok(i);
            }
        }
        Err("Unknown primitive. Use list for names and indices".into())
    }
    fn summary(&self) -> Value {
        let rev = self.current();
        json!({"revision":self.revision,"label":rev.label,"undo":self.cursor,"redo":self.history.len()-self.cursor-1,
            "nodes":rev.nodes.len(),"primitives":self.parts.len(),
            "triangles":rev.heads.iter().map(|o|o.mesh.faces.len()).sum::<usize>(),
            "delivery_allowed":false})
    }
    fn specs(&self) -> Vec<Value> {
        self.current()
            .nodes
            .iter()
            .map(|n| n.spec.clone())
            .collect()
    }
    fn plan(&self) -> Value {
        json!({"schema":SCHEMA,"source_sha256":self.key,"nodes":self.specs()})
    }
    fn bytes(&self) -> Result<Vec<u8>> {
        if self.current().nodes.is_empty() {
            return Ok(self.raw.clone());
        }
        let buf = geometry::Buffer::parse(&self.raw)?;
        glb::encode_iter(
            &buf,
            self.current().heads.iter().map(|entry| entry.mesh.as_ref()),
        )
    }
    // Only charge each superseded result once, even if dozens of revisions refer to it.
    fn trim(&mut self) {
        let mut seen = HashSet::new();
        let mut total = 0;
        let mut first = 0;
        'steps: for (i, stage) in self.history.iter().enumerate().rev() {
            if self.cursor - i > 64 {
                first = i + 1;
                break;
            }
            for n in &stage.nodes {
                if seen.insert(n.output.token) && i < self.cursor {
                    total += ops::size(&n.output.mesh)
                }
                if total > MAX_HISTORY {
                    first = i + 1;
                    break 'steps;
                }
            }
        }
        self.history.drain(..first);
        self.cursor -= first;
    }
    fn evaluate(&mut self, specs: Vec<Value>, label: &str) -> Result<Value> {
        let begin = Instant::now();
        if specs.len() > 256 || label.len() > 128 {
            return Err("Up to 256 modifiers and 128 bytes per label".into());
        }
        let mut serial = self.serial;
        let mut next = Stage {
            label: label.into(),
            nodes: Vec::new(),
            heads: self.parts.iter().map(|p| p.source.clone()).collect(),
        };
        let old: HashMap<_, _> = self
            .current()
            .nodes
            .iter()
            .map(|n| (n.spec["id"].as_str().unwrap(), n))
            .collect();
        let mut names = HashMap::<String, usize>::new();
        let mut rebuilt = Vec::new();
        let mut memory = 0;
        for spec in specs {
            let id = spec["id"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 100 && *s != "base")
                .ok_or("Give each modifier a unique id (base is reserved)")?
                .to_owned();
            if names.contains_key(&id) {
                return Err(format!("Repeated modifier id {id}"));
            }
            let p = self
                .target(&spec["primitive"])
                .map_err(|e| format!("{id}: {e}"))?;
            let input = |v: &Value| -> Result<Output> {
                let name = v.as_str().ok_or("Expected an earlier modifier id")?;
                if name == "base" {
                    return Ok(self.parts[p].source.clone());
                }
                let i = names
                    .get(name)
                    .ok_or_else(|| format!("{id}: input {name} must precede its user"))?;
                let node = &next.nodes[*i];
                if node.primitive != p {
                    return Err("Modifier inputs must share a primitive".into());
                }
                Ok(node.output.clone())
            };
            let x = spec
                .get("input")
                .map(input)
                .transpose()?
                .unwrap_or_else(|| next.heads[p].clone());
            let y = spec.get("other").map(input).transpose()?;
            let inputs = [x.token, y.as_ref().map_or(0, |o| o.token)];
            let node = if let Some(n) = old
                .get(id.as_str())
                .filter(|n| n.spec == spec && n.inputs == inputs)
            {
                Arc::clone(n)
            } else {
                let out = ops::eval(&x.mesh, &spec, y.as_ref().map(|o| o.mesh.as_ref()))
                    .map_err(|e| format!("{id}: {e}"))?;
                serial += 1;
                rebuilt.push(id.clone());
                Arc::new(Node {
                    spec,
                    primitive: p,
                    inputs,
                    output: Output {
                        token: serial,
                        mesh: Arc::new(out),
                    },
                })
            };
            memory += ops::size(&node.output.mesh);
            if memory > MAX_LIVE {
                return Err("Modifier results exceed 384 MiB. Bake a shorter stack".into());
            }
            next.heads[p] = node.output.clone();
            names.insert(id, next.nodes.len());
            next.nodes.push(node);
        }
        if next.heads.iter().map(|x| x.mesh.faces.len()).sum::<usize>() > 6_000_000
            || next
                .heads
                .iter()
                .map(|x| x.mesh.points.len())
                .sum::<usize>()
                > 4_000_000
        {
            return Err("Edited document exceeds native mesh limits".into());
        }
        let dirty: Vec<_> = next
            .heads
            .iter()
            .zip(&self.current().heads)
            .enumerate()
            .filter_map(|(i, (x, y))| (x.token != y.token).then_some(i))
            .collect();
        let unchanged = next.nodes.len() == self.current().nodes.len()
            && next
                .nodes
                .iter()
                .zip(&self.current().nodes)
                .all(|(x, y)| Arc::ptr_eq(x, y));
        if !unchanged {
            self.history.truncate(self.cursor + 1);
            self.history.push(next);
            self.cursor += 1;
            self.serial = serial;
            self.revision += 1;
            self.trim();
        }
        let mut response = self.summary();
        response["cache_hits"] = json!(self.current().nodes.len() - rebuilt.len());
        response["rebuilt"] = json!(rebuilt);
        response["changed_primitives"] = json!(dirty);
        response["mesh_cache_bytes"] = json!(memory);
        response["evaluate_s"] = json!(begin.elapsed().as_secs_f64());
        Ok(response)
    }
    fn replay(&mut self, plan: &Value) -> Result<Value> {
        fields_only(plan, &["schema", "source_sha256", "nodes"])?;
        if plan.get("schema").is_some_and(|k| k != SCHEMA)
            || plan.get("source_sha256").is_some_and(|k| k != &self.key)
        {
            return Err("Plan version or source mismatch".into());
        }
        self.evaluate(
            plan["nodes"].as_array().ok_or("Missing nodes")?.clone(),
            "replay",
        )
    }
    pub(in crate::native) fn command(&mut self, cmd: &Value, local: bool) -> Result<Value> {
        let action = cmd["cmd"].as_str().ok_or("Expected cmd")?;
        if cmd
            .get("if_revision")
            .is_some_and(|v| v.as_u64() != Some(self.revision))
        {
            return Err(format!("Stale edit. Current revision is {}", self.revision));
        }
        let args: &[&str] = match action {
            "state" | "list" | "plan" | "undo" | "redo" => &[],
            "query" => &["primitive", "select", "audit"],
            "apply" => &["nodes", "label"],
            "set" => &["id", "params", "label"],
            "remove" => &["id", "label"],
            "replay" => &["plan"],
            "export" | "save" | "preview" if local => &["path"],
            _ => return Err(format!("Unsupported editor command {action}")),
        };
        let mut keys = vec!["cmd", "if_revision"];
        keys.extend_from_slice(args);
        fields_only(cmd, &keys)?;
        let label = cmd
            .get("label")
            .map_or(Some(action), Value::as_str)
            .ok_or("Expected text label")?;
        match action {
            "state" => Ok(self.summary()),
            "list" => Ok(
                json!({"revision":self.revision,"source_sha256":self.key,"coordinates":"mesh-local, metres, Z up",
                "primitives":self.current().heads.iter().enumerate().map(|(i,g)|json!({"primitive":i,
                    "names":self.parts[i].names,"triangles":g.mesh.faces.len(),"index_slots":g.mesh.points.len(),
                    "attributes":g.mesh.attrs.keys().collect::<Vec<_>>()})).collect::<Vec<_>>() }),
            ),
            "plan" => Ok(self.plan()),
            "query" => {
                let p = self.target(&cmd["primitive"])?;
                let g = &self.current().heads[p].mesh;
                let ids = selection::weld(g);
                let mut res = selection::Selection::read(
                    g,
                    cmd.get("select").unwrap_or(&json!({"all":true})),
                    &ids,
                )?
                .report(g);
                res["revision"] = self.revision.into();
                res["primitive"] = p.into();
                if cmd["audit"] == true {
                    res["topology"] = ops::audit(g, &ids)?;
                }
                Ok(res)
            }
            "apply" => {
                let mut specs = self.specs();
                let add = cmd["nodes"]
                    .as_array()
                    .filter(|a| !a.is_empty())
                    .ok_or("Expected nonempty nodes")?;
                specs.extend_from_slice(add);
                self.evaluate(specs, label)
            }
            "set" | "remove" => {
                let mut specs = self.specs();
                let i = specs
                    .iter()
                    .position(|v| v["id"] == cmd["id"])
                    .ok_or("Unknown modifier id")?;
                if action == "set" {
                    let patch = cmd["params"]
                        .as_object()
                        .filter(|v| !v.is_empty())
                        .ok_or("Expected params")?;
                    for (k, v) in patch {
                        if matches!(k.as_str(), "id" | "op" | "primitive") {
                            return Err("Cannot retarget a modifier".into());
                        }
                        specs[i][k] = v.clone();
                    }
                } else {
                    specs.remove(i);
                }
                self.evaluate(specs, label)
            }
            "replay" => self.replay(&cmd["plan"]),
            "undo" | "redo" => {
                let new = if action == "undo" {
                    self.cursor.checked_sub(1)
                } else {
                    Some(self.cursor + 1)
                };
                self.cursor = new
                    .filter(|&i| i < self.history.len())
                    .ok_or("No more history")?;
                self.revision += 1;
                Ok(self.summary())
            }
            "export" | "save" | "preview" => {
                let file = cmd["path"].as_str().ok_or("Expected a new path")?;
                let ext = match action {
                    "save" => "json",
                    "preview" => "png",
                    _ => "glb",
                };
                if !file.to_ascii_lowercase().ends_with(&format!(".{ext}")) {
                    return Err(format!("Use .{ext}"));
                }
                if action == "save" {
                    save_json(Path::new(file), &self.plan())?
                } else if action == "preview" {
                    return preview(&self.bytes()?, file, &Options::default());
                } else {
                    save(file, &self.bytes()?)?
                }
                Ok(json!({"revision":self.revision,"path":file}))
            }
            _ => unreachable!(),
        }
    }
}

pub(in crate::native) fn batch(src: &str, plan: &str, out: &str) -> Result<Value> {
    let mut e = Editor::open(read(src)?)?;
    let mut report = e.replay(&load(plan)?)?;
    let bytes = e.bytes()?;
    save(out, &bytes)?;
    report["bytes"] = bytes.len().into();
    report["path"] = out.into();
    Ok(report)
}
pub(in crate::native) fn serve(args: &[String]) -> i32 {
    let open = || -> Result<Editor> {
        let mut e = Editor::open(read(&args[0])?)?;
        if let Some(p) = args.get(1) {
            e.replay(&load(p)?)?;
        }
        Ok(e)
    };
    let mut doc = match open() {
        Ok(d) => Some(d),
        Err(e) => {
            println!("{}", json!({"ok":false,"error":e}));
            return 1;
        }
    };
    let mut stdout = io::stdout().lock();
    let mut ready = false;
    for line in io::stdin().lock().lines() {
        let Ok(line) = line else { return 1 };
        let msg = match parse(line.as_bytes()) {
            Ok(v) if v.get("jsonrpc").is_some() => {
                let Some(r) = protocol::reply(&v, &mut ready, &mut doc) else {
                    continue;
                };
                r
            }
            Ok(v) => {
                let e = doc.as_mut().unwrap();
                match e.command(&v, true) {
                    Ok(data) => json!({"ok":true,"result":data,"revision":e.revision}),
                    Err(why) => json!({"ok":false,"error":why,"revision":e.revision}),
                }
            }
            Err(e) => json!({"ok":false,"error":e}),
        };
        if writeln!(stdout, "{msg}")
            .and_then(|_| stdout.flush())
            .is_err()
        {
            return 1;
        }
    }
    0
}
