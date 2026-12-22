//! Gather borrowed slices, not a second model-sized copy of every revision.
use super::{bake::Paint, shape::Mesh, Geometry, Result};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};

struct FileLayout<'a> {
    doc: Value,
    length: usize,
    chunks: Vec<&'a [u8]>,
}
fn add(dst: &mut Value, v: Value) -> usize {
    let xs = dst.as_array_mut().unwrap();
    xs.push(v);
    xs.len() - 1
}
impl<'a> FileLayout<'a> {
    fn view(&mut self, data: &'a [u8]) -> usize {
        let id = add(
            &mut self.doc["bufferViews"],
            json!({"buffer":0,"byteOffset":self.length,"byteLength":data.len()}),
        );
        self.chunks.push(data);
        self.length += data.len().next_multiple_of(4);
        id
    }
    fn attr<T: bytemuck::Pod>(&mut self, values: &'a [T], kind: &str) -> usize {
        let id = self.view(bytemuck::cast_slice(values));
        let index = kind == "SCALAR";
        self.doc["bufferViews"][id]["target"] = if index { 34963 } else { 34962 }.into();
        add(
            &mut self.doc["accessors"],
            json!({"bufferView":id,"componentType":if index {5125}else{5126},
            "count":values.len(),"type":kind}),
        )
    }
    fn geometry(&mut self, name: &str, mesh: &'a Mesh, bounds: [[f32; 3]; 2], mat: usize) {
        let p = self.attr(&mesh.pos, "VEC3");
        self.doc["accessors"][p]["min"] = json!(bounds[0]);
        self.doc["accessors"][p]["max"] = json!(bounds[1]);
        let n = self.attr(&mesh.norm, "VEC3");
        let t = self.attr(&mesh.tangent, "VEC4");
        let uv = self.attr(&mesh.uv, "VEC2");
        let ix = self.attr(&mesh.index, "SCALAR");
        let id = add(
            &mut self.doc["meshes"],
            json!({"name":name,"primitives":[{"material":mat,"indices":ix,
            "attributes":{"POSITION":p,"NORMAL":n,"TANGENT":t,"TEXCOORD_0":uv}}]}),
        );
        let node = add(&mut self.doc["nodes"], json!({"name":name,"mesh":id}));
        add(&mut self.doc["scenes"][0]["nodes"], node.into());
    }
    fn material(&mut self, name: &str, paint: &'a Paint) -> usize {
        let mut ids = Vec::new();
        for (png, kind) in paint.maps.iter().zip(["base", "mr", "normal"]) {
            let id = self.view(png);
            let image = add(
                &mut self.doc["images"],
                json!({"name":format!("{name} {kind}"),"mimeType":"image/png","bufferView":id}),
            );
            ids.push(add(&mut self.doc["textures"], json!({"source":image})));
        }
        add(
            &mut self.doc["materials"],
            json!({"name":name,
            "pbrMetallicRoughness":{"baseColorTexture":{"index":ids[0]},"metallicRoughnessTexture":{"index":ids[1]}},
            "normalTexture":{"index":ids[2]}}),
        )
    }
    fn output(mut self, path: &Path) -> std::io::Result<()> {
        self.doc["buffers"] = json!([{"byteLength":self.length}]);
        let mut head = serde_json::to_vec(&self.doc)?;
        head.resize(head.len().next_multiple_of(4), b' ');
        let length = u32::try_from(self.length + head.len() + 28).map_err(std::io::Error::other)?;
        let mut f = BufWriter::new(File::create_new(path)?);
        f.write_all(bytemuck::cast_slice(&[
            0x46546c67u32,
            2,
            length,
            head.len() as u32,
            0x4e4f534a,
        ]))?;
        f.write_all(&head)?;
        f.write_all(bytemuck::cast_slice(&[self.length as u32, 0x004e4942]))?;
        for bytes in self.chunks {
            f.write_all(bytes)?;
            f.write_all(&[0; 3][..bytes.len().next_multiple_of(4) - bytes.len()])?;
        }
        f.flush()
    }
}
pub fn save(
    path: &Path,
    parts: &Value,
    models: &BTreeMap<String, Geometry>,
    paints: &BTreeMap<String, Paint>,
) -> Result<()> {
    let mut doc = FileLayout {
        length: 0,
        chunks: Vec::new(),
        doc: json!({
            "asset":{"version":"2.0","generator":"Tuligo Rust procedural"},"scene":0,"scenes":[{"nodes":[]}],
            "nodes":[],"meshes":[],"accessors":[],"bufferViews":[],"materials":[],"textures":[],"images":[]
        }),
    };
    let ids: BTreeMap<_, _> = paints
        .iter()
        .map(|(key, v)| (key.as_str(), doc.material(key, v)))
        .collect();
    for (key, geo) in models {
        doc.geometry(
            key,
            &geo.mesh,
            geo.bounds,
            ids[parts[key]["material"].as_str().unwrap()],
        );
    }
    doc.output(path).map_err(|e| e.to_string())
}
