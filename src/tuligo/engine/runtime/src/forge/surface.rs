//! Batched GPU construction. See Bevy's compute_mesh example for the storage
//! buffer pattern. Tuligo supplies the control lattices and the GLB layout.
use super::{shape::craft::Surface, verify_mesh, Geometry, Result};
use crate::gpu::{bytes, Gpu};
use ash::vk;
use rayon::prelude::*;
use serde_json::Value;
use std::io::Cursor;

pub struct Builder {
    pipeline: vk::Pipeline,
    layout: vk::PipelineLayout,
}
impl Builder {
    pub unsafe fn new(g: &Gpu) -> Self {
        let d = &g.d;
        let stage = vk::ShaderStageFlags::COMPUTE;
        let range = [vk::PushConstantRange::default().stage_flags(stage).size(40)];
        let layout = d
            .create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default().push_constant_ranges(&range),
                None,
            )
            .unwrap();
        let code = ash::util::read_spv(&mut Cursor::new(include_bytes!(
            "../../shaders/surface.spv"
        )))
        .unwrap();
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
            .expect("surface pipeline")[0];
        d.destroy_shader_module(module, None);
        Self { pipeline, layout }
    }
    pub unsafe fn destroy(&self, d: &ash::Device) {
        d.destroy_pipeline(self.pipeline, None);
        d.destroy_pipeline_layout(self.layout, None);
    }
    pub unsafe fn build(
        &self,
        g: &mut Gpu,
        work: &[(String, Value, Surface)],
    ) -> Result<Vec<(String, Geometry)>> {
        if work.is_empty() {
            return Ok(vec![]);
        }
        let mut src = Vec::<f32>::new();
        let mut len = 0usize;
        let mut blocks = Vec::new();
        for (_, _, s) in work {
            let end = len + s.vertices() * 11 * 4;
            blocks.push((src.len() * 4, len, end));
            src.extend_from_slice(&s.data);
            len = end + s.indices() * 4;
        }
        let mark = g.frame_mark();
        let input = g.upload(&src, vk::BufferUsageFlags::STORAGE_BUFFER);
        drop(src);
        let output = g.storage(len as u64);
        g.submit("surface", |cmd| {
            g.d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.pipeline);
            for ((_, _, s), &(a, b, c)) in work.iter().zip(&blocks) {
                let mut pc = [0u32; 10];
                for (pair, addr) in pc[..6].chunks_exact_mut(2).zip([
                    input.addr + a as u64,
                    output.addr + b as u64,
                    output.addr + c as u64,
                ]) {
                    pair.copy_from_slice(&[addr as u32, (addr >> 32) as u32]);
                }
                pc[6..].copy_from_slice(&[
                    s.n as u32,
                    s.rows as u32,
                    s.kind as u32,
                    s.vertices() as u32,
                ]);
                g.d.cmd_push_constants(
                    cmd,
                    self.layout,
                    vk::ShaderStageFlags::COMPUTE,
                    0,
                    bytes(&pc),
                );
                g.d.cmd_dispatch(cmd, pc[9].div_ceil(128), 1, 1);
            }
        });
        let result = g.download(output, |buf| {
            work.par_iter()
                .zip(blocks.par_iter())
                .map(|((name, key, s), &(_, b, c))| {
                    let v = bytemuck::cast_slice(&buf[b..c]);
                    let i = bytemuck::cast_slice(&buf[c..c + s.indices() * 4]);
                    let mesh = s.assemble(v, i).map_err(|e| format!("{name}: {e}"))?;
                    Ok((name.clone(), verify_mesh(mesh, key.clone())?))
                })
                .collect::<Result<Vec<_>>>()
        });
        g.end_frame(mark);
        result
    }
}
