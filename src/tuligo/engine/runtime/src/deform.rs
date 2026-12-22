//! Fixed-topology edits. This uses the compute -> AS update sequence from NVIDIA's
//! Vulkan ray tracing tutorial, sample 14. Input is a read-only glTF cache, never
//! last frame's output. Projected UVs and unsupported transforms use the CPU.
use crate::{
    edit::Source,
    gpu::{bytes, Buf, Gpu},
    model::{self, Draw},
};
use ash::vk;
use glam::Mat4;
use std::{collections::HashMap, io::Cursor, ops::Range};

pub struct Part {
    pub key: String,
    pub dst: Range<usize>,
    offsets: [u64; 3],
}
pub struct Pipeline {
    pub parts: HashMap<usize, Part>,
    pub bytes: usize,
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
}

fn diagonal(m: Mat4) -> bool {
    let [x, y, z, t] = m.to_cols_array_2d();
    let s = [x[0], y[1], z[2]];
    m == Mat4::from_scale_rotation_translation(
        s.into(),
        glam::Quat::IDENTITY,
        glam::vec3(t[0], t[1], t[2]),
    ) && s.iter().all(|v| *v > 0. && v.is_finite())
        && m.inverse().is_finite()
}

impl Pipeline {
    pub unsafe fn new(g: &mut Gpu, source: &Source) -> Self {
        let (doc, bin, draws) = source.geometry();
        let mut parts = HashMap::new();
        let mut data = Vec::<u8>::new();
        let mut cached = HashMap::new();
        for &(mesh, _, id) in draws {
            let Some((key, dst)) = source.single_span(id) else {
                continue;
            };
            let Some([p]) = doc["meshes"][mesh]["primitives"]
                .as_array()
                .map(Vec::as_slice)
            else {
                continue;
            };
            let a = &p["attributes"];
            if crate::pbr::bindings()[key]["asset"] != "glb:uv0"
                || !a["NORMAL"].is_u64()
                || !p["indices"].is_u64()
                || dst.is_empty()
                || dst.len() > 128 * 65535
            {
                continue;
            }
            let offsets = if let Some(&old) = cached.get(&mesh) {
                old
            } else {
                let pos = model::xyz(doc, bin, &a["POSITION"]);
                let normals = model::xyz(doc, bin, &a["NORMAL"]);
                let indices = model::idx(doc, bin, &p["indices"]);
                assert_eq!(pos.len(), normals.len());
                assert_eq!(indices.len(), dst.len());
                assert!(indices.iter().all(|&i| (i as usize) < pos.len()));
                let slices = [bytes(&pos), bytes(&normals), bytes(&indices)];
                // Keep the extra cache bounded. A revision touching skipped nodes
                // is rebuilt by the regular path, including its UV projection.
                if data.len() + slices.iter().map(|s| s.len()).sum::<usize>() > 128 * 1024 * 1024 {
                    continue;
                }
                let off = slices.map(|s| {
                    let o = data.len() as u64;
                    data.extend_from_slice(s);
                    o
                });
                cached.insert(mesh, off);
                off
            };
            parts.insert(
                id,
                Part {
                    key: key.to_owned(),
                    dst,
                    offsets,
                },
            );
        }
        if !data.is_empty() {
            // Allocate before trace::prepare so rebuilding a trace pipeline cannot release it.
            let base = g.upload(&data, vk::BufferUsageFlags::STORAGE_BUFFER).addr;
            for part in parts.values_mut() {
                for v in &mut part.offsets {
                    *v += base;
                }
            }
        }
        let d = &g.d;
        let stage = vk::ShaderStageFlags::COMPUTE;
        let range = [vk::PushConstantRange::default().stage_flags(stage).size(96)];
        let layout = d
            .create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default().push_constant_ranges(&range),
                None,
            )
            .unwrap();
        let code =
            ash::util::read_spv(&mut Cursor::new(include_bytes!("../shaders/deform.spv"))).unwrap();
        let module = d
            .create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)
            .unwrap();
        let info = vk::PipelineShaderStageCreateInfo::default()
            .stage(stage)
            .module(module)
            .name(c"main");
        let pipeline = d
            .create_compute_pipelines(
                vk::PipelineCache::null(),
                &[vk::ComputePipelineCreateInfo::default()
                    .stage(info)
                    .layout(layout)],
                None,
            )
            .expect("deform compute pipeline")[0];
        d.destroy_shader_module(module, None);
        Self {
            parts,
            bytes: data.len(),
            layout,
            pipeline,
        }
    }
    pub fn supports(&self, edits: &[Draw]) -> bool {
        edits
            .iter()
            .all(|&(_, m, id)| self.parts.contains_key(&id) && diagonal(m))
    }
    pub unsafe fn write(&self, g: &Gpu, c: vk::CommandBuffer, d: &Draw, pos: Buf, norm: Buf) {
        let &(_, m, id) = d;
        let part = &self.parts[&id];
        let inv = m.inverse().transpose();
        let off = part.dst.start as u64 * 12;
        let mut push = [0u32; 24];
        let [p, n, i] = part.offsets;
        for (dst, addr) in
            push[..10]
                .chunks_exact_mut(2)
                .zip([p, n, i, pos.addr + off, norm.addr + off])
        {
            dst.copy_from_slice(&[addr as u32, (addr >> 32) as u32]);
        }
        let count = part.dst.len() as u32;
        push[10] = count;
        push[12..16].copy_from_slice(&[m.x_axis.x, m.y_axis.y, m.z_axis.z, 0.].map(f32::to_bits));
        push[16..20].copy_from_slice(&m.w_axis.to_array().map(f32::to_bits));
        push[20..24]
            .copy_from_slice(&[inv.x_axis.x, inv.y_axis.y, inv.z_axis.z, 0.].map(f32::to_bits));
        g.d.cmd_bind_pipeline(c, vk::PipelineBindPoint::COMPUTE, self.pipeline);
        g.d.cmd_push_constants(
            c,
            self.layout,
            vk::ShaderStageFlags::COMPUTE,
            0,
            bytes(&push),
        );
        g.d.cmd_dispatch(c, count.div_ceil(128), 1, 1);
    }
    pub unsafe fn destroy(self, d: &ash::Device) {
        d.destroy_pipeline(self.pipeline, None);
        d.destroy_pipeline_layout(self.layout, None);
    }
}
#[test]
fn only_axis_aligned_positive_scales_use_the_fast_path() {
    assert!(diagonal(
        Mat4::from_translation(glam::Vec3::Y) * Mat4::from_scale(glam::vec3(1., 2., 3.))
    ));
    assert!(!diagonal(Mat4::from_rotation_y(0.1)));
    assert!(!diagonal(Mat4::from_scale(glam::vec3(-1., 1., 1.))));
    assert!(!diagonal(Mat4::ZERO));
}
