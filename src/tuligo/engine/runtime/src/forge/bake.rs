//! One Vulkan compute pipeline per recipe, independent of the trace pipeline.
//! Only portable GLB export requires a readback. Keep the scratch buffer for
//! equal or smaller bakes, with ownership and release bounded by this batch.
use super::{number, require, size, Result};
use crate::gpu::{bytes, Buf, Gpu};
use ash::vk;
use image::ImageEncoder;
use rayon::prelude::*;
use serde_json::Value;
use std::{io::Cursor, time::Instant};

pub struct Paint {
    pub spec: Value,
    pub maps: Vec<Vec<u8>>,
}

pub struct Baker {
    pub(super) gpu: Gpu,
    pub(super) builder: Option<super::surface::Builder>,
    pipeline: vk::Pipeline,
    layout: vk::PipelineLayout,
    set_layout: vk::DescriptorSetLayout,
    pool: vk::DescriptorPool,
    set: vk::DescriptorSet,
    scratch: Option<(Buf, u64)>,
    pub dispatch_s: f64,
    pub encode_s: f64,
}

pub fn params(v: &Value) -> Result<[u32; 13]> {
    require(
        v,
        &[
            "size",
            "seed",
            "cells",
            "color",
            "roughness",
            "variation",
            "pores",
            "relief",
            "metallic",
            "finish",
        ],
    )?;
    let [w, h] = size(v, "size", [512, 512], 16, 4096)?;
    // Three packed output planes must fit a single Vulkan storage buffer.
    if w * h > 8 * 1024 * 1024 {
        return Err("Material exceeds 8 Mi texels".into());
    }
    let cells = v
        .get("cells")
        .unwrap_or(&Value::from(12))
        .as_u64()
        .filter(|x| (1..=512).contains(x))
        .ok_or("Invalid cell frequency")?;
    let seed = v
        .get("seed")
        .map_or(Some(0), Value::as_u64)
        .and_then(|x| u32::try_from(x).ok())
        .ok_or("Invalid material seed")?;
    let c = super::vector(v, "color")?;
    if c.min_element() < 0. || c.max_element() > 1. {
        return Err("Color must be sRGB in 0..1".into());
    }
    let mut p = [0u32; 13];
    p[12] = match v.get("finish").map(Value::as_str) {
        None | Some(Some("plain")) => 0,
        Some(Some("glaze")) => 1,
        Some(Some("linen")) => 2,
        Some(Some("walnut")) => 3,
        Some(Some("stripe")) => 4,
        Some(Some("stoneware")) => 5,
        Some(Some("walnut_axial")) => 6,
        _ => return Err("Unknown material finish".into()),
    };
    p[..4].copy_from_slice(&[w, h, seed, cells as u32]);
    p[4..7].copy_from_slice(&c.to_array().map(f32::to_bits));
    for (i, (key, default, max)) in [
        ("roughness", 0.5, 1.),
        ("variation", 0.24, 2.),
        ("relief", 0.003, 1.),
        ("pores", 0., 1.),
        ("metallic", 0., 1.),
    ]
    .into_iter()
    .enumerate()
    {
        p[7 + i] = number(v, key, default, 0., max)?.to_bits();
    }
    Ok(p)
}
impl Baker {
    pub unsafe fn new(surface: bool) -> Self {
        let gpu = Gpu::with_edits(surface);
        let builder = gpu.edit_fp64.then(|| super::surface::Builder::new(&gpu));
        let d = &gpu.d;
        let stage = vk::ShaderStageFlags::COMPUTE;
        let ty = vk::DescriptorType::STORAGE_BUFFER;
        let bindings = [vk::DescriptorSetLayoutBinding::default()
            .binding(0)
            .descriptor_count(1)
            .stage_flags(stage)
            .descriptor_type(ty)];
        let set_layout = d
            .create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
                None,
            )
            .unwrap();
        let sizes = [vk::DescriptorPoolSize {
            ty,
            descriptor_count: 1,
        }];
        let pool = d
            .create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default()
                    .max_sets(1)
                    .pool_sizes(&sizes),
                None,
            )
            .unwrap();
        let layouts = [set_layout];
        let set = d
            .allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(pool)
                    .set_layouts(&layouts),
            )
            .unwrap()[0];
        let range = [vk::PushConstantRange::default().stage_flags(stage).size(52)];
        let layout = d
            .create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default()
                    .set_layouts(&layouts)
                    .push_constant_ranges(&range),
                None,
            )
            .unwrap();
        let code = ash::util::read_spv(&mut Cursor::new(include_bytes!(
            "../../shaders/procedural.spv"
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
            .expect("procedural compute pipeline")[0];
        d.destroy_shader_module(module, None);
        Self {
            gpu,
            builder,
            pipeline,
            layout,
            set_layout,
            pool,
            set,
            scratch: None,
            dispatch_s: 0.,
            encode_s: 0.,
        }
    }
    pub unsafe fn bake(&mut self, spec: &Value) -> Result<Paint> {
        let p = params(spec)?;
        let (w, h) = (p[0], p[1]);
        let len = u64::from(w) * u64::from(h) * 12;
        let start = Instant::now();
        let gpu = &mut self.gpu;
        if self.scratch.is_none_or(|(_, n)| n < len) {
            // This private Gpu has no scene buffers.
            gpu.end_frame((0, 0));
            self.scratch = Some((gpu.storage(len), len));
        }
        let buf = self.scratch.unwrap().0;
        let info = [vk::DescriptorBufferInfo::default().buffer(buf.h).range(len)];
        let d = &gpu.d;
        d.update_descriptor_sets(
            &[vk::WriteDescriptorSet::default()
                .dst_set(self.set)
                .dst_binding(0)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .buffer_info(&info)],
            &[],
        );
        gpu.submit("bake", |cmd| {
            d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.pipeline);
            d.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::COMPUTE,
                self.layout,
                0,
                &[self.set],
                &[],
            );
            d.cmd_push_constants(
                cmd,
                self.layout,
                vk::ShaderStageFlags::COMPUTE,
                0,
                bytes(&p),
            );
            d.cmd_dispatch(cmd, w.div_ceil(8), h.div_ceil(8), 1);
        });
        let pixels = gpu.download_prefix(buf, len, |data| data.to_vec());
        self.dispatch_s += start.elapsed().as_secs_f64();
        let start = Instant::now();
        let maps = pixels
            .par_chunks_exact((w * h * 4) as usize)
            .map(|plane| {
                use image::codecs::png::*;
                let mut png = Vec::new();
                PngEncoder::new_with_quality(&mut png, CompressionType::Fast, FilterType::Sub)
                    .write_image(plane, w, h, image::ColorType::Rgba8)
                    .unwrap();
                png
            })
            .collect();
        self.encode_s += start.elapsed().as_secs_f64();
        Ok(Paint {
            spec: spec.clone(),
            maps,
        })
    }
}
impl Drop for Baker {
    fn drop(&mut self) {
        unsafe {
            let d = &self.gpu.d;
            if let Some(p) = &self.builder {
                p.destroy(d);
            }
            d.destroy_pipeline(self.pipeline, None);
            d.destroy_pipeline_layout(self.layout, None);
            d.destroy_descriptor_pool(self.pool, None);
            d.destroy_descriptor_set_layout(self.set_layout, None);
        }
    }
}
