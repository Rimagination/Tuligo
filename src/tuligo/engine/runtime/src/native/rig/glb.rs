//! Checked GLB access for skin, inverse-bind and animation data.
use super::*;
pub(super) fn id(v: &Value) -> Result<usize> {
    v.as_u64()
        .filter(|&x| x <= u32::MAX as u64)
        .map(|x| x as usize)
        .ok_or("Expected unsigned GLB index or size".into())
}
pub(super) fn get<'a>(v: &'a Value, k: &Value) -> Result<&'a Value> {
    v.get(id(k)?).ok_or("GLB index out of range".into())
}
pub(super) fn list(v: &Value) -> Result<&[Value]> {
    v.as_array()
        .filter(|v| !v.is_empty())
        .map(Vec::as_slice)
        .ok_or("Expected nonempty GLB array".into())
}
pub(super) struct File {
    pub doc: Value,
    pub bin: Vec<u8>,
}
impl File {
    pub fn read(glb: &[u8]) -> Result<Self> {
        let (doc, bin) = geometry::animated_document(glb)?;
        Ok(Self {
            doc,
            bin: bin.to_vec(),
        })
    }
    pub fn pack(&mut self) -> Result<Vec<u8>> {
        self.doc["buffers"][0]["byteLength"] = json!(self.bin.len());
        geometry::pack(&self.doc, &self.bin)
    }
    pub fn read_vec<const N: usize>(
        &self,
        idx: &Value,
        kind: &str,
        channel: &str,
    ) -> Result<Vec<[f32; N]>> {
        let a = get(&self.doc["accessors"], idx)?;
        let v = get(&self.doc["bufferViews"], &a["bufferView"])?;
        let c = id(&a["componentType"])?;
        let norm = a["normalized"] == true;
        let unit = match (c, channel, norm) {
            (5126, _, false) if channel != "joints" => 4,
            (5121 | 5123, "joints", false) | (5121 | 5123, "weights", true) => {
                if c == 5121 {
                    1
                } else {
                    2
                }
            }
            _ => return Err(format!("Unsupported component for {channel}")),
        };
        if a["type"] != kind || a.get("sparse").is_some() || v["buffer"] != 0 {
            return Err(format!("Invalid {channel} accessor"));
        }
        let count = id(&a["count"])?;
        let offset = |v: &Value| v.get("byteOffset").map_or(Ok(0), id);
        let base = offset(v)?;
        let first = offset(a)?;
        let len = id(&v["byteLength"])?;
        let stride = v.get("byteStride").map_or(Ok(unit * N), id)?;
        if !(1..=4_000_000).contains(&count)
            || stride < unit * N
            || stride > 252
            || first + (count - 1) * stride + unit * N > len
            || base + len > self.bin.len()
        {
            return Err(format!("Invalid {channel} buffer bounds"));
        }
        let values: Vec<[f32; N]> = (0..count)
            .map(|i| {
                std::array::from_fn(|j| {
                    let x = &self.bin[base + first + i * stride + j * unit..];
                    match unit {
                        1 => x[0] as f32 / if norm { 255. } else { 1. },
                        2 => {
                            u16::from_le_bytes([x[0], x[1]]) as f32 / if norm { 65535. } else { 1. }
                        }
                        _ => f32::from_le_bytes(x[..4].try_into().unwrap()),
                    }
                })
            })
            .collect();
        if values.iter().flatten().any(|x| !x.is_finite()) {
            return Err(format!("Nonfinite {channel}"));
        }
        Ok(values)
    }
    pub fn append<T: bytemuck::NoUninit>(
        &mut self,
        kind: &str,
        component: u32,
        data: &[T],
    ) -> (usize, usize) {
        self.bin.resize(self.bin.len().next_multiple_of(4), 0);
        let start = self.bin.len();
        self.bin.extend(bytemuck::cast_slice::<T, u8>(data));
        let views = self.doc["bufferViews"].as_array_mut().unwrap();
        let n = views.len();
        views.push(json!({"buffer":0,"byteOffset":start,"byteLength":self.bin.len()-start}));
        let accessors = self.doc["accessors"].as_array_mut().unwrap();
        let i = accessors.len();
        accessors
            .push(json!({"bufferView":n,"componentType":component,"count":data.len(),"type":kind}));
        (i, start)
    }
    pub fn vectors(&mut self, name: &str, points: &[[f32; 3]]) -> (usize, usize) {
        let (i, offset) = self.append("VEC3", 5126, points);
        if name == "POSITION" {
            self.bounds(i, points)
        }
        (i, offset)
    }
    pub fn bounds(&mut self, i: usize, points: &[[f32; 3]]) {
        let (mut lo, mut hi) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
        for &v in points {
            let p = Vec3::from(v);
            lo = lo.min(p);
            hi = hi.max(p);
        }
        self.doc["accessors"][i]["min"] = json!(lo.to_array());
        self.doc["accessors"][i]["max"] = json!(hi.to_array());
    }
}
pub(super) fn tree(nodes: &[Value]) -> Result<(Vec<Option<usize>>, Vec<usize>)> {
    let mut parents = vec![None; nodes.len()];
    for (i, node) in nodes.iter().enumerate() {
        if let Some(kids) = node.get("children") {
            for child in kids.as_array().ok_or("Expected children")? {
                let j = id(child)?;
                if parents
                    .get_mut(j)
                    .ok_or("Invalid child id")?
                    .replace(i)
                    .is_some()
                {
                    return Err("Node with multiple parents".into());
                }
            }
        }
    }
    let mut order: Vec<_> = (0..nodes.len()).filter(|&i| parents[i].is_none()).collect();
    let mut k = 0;
    while k < order.len() {
        if let Some(kids) = nodes[order[k]]["children"].as_array() {
            for c in kids {
                order.push(id(c)?);
            }
        }
        k += 1;
    }
    if k != nodes.len() {
        return Err("Cycle in skeleton".into());
    }
    Ok((parents, order))
}
