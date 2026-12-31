//! Windows Vulkan/CUDA interop adapted from Vork crates/vork-render/src/denoise/gpu.rs,
//! 7d71975b74af1fa1dc1c154baa15ff995889c856. Copyright (c) 2026 Nullframe, Inc.
//! MIT, see ../integrations/vork.LICENSE. Tuligo uses ash, synchronous RT filtering,
//! and one packed, non-dedicated allocation for three inputs and the filtered image.
use super::*;
use crate::gpu::{bytes, Buf, Gpu, Pic};
use ash::vk;
use std::{cell::Cell, io::Cursor};

pub struct Shared {
    filter: Study,
    inputs: Buf,
    plane: u64,
    n: usize,
    pipeline: vk::Pipeline,
    layout: vk::PipelineLayout,
    counts: Buf,
    resolved: Buf,
    width: u32,
    zeros: Vec<u32>,
    calls: Cell<u64>,
}
impl Shared {
    #[cfg(not(windows))]
    pub unsafe fn new(_: &mut Gpu, _: &Path, _: u32, _: u32, _: u32) -> Self {
        panic!("Windows OIDN interop required")
    }
    #[cfg(windows)]
    pub unsafe fn new(g: &mut Gpu, path: &Path, w: u32, h: u32, spp: u32) -> Self {
        assert!(path.is_absolute() && path.is_file());
        let n = w as usize * h as usize;
        assert!((1..=40_000_000).contains(&n) && spp <= 1_048_576);
        let api = Api::load(path).expect("OIDN 2.x with CUDA");
        let id = (0..(api.count)())
            .find(|&i| {
                if (api.physical_int)(i, c"type".as_ptr()) != 3
                    || (api.physical_int)(i, c"uuidSupported".as_ptr()) == 0
                {
                    return false;
                }
                let mut len = 0;
                let data = (api.physical_data)(i, c"uuid".as_ptr(), &mut len);
                !data.is_null()
                    && len == 16
                    && std::slice::from_raw_parts(data.cast::<u8>(), 16) == g.uuid
            })
            .expect("No OIDN CUDA device matches the Vulkan UUID");
        let device = (api.new_by_id)(id);
        let mut s = Study {
            api,
            device,
            filter: null_mut(),
            buffers: [null_mut(); 4],
        };
        s.check();
        assert!(!device.is_null());
        let a = &s.api;
        (a.commit_device)(device);
        s.check();
        assert_eq!((a.device_int)(device, c"type".as_ptr()), 3);
        assert_eq!((a.device_int)(device, c"version".as_ptr()) / 10000, 2);
        let ty = 4; // OIDN_EXTERNAL_MEMORY_TYPE_FLAG_OPAQUE_WIN32
        assert_ne!(
            (a.device_int)(device, c"externalMemoryTypes".as_ptr()) as u32 & ty,
            0
        );
        let plane = 16 * n as u64;
        let (inputs, handle, len) = g.export_denoise(4 * plane);
        #[link(name = "kernel32")]
        extern "system" {
            fn CloseHandle(h: isize) -> i32;
        }
        s.buffers[0] = (a.shared_win32)(device, ty, handle as Handle, std::ptr::null(), len);
        CloseHandle(handle);
        s.check();
        assert!(!s.buffers[0].is_null(), "Win32 buffer import");
        s.filter = (a.new_filter)(device, c"RT".as_ptr());
        s.check();
        assert!(!s.filter.is_null());
        for (i, key) in [c"color", c"albedo", c"normal"].iter().enumerate() {
            (a.image)(
                s.filter,
                key.as_ptr(),
                s.buffers[0],
                3,
                w as usize,
                h as usize,
                i * plane as usize,
                16,
                16 * w as usize,
            );
        }
        (a.image)(
            s.filter,
            c"output".as_ptr(),
            s.buffers[0],
            3,
            w as usize,
            h as usize,
            3 * plane as usize,
            16,
            16 * w as usize,
        );
        (a.boolean)(s.filter, c"hdr".as_ptr(), true);
        (a.integer)(s.filter, c"quality".as_ptr(), 6);
        (a.integer)(s.filter, c"maxMemoryMB".as_ptr(), 768);
        (a.commit_filter)(s.filter);
        s.check();
        let zeros = vec![0; spp as usize + 1];
        let counts = g.upload(
            &zeros,
            vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::TRANSFER_SRC,
        );
        let d = &g.d;
        let stage = vk::ShaderStageFlags::COMPUTE;
        let range = [vk::PushConstantRange::default().stage_flags(stage).size(32)];
        let layout = d
            .create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default().push_constant_ranges(&range),
                None,
            )
            .unwrap();
        let code = ash::util::read_spv(&mut Cursor::new(include_bytes!(
            "../../shaders/oidn_input.spv"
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
            .expect("OIDN guide pipeline")[0];
        d.destroy_shader_module(module, None);
        Self {
            filter: s,
            width: w,
            resolved: g.storage(12 * n as u64),
            inputs,
            plane,
            n,
            pipeline,
            layout,
            counts,
            zeros,
            calls: Cell::new(0),
        }
    }
    pub unsafe fn destroy(self, d: &ash::Device) {
        d.destroy_pipeline(self.pipeline, None);
        d.destroy_pipeline_layout(self.layout, None);
        // Study::drop releases the imported OIDN buffer before Gpu frees VkDeviceMemory.
    }
    pub unsafe fn copy(&self, g: &Gpu, image: Pic, slot: u64) {
        assert!(slot < 3 && image.w as usize * image.ht as usize == self.n);
        let region = Gpu::region(image.w, image.ht).buffer_offset(slot * self.plane);
        g.submit("denoise_transfer", |c| {
            g.d.cmd_copy_image_to_buffer(
                c,
                image.h,
                vk::ImageLayout::GENERAL,
                self.inputs.h,
                &[region],
            )
        });
    }
    unsafe fn transfer(&self, g: &Gpu, c: vk::CommandBuffer, release: bool) {
        use vk::{AccessFlags as A, PipelineStageFlags as S};
        let ext = vk::QUEUE_FAMILY_EXTERNAL;
        let (src, dst) = if release {
            (g.family, ext)
        } else {
            (ext, g.family)
        };
        let barrier = vk::BufferMemoryBarrier::default()
            .buffer(self.inputs.h)
            .size(vk::WHOLE_SIZE)
            .src_queue_family_index(src)
            .dst_queue_family_index(dst)
            .src_access_mask(if release { A::MEMORY_WRITE } else { A::empty() })
            .dst_access_mask(if release {
                A::empty()
            } else {
                A::MEMORY_WRITE | A::MEMORY_READ
            });
        g.d.cmd_pipeline_barrier(
            c,
            S::ALL_COMMANDS,
            S::ALL_COMMANDS,
            vk::DependencyFlags::empty(),
            &[],
            &[barrier],
            &[],
        );
    }
    pub unsafe fn execute(
        &self,
        g: &Gpu,
        adaptive: bool,
    ) -> (Vec<Vec3>, serde_json::Value, Option<Vec<u32>>) {
        let start = Instant::now();
        if adaptive {
            g.update(self.counts, bytes(&self.zeros));
        }
        g.submit("denoise_prepare", |cmd| {
            let d = &g.d;
            let words = [
                self.inputs.addr,
                self.counts.addr,
                self.n as u64
                    | if adaptive {
                        ((self.zeros.len() - 1) as u64) << 32
                    } else {
                        0
                    },
                self.width as u64,
            ];
            d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.pipeline);
            d.cmd_push_constants(
                cmd,
                self.layout,
                vk::ShaderStageFlags::COMPUTE,
                0,
                bytes(&words),
            );
            d.cmd_dispatch(cmd, 512, (self.n as u32).div_ceil(65536), 1);
            self.transfer(g, cmd, true);
        });
        // Gpu::submit completes queue work before CUDA starts. Synchronous OIDN
        // execution ends before Vulkan reacquires all four planes.
        let f = &self.filter;
        (f.api.execute)(f.filter);
        f.check();
        g.submit("denoise_transfer", |c| {
            self.transfer(g, c, false);
            let words = [
                self.inputs.addr,
                self.resolved.addr,
                self.n as u64 | (0xffff_ffffu64 << 32),
                self.width as u64,
            ];
            g.d.cmd_bind_pipeline(c, vk::PipelineBindPoint::COMPUTE, self.pipeline);
            g.d.cmd_push_constants(
                c,
                self.layout,
                vk::ShaderStageFlags::COMPUTE,
                0,
                bytes(&words),
            );
            g.d.cmd_dispatch(c, 512, (self.n as u32).div_ceil(65536), 1);
        });
        let output: Vec<Vec3> = g.download(self.resolved, |data| {
            bytemuck::cast_slice::<_, [f32; 3]>(data)
                .iter()
                .map(|&p| Vec3::from_array(p))
                .collect()
        });
        assert!(output.par_iter().all(|p| p.is_finite()));
        let bins = adaptive.then(|| {
            g.download(self.counts, |raw| {
                bytemuck::cast_slice::<_, u32>(raw).to_vec()
            })
        });
        self.calls.set(self.calls.get() + 1);
        let meta = serde_json::json!({"device":"CUDA","shared_vulkan_bytes":4*self.plane,"input_host_upload_bytes":0,"resident_call":self.calls.get(),"seconds":start.elapsed().as_secs_f64(),"reconstruction":"gaussian-0.5px"});
        (output, meta, bins)
    }
}
