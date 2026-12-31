//! Offscreen Vulkan 1.3 host for the upstream Truvis offline_rt ABI. Synchronous submissions.
use ash::{
    khr::{acceleration_structure as accel, ray_tracing_pipeline as rt},
    vk, Device, Entry, Instance,
};
use bytemuck::Pod;
use std::{ffi::CStr, ptr};
use vk::{
    AccessFlags as A, BufferUsageFlags as B, ImageLayout as L, MemoryPropertyFlags as M,
    PipelineStageFlags as S,
};

#[derive(Clone, Copy)]
pub struct Buf {
    pub h: vk::Buffer,
    pub addr: u64,
    mem: vk::DeviceMemory,
    len: u64,
}
#[derive(Clone, Copy)]
pub struct Pic {
    pub h: vk::Image,
    pub view: vk::ImageView,
    pub w: u32,
    pub ht: u32,
}
// Keep the original compatible type for uploads, device allocations and fallback.
fn memory_types(
    types: &[vk::MemoryType],
    mask: u32,
    flags: M,
    readback: bool,
) -> (u32, Option<u32>) {
    let find = |required| {
        types
            .iter()
            .enumerate()
            .find(|(i, ty)| mask & (1u32 << i) != 0 && ty.property_flags.contains(required))
            .map(|(i, _)| i as u32)
    };
    let default = find(flags).expect("No compatible Vulkan memory type");
    let preferred = if readback {
        find(flags | M::HOST_CACHED).filter(|&i| i != default)
    } else {
        None
    };
    (default, preferred)
}

#[test]
fn cached_memory_is_optional_and_only_for_readback() {
    let host = M::HOST_VISIBLE | M::HOST_COHERENT;
    let types = [
        host,
        M::HOST_VISIBLE | M::HOST_CACHED,
        host | M::HOST_CACHED,
    ]
    .map(|property_flags| vk::MemoryType {
        property_flags,
        heap_index: 0,
    });
    assert_eq!(memory_types(&types, 7, host, true), (0, Some(2)));
    assert_eq!(memory_types(&types, 7, host, false), (0, None));
    assert_eq!(memory_types(&types, 3, host, true), (0, None));
    assert_eq!(memory_types(&types, 4, host, true), (2, None));
}

// Run alone with TULIGO_PROFILE=verify on a compatible device.
#[test]
#[ignore = "requires Vulkan ray tracing and TULIGO_PROFILE=verify"]
fn profile_device_allocations_and_query_rollover() {
    unsafe {
        let g = Gpu::open(false, false);
        let a = g.alloc(1025, B::STORAGE_BUFFER, false);
        let b = g.alloc(65539, B::STORAGE_BUFFER, false);
        // Compare against independent queries of the bound buffer requirements.
        let sa = g.d.get_buffer_memory_requirements(a.h).size;
        let sb = g.d.get_buffer_memory_requirements(b.h).size;
        g.destroy(a);
        for _ in 0..140 {
            g.submit("empty", |_| {});
        }
        let frame = g.snapshot().unwrap();
        assert_eq!(frame["bytes"]["local"]["peak"], sa + sb);
        assert_eq!(frame["bytes"]["local"]["end"], sb);
        assert_eq!(frame["gpu"]["lost"], 0);
        assert_eq!(frame["gpu"]["submissions"], 140);
        assert_eq!(frame["gpu"]["empty_ticks"].as_array().unwrap().len(), 280);
        g.destroy(b);
        let next = g.snapshot().unwrap();
        assert_eq!(next["bytes"]["local"]["start"], sb);
        assert_eq!(next["bytes"]["local"]["end"], 0);
        assert_eq!(next["gpu"]["submissions"], 0);
        assert!(next["gpu"]["sum_s"].is_null());
    }
}

pub struct Gpu {
    profiler: Option<Box<crate::profiler::Profiler>>,
    readback: std::cell::Cell<Option<Buf>>,
    pub _entry: Entry,
    inst: Instance,
    pub d: Device,
    pub ac: accel::Device,
    pub ray: rt::Device,
    pub q: vk::Queue,
    pool: vk::CommandPool,
    cmd: vk::CommandBuffer,
    pub rt_info: vk::PhysicalDeviceRayTracingPipelinePropertiesKHR<'static>,
    m: vk::PhysicalDeviceMemoryProperties,
    bufs: Vec<Buf>,
    imgs: Vec<(Pic, vk::DeviceMemory)>,
    acc: Vec<vk::AccelerationStructureKHR>,
    pub programs: crate::trace::Programs,
    pub trace: Option<crate::trace::Pipeline>,
    pub deform: Option<crate::deform::Pipeline>,
    pub refit: bool,
    pub edit_fp64: bool,
    pub bridge: Option<crate::oidn::Shared>,
    pub family: u32,
    pub uuid: [u8; 16],
    physical: vk::PhysicalDevice,
}
pub fn bytes<T>(x: &[T]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(x.as_ptr().cast(), std::mem::size_of_val(x)) }
}
impl Gpu {
    pub unsafe fn with_edits(compute: bool) -> Self {
        Self::open(compute, false)
    }
    pub unsafe fn open(compute: bool, external: bool) -> Self {
        let timer = std::time::Instant::now();
        let e = Entry::load().unwrap();
        let app = vk::ApplicationInfo::default()
            .application_name(c"Waterframe")
            .api_version(vk::API_VERSION_1_3);
        let ins = e
            .create_instance(
                &vk::InstanceCreateInfo::default().application_info(&app),
                None,
            )
            .unwrap();
        let loader = timer.elapsed().as_secs_f64();
        let p = ins
            .enumerate_physical_devices()
            .unwrap()
            .into_iter()
            .find(|&p| ins.get_physical_device_properties(p).vendor_id == 0x10de)
            .expect("RTX device");
        let mut rt_info = vk::PhysicalDeviceRayTracingPipelinePropertiesKHR::default();
        let mut id = vk::PhysicalDeviceIDProperties::default();
        let mut prop = vk::PhysicalDeviceProperties2::default()
            .push_next(&mut rt_info)
            .push_next(&mut id);
        ins.get_physical_device_properties2(p, &mut prop);
        eprintln!(
            "Device {:?} handle={} stride alignment={}",
            CStr::from_ptr(prop.properties.device_name.as_ptr()),
            rt_info.shader_group_handle_size,
            rt_info.shader_group_handle_alignment
        );
        let qi = ins
            .get_physical_device_queue_family_properties(p)
            .iter()
            .position(|x| {
                x.queue_flags
                    .contains(vk::QueueFlags::COMPUTE | vk::QueueFlags::GRAPHICS)
            })
            .unwrap() as u32;
        let qs = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(qi)
            .queue_priorities(&[1.])];
        let ext = [
            accel::NAME,
            rt::NAME,
            ash::khr::deferred_host_operations::NAME,
            ash::khr::ray_query::NAME,
        ]
        .map(|c| c.as_ptr());
        let mut ext = ext.to_vec();
        if external {
            ext.push(ash::khr::external_memory_win32::NAME.as_ptr());
        }
        let mut f12 = vk::PhysicalDeviceVulkan12Features::default()
            .buffer_device_address(true)
            .scalar_block_layout(true)
            .runtime_descriptor_array(true)
            .descriptor_indexing(true)
            .shader_sampled_image_array_non_uniform_indexing(true)
            .vulkan_memory_model(true);
        let mut f13 = vk::PhysicalDeviceVulkan13Features::default()
            .maintenance4(true)
            .synchronization2(true);
        let mut fac = vk::PhysicalDeviceAccelerationStructureFeaturesKHR::default()
            .acceleration_structure(true);
        let mut frt =
            vk::PhysicalDeviceRayTracingPipelineFeaturesKHR::default().ray_tracing_pipeline(true);
        let mut frq = vk::PhysicalDeviceRayQueryFeaturesKHR::default().ray_query(true);
        let edit_fp64 = compute && ins.get_physical_device_features(p).shader_float64 != 0;
        let f = vk::PhysicalDeviceFeatures::default()
            .shader_float64(edit_fp64)
            .shader_int64(true)
            .shader_storage_image_read_without_format(true)
            .shader_storage_image_write_without_format(true)
            .shader_sampled_image_array_dynamic_indexing(true);
        let ci = vk::DeviceCreateInfo::default()
            .enabled_extension_names(&ext)
            .enabled_features(&f)
            .queue_create_infos(&qs)
            .push_next(&mut f12)
            .push_next(&mut f13)
            .push_next(&mut fac)
            .push_next(&mut frt)
            .push_next(&mut frq);
        let enumeration = timer.elapsed().as_secs_f64();
        let d = ins.create_device(p, &ci, None).expect("Vulkan features");
        // Material generation can open a device in the CLI process. Reserve
        // stdout for its single machine-readable response.
        eprintln!(
            "Vulkan loader={loader:.4}s enumerate={:.4}s create={:.4}s",
            enumeration - loader,
            timer.elapsed().as_secs_f64() - enumeration
        );
        let m = ins.get_physical_device_memory_properties(p);
        let q = d.get_device_queue(qi, 0);
        let pool = d
            .create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .queue_family_index(qi)
                    .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER),
                None,
            )
            .unwrap();
        let cmd = d
            .allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(pool)
                    .command_buffer_count(1),
            )
            .unwrap()[0];
        let ac = accel::Device::new(&ins, &d);
        let ray = rt::Device::new(&ins, &d);
        Self {
            readback: Default::default(),
            profiler: if cfg!(feature = "no-profiling") {
                None
            } else {
                crate::profiler::Profiler::new(&ins, p, &d, qi)
            },
            _entry: e,
            inst: ins,
            d,
            ac,
            ray,
            q,
            pool,
            cmd,
            rt_info,
            m,
            bufs: vec![],
            imgs: vec![],
            acc: vec![],
            programs: Default::default(),
            trace: None,
            deform: None,
            refit: false,
            edit_fp64,
            bridge: None,
            family: qi,
            uuid: id.device_uuid,
            physical: p,
        }
    }
    unsafe fn mem(
        &self,
        r: vk::MemoryRequirements,
        flags: M,
        addr: bool,
        readback: bool,
        kind: &'static str,
    ) -> vk::DeviceMemory {
        let (default, preferred) = memory_types(
            &self.m.memory_types[..self.m.memory_type_count as usize],
            r.memory_type_bits,
            flags,
            readback,
        );
        let mut info = vk::MemoryAllocateInfo::default()
            .memory_type_index(default)
            .allocation_size(r.size);
        let mut f =
            vk::MemoryAllocateFlagsInfo::default().flags(vk::MemoryAllocateFlags::DEVICE_ADDRESS);
        if addr {
            info = info.push_next(&mut f);
        }
        let track = |h, index| {
            if let Some(p) = self.profile() {
                p.allocation(&self.m, h, index, kind, r.size);
            }
            h
        };
        if let Some(index) = preferred {
            match self.d.allocate_memory(&info.memory_type_index(index), None) {
                Ok(memory) => return track(memory, index),
                Err(
                    vk::Result::ERROR_OUT_OF_HOST_MEMORY | vk::Result::ERROR_OUT_OF_DEVICE_MEMORY,
                ) => (),
                Err(error) => panic!("Vulkan readback allocation failed: {error:?}"),
            }
        }
        track(self.d.allocate_memory(&info, None).unwrap(), default)
    }
    #[inline(always)]
    pub fn profile(&self) -> Option<&crate::profiler::Profiler> {
        if cfg!(feature = "no-profiling") {
            None
        } else {
            self.profiler.as_deref()
        }
    }
    #[inline]
    pub fn snapshot(&self) -> Option<serde_json::Value> {
        self.profile()
            .map(|p| unsafe { p.snapshot(&self.d, &self.inst, self.physical) })
    }
    pub unsafe fn pass_boundary(&self, c: vk::CommandBuffer, next: &'static str) {
        if let Some(p) = self.profile() {
            p.boundary(&self.d, c, Some(next));
        }
    }
    pub unsafe fn submit(&self, stage: &'static str, body: impl FnOnce(vk::CommandBuffer)) {
        let c = self.cmd;
        self.d
            .reset_command_buffer(c, vk::CommandBufferResetFlags::empty())
            .unwrap();
        self.d
            .begin_command_buffer(
                c,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )
            .unwrap();
        self.bar(c);
        if let Some(p) = self.profile() {
            p.begin(&self.d, c, stage);
            body(c);
            p.boundary(&self.d, c, None);
        } else {
            body(c);
        }
        self.bar(c);
        self.d.end_command_buffer(c).unwrap();
        self.d
            .queue_submit(
                self.q,
                &[vk::SubmitInfo::default().command_buffers(&[c])],
                vk::Fence::null(),
            )
            .unwrap();
        self.d.queue_wait_idle(self.q).unwrap()
    }
    pub unsafe fn bar(&self, c: vk::CommandBuffer) {
        self.d.cmd_pipeline_barrier(
            c,
            S::ALL_COMMANDS,
            S::ALL_COMMANDS,
            vk::DependencyFlags::empty(),
            &[vk::MemoryBarrier::default()
                .src_access_mask(A::MEMORY_WRITE)
                .dst_access_mask(A::MEMORY_READ | A::MEMORY_WRITE)],
            &[],
            &[],
        );
    }
    unsafe fn alloc(&self, n: u64, usage: B, host: bool) -> Buf {
        let h = self
            .d
            .create_buffer(
                &vk::BufferCreateInfo::default()
                    .size(n)
                    .usage(usage | B::SHADER_DEVICE_ADDRESS),
                None,
            )
            .unwrap();
        let mem = self.mem(
            self.d.get_buffer_memory_requirements(h),
            if host {
                M::HOST_VISIBLE | M::HOST_COHERENT
            } else {
                M::DEVICE_LOCAL
            },
            true,
            host && usage == B::TRANSFER_DST,
            if host {
                "staging"
            } else if usage.contains(B::ACCELERATION_STRUCTURE_STORAGE_KHR) {
                "acceleration"
            } else if usage == B::STORAGE_BUFFER {
                "scratch"
            } else if usage.contains(B::SHADER_BINDING_TABLE_KHR) {
                "shader_table"
            } else if usage.contains(B::ACCELERATION_STRUCTURE_BUILD_INPUT_READ_ONLY_KHR) {
                "geometry"
            } else if usage.contains(B::TRANSFER_SRC) {
                "render_target"
            } else {
                "scene"
            },
        );
        self.d.bind_buffer_memory(h, mem, 0).unwrap();
        let addr = self
            .d
            .get_buffer_device_address(&vk::BufferDeviceAddressInfo::default().buffer(h));
        Buf {
            h,
            addr,
            mem,
            len: n,
        }
    }
    unsafe fn destroy(&self, b: Buf) {
        self.d.destroy_buffer(b.h, None);
        self.d.free_memory(b.mem, None);
        if let Some(p) = self.profile() {
            p.free(b.mem);
        }
    }
    unsafe fn stage(&self, data: &[u8]) -> Buf {
        let b = self.alloc(data.len() as _, B::TRANSFER_SRC, true);
        let p = self
            .d
            .map_memory(b.mem, 0, b.len, vk::MemoryMapFlags::empty())
            .unwrap();
        ptr::copy_nonoverlapping(data.as_ptr(), p.cast(), data.len());
        self.d.unmap_memory(b.mem);
        b
    }
    // Updates happen after the previous frame's synchronous submit has finished.
    pub unsafe fn update(&self, target: Buf, data: &[u8]) {
        assert_eq!(target.len, data.len() as u64);
        self.update_at(target, 0, data);
    }
    pub unsafe fn storage(&mut self, size: u64) -> Buf {
        let b = self.alloc(size, B::STORAGE_BUFFER | B::TRANSFER_SRC, false);
        self.bufs.push(b);
        b
    }
    // Adapted from Vork's denoise/gpu.rs (MIT, integrations/vork.LICENSE).
    // OIDN 2.3 on Windows exposes non-dedicated OPAQUE_WIN32 imports.
    #[cfg(windows)]
    pub unsafe fn export_denoise(&mut self, size: u64) -> (Buf, isize, usize) {
        let ty = vk::ExternalMemoryHandleTypeFlags::OPAQUE_WIN32;
        let usage = B::STORAGE_BUFFER | B::TRANSFER_DST | B::SHADER_DEVICE_ADDRESS;
        let desc = vk::PhysicalDeviceExternalBufferInfo::default()
            .usage(usage)
            .handle_type(ty);
        let mut props = vk::ExternalBufferProperties::default();
        self.inst
            .get_physical_device_external_buffer_properties(self.physical, &desc, &mut props);
        let flags = props.external_memory_properties.external_memory_features;
        assert!(
            flags.contains(vk::ExternalMemoryFeatureFlags::EXPORTABLE)
                && !flags.contains(vk::ExternalMemoryFeatureFlags::DEDICATED_ONLY),
            "Vulkan device cannot share OIDN input planes on this driver"
        );
        let mut external = vk::ExternalMemoryBufferCreateInfo::default().handle_types(ty);
        let spec = vk::BufferCreateInfo::default()
            .size(size)
            .usage(usage)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .push_next(&mut external);
        let h = self.d.create_buffer(&spec, None).unwrap();
        let req = self.d.get_buffer_memory_requirements(h);
        let (mt, _) = memory_types(
            &self.m.memory_types[..self.m.memory_type_count as usize],
            req.memory_type_bits,
            M::DEVICE_LOCAL,
            false,
        );
        let mut export = vk::ExportMemoryAllocateInfo::default().handle_types(ty);
        let mut addr =
            vk::MemoryAllocateFlagsInfo::default().flags(vk::MemoryAllocateFlags::DEVICE_ADDRESS);
        let info = vk::MemoryAllocateInfo::default()
            .allocation_size(req.size)
            .memory_type_index(mt)
            .push_next(&mut export)
            .push_next(&mut addr);
        let mem = self.d.allocate_memory(&info, None).unwrap();
        if let Some(p) = self.profile() {
            p.allocation(&self.m, mem, mt, "denoise", req.size);
        }
        self.d.bind_buffer_memory(h, mem, 0).unwrap();
        let addr = self
            .d
            .get_buffer_device_address(&vk::BufferDeviceAddressInfo::default().buffer(h));
        let buf = Buf {
            h,
            addr,
            mem,
            len: size,
        };
        self.bufs.push(buf);
        let extension = ash::khr::external_memory_win32::Device::new(&self.inst, &self.d);
        let handle = extension
            .get_memory_win32_handle(
                &vk::MemoryGetWin32HandleInfoKHR::default()
                    .memory(mem)
                    .handle_type(ty),
            )
            .unwrap();
        (buf, handle, req.size as usize)
    }
    pub unsafe fn download<T>(&self, src: Buf, read: impl FnOnce(&[u8]) -> T) -> T {
        self.download_prefix(src, src.len, read)
    }
    pub unsafe fn download_prefix<T>(
        &self,
        src: Buf,
        len: u64,
        read: impl FnOnce(&[u8]) -> T,
    ) -> T {
        assert!(len > 0 && len <= src.len);
        let b = self.alloc(len, B::TRANSFER_DST, true);
        self.submit("readback", |c| {
            self.d
                .cmd_copy_buffer(c, src.h, b.h, &[vk::BufferCopy::default().size(b.len)])
        });
        let ptr = self
            .d
            .map_memory(b.mem, 0, b.len, vk::MemoryMapFlags::empty())
            .unwrap();
        let result = read(std::slice::from_raw_parts(ptr.cast(), b.len as usize));
        self.d.unmap_memory(b.mem);
        self.destroy(b);
        result
    }
    pub unsafe fn update_at(&self, target: Buf, offset: u64, data: &[u8]) {
        assert!(
            !data.is_empty() && offset <= target.len && data.len() as u64 <= target.len - offset
        );
        let b = self.stage(data);
        self.submit("buffer_update", |c| {
            self.d.cmd_copy_buffer(
                c,
                b.h,
                target.h,
                &[vk::BufferCopy::default().dst_offset(offset).size(b.len)],
            )
        });
        self.destroy(b);
    }
    /// Copy disjoint, four-byte aligned spans at a frame boundary. One upload and
    /// fence per batch instead of staging each attribute of each node separately.
    pub unsafe fn update_spans(&self, mut spans: &[(Buf, u64, &[u8])]) {
        while !spans.is_empty() {
            let mut size = 0usize;
            let mut count = 0;
            for &(dst, offset, data) in spans {
                if count > 0 && size.saturating_add(data.len()) > 16 << 20 {
                    break;
                }
                assert!(!data.is_empty() && data.len() % 4 == 0 && offset % 4 == 0);
                assert!(offset <= dst.len && data.len() as u64 <= dst.len - offset);
                size += data.len();
                count += 1;
            }
            let (batch, rest) = spans.split_at(count);
            let b = self.alloc(size as u64, B::TRANSFER_SRC, true);
            let ptr = self
                .d
                .map_memory(b.mem, 0, b.len, vk::MemoryMapFlags::empty())
                .unwrap();
            let mut cursor = ptr.cast::<u8>();
            for &(_, _, data) in batch {
                ptr::copy_nonoverlapping(data.as_ptr(), cursor, data.len());
                cursor = cursor.add(data.len());
            }
            self.d.unmap_memory(b.mem);
            self.submit("geometry_upload", |c| {
                let mut src = 0;
                for &(dst, offset, data) in batch {
                    let len = data.len() as u64;
                    let region = vk::BufferCopy::default()
                        .src_offset(src)
                        .dst_offset(offset)
                        .size(len);
                    self.d.cmd_copy_buffer(c, b.h, dst.h, &[region]);
                    src += len;
                }
            });
            self.destroy(b);
            spans = rest;
        }
    }
    pub unsafe fn update_sky(&self, pic: Pic, data: &[[f32; 4]]) {
        assert_eq!(data.len(), (pic.w * pic.ht) as usize);
        let b = self.stage(bytes(data));
        self.submit("texture_upload", |c| {
            self.d.cmd_copy_buffer_to_image(
                c,
                b.h,
                pic.h,
                L::GENERAL,
                &[Self::region(pic.w, pic.ht)],
            )
        });
        self.destroy(b);
    }
    // A trace owns only its two render targets and shader binding table.
    pub fn frame_mark(&self) -> (usize, usize) {
        (self.imgs.len(), self.bufs.len())
    }
    unsafe fn remove_image(&mut self, index: usize) {
        let (im, mem) = self.imgs.swap_remove(index);
        self.d.destroy_image_view(im.view, None);
        self.d.destroy_image(im.h, None);
        self.d.free_memory(mem, None);
        if let Some(p) = self.profile() {
            p.free(mem);
        }
    }
    pub unsafe fn end_frame(&mut self, (images, buffers): (usize, usize)) {
        while self.imgs.len() > images {
            self.remove_image(self.imgs.len() - 1);
        }
        while self.bufs.len() > buffers {
            let b = self.bufs.pop().unwrap();
            self.destroy(b);
        }
    }
    /// Keep attributes independently editable while sharing a staging submission.
    pub unsafe fn upload_mesh(&mut self, data: [&[u8]; 5], usage: B) -> [Buf; 5] {
        let buffers =
            data.map(|bytes| self.alloc(bytes.len() as u64, usage | B::TRANSFER_DST, false));
        let spans: [_; 5] = std::array::from_fn(|i| (buffers[i], 0, data[i]));
        self.update_spans(&spans);
        self.bufs.extend(buffers);
        buffers
    }
    pub unsafe fn upload<T: Pod>(&mut self, data: &[T], usage: B) -> Buf {
        let b = self.stage(bytemuck::cast_slice(data));
        let out = self.alloc(b.len, usage | B::TRANSFER_DST, false);
        self.submit(
            if usage.contains(B::ACCELERATION_STRUCTURE_BUILD_INPUT_READ_ONLY_KHR) {
                "geometry_upload"
            } else {
                "scene_upload"
            },
            |c| {
                self.d
                    .cmd_copy_buffer(c, b.h, out.h, &[vk::BufferCopy::default().size(b.len)])
            },
        );
        self.destroy(b);
        self.bufs.push(out);
        out
    }
    unsafe fn allocate_pic(
        &mut self,
        w: u32,
        ht: u32,
        sampled: bool,
        fmt: vk::Format,
        components: vk::ComponentMapping,
    ) -> (Pic, vk::ImageSubresourceRange) {
        use vk::ImageUsageFlags as U;
        let usage = if sampled {
            U::SAMPLED | U::TRANSFER_DST
        } else {
            U::STORAGE | U::TRANSFER_SRC
        };
        let size = vk::Extent3D {
            width: w,
            height: ht,
            depth: 1,
        };
        let h = self
            .d
            .create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(fmt)
                    .extent(size)
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .usage(usage),
                None,
            )
            .unwrap();
        let mem = self.mem(
            self.d.get_image_memory_requirements(h),
            M::DEVICE_LOCAL,
            false,
            false,
            if sampled { "texture" } else { "render_target" },
        );
        self.d.bind_image_memory(h, mem, 0).unwrap();
        let range = vk::ImageSubresourceRange::default()
            .aspect_mask(vk::ImageAspectFlags::COLOR)
            .layer_count(1)
            .level_count(1);
        let view = self
            .d
            .create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(h)
                    .components(components)
                    .format(fmt)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .subresource_range(range),
                None,
            )
            .unwrap();

        let pic = Pic { h, view, w, ht };
        self.imgs.push((pic, mem));
        (pic, range)
    }

    pub unsafe fn image(&mut self, w: u32, ht: u32, pixels: Option<&[u8]>, fmt: vk::Format) -> Pic {
        self.image_batch(&[(w, ht, pixels, fmt, vk::ComponentMapping::default())])[0]
    }
    // One submission and queue wait per bounded group. Staging buffers stay alive until submit completes.
    pub unsafe fn image_batch(
        &mut self,
        specs: &[(u32, u32, Option<&[u8]>, vk::Format, vk::ComponentMapping)],
    ) -> Vec<Pic> {
        let mut pics = Vec::with_capacity(specs.len());
        let mut barriers = Vec::with_capacity(specs.len());
        let mut staging = Vec::with_capacity(specs.len());
        for &(w, ht, bytes, fmt, components) in specs {
            let (pic, range) = self.allocate_pic(w, ht, bytes.is_some(), fmt, components);
            pics.push(pic);
            staging.push(bytes.map(|data| self.stage(data)));
            barriers.push(
                vk::ImageMemoryBarrier::default()
                    .image(pic.h)
                    .subresource_range(range)
                    .old_layout(L::UNDEFINED)
                    .new_layout(L::GENERAL)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_access_mask(A::MEMORY_WRITE | A::MEMORY_READ),
            );
        }
        self.submit(
            if staging.iter().any(Option::is_some) {
                "texture_upload"
            } else {
                "target_init"
            },
            |c| {
                self.d.cmd_pipeline_barrier(
                    c,
                    S::TOP_OF_PIPE,
                    S::ALL_COMMANDS,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &barriers,
                );
                for (pic, buf) in pics.iter().zip(&staging) {
                    if let Some(b) = buf {
                        self.d.cmd_copy_buffer_to_image(
                            c,
                            b.h,
                            pic.h,
                            L::GENERAL,
                            &[Self::region(pic.w, pic.ht)],
                        );
                    }
                }
            },
        );
        for b in staging.into_iter().flatten() {
            self.destroy(b);
        }
        pics
    }
    pub(crate) fn region(w: u32, h: u32) -> vk::BufferImageCopy {
        vk::BufferImageCopy::default()
            .image_subresource(
                vk::ImageSubresourceLayers::default()
                    .aspect_mask(vk::ImageAspectFlags::COLOR)
                    .layer_count(1),
            )
            .image_extent(vk::Extent3D {
                width: w,
                height: h,
                depth: 1,
            })
    }
    // Bound host staging to 16 MiB (or one very wide row). Copy exact f32 lanes,
    // omitting alpha and unused depth channels before allocating the next band.
    // Specialize the per-pixel projection so the optimizer can vectorize large reads
    // independently of whether Vulkan submission and profiling code gets inlined.
    pub unsafe fn read<T>(
        &self,
        p: Pic,
        mut result: Vec<T>,
        mut select: impl FnMut([f32; 4]) -> T,
    ) -> Vec<T> {
        let rows = ((1 << 20) / p.w).max(1).min(p.ht);
        result.clear();
        result.reserve_exact(p.w as usize * p.ht as usize);
        // The synchronous queue completes each copy before the next layer.
        // Reuse one staging allocation, without retaining a mapping across calls.
        let len = rows as u64 * p.w as u64 * 16;
        let b = match self.readback.take() {
            Some(b) if b.len >= len => b,
            old => {
                if let Some(b) = old {
                    self.destroy(b);
                }
                self.alloc(len, B::TRANSFER_DST, true)
            }
        };
        let ptr = self
            .d
            .map_memory(b.mem, 0, b.len, vk::MemoryMapFlags::empty())
            .unwrap();
        for y in (0..p.ht).step_by(rows as usize) {
            let height = rows.min(p.ht - y);
            let area = Self::region(p.w, height).image_offset(vk::Offset3D {
                x: 0,
                y: y as i32,
                z: 0,
            });
            self.submit("readback", |c| {
                self.d
                    .cmd_copy_image_to_buffer(c, p.h, L::GENERAL, b.h, &[area])
            });
            // submit() waits for the queue and the host memory is coherent.
            let raw = std::slice::from_raw_parts(ptr.cast::<[f32; 4]>(), (p.w * height) as usize);
            result.extend(raw.iter().copied().map(&mut select));
        }
        self.d.unmap_memory(b.mem);
        self.readback.set(Some(b));
        result
    }
    /// One Vulkan build command per group of immutable meshes. All
    /// destinations and scratch slices must be disjoint within the command.
    pub unsafe fn static_blas(
        &mut self,
        geometries: &[(vk::AccelerationStructureGeometryKHR<'static>, u32)],
    ) -> Vec<u64> {
        use vk::AccelerationStructureTypeKHR as Ty;
        let mut properties = vk::PhysicalDeviceAccelerationStructurePropertiesKHR::default();
        self.inst.get_physical_device_properties2(
            self.physical,
            &mut vk::PhysicalDeviceProperties2::default().push_next(&mut properties),
        );
        let align = properties.min_acceleration_structure_scratch_offset_alignment as u64;
        let mut ranges = Vec::new();
        let mut info = Vec::new();
        let mut offsets = Vec::new();
        let (mut storage, mut scratch) = (0u64, 0u64);
        for (geom, count) in geometries {
            let entry = vk::AccelerationStructureBuildGeometryInfoKHR::default()
                .ty(Ty::BOTTOM_LEVEL)
                .flags(vk::BuildAccelerationStructureFlagsKHR::PREFER_FAST_TRACE)
                .mode(vk::BuildAccelerationStructureModeKHR::BUILD)
                .geometries(std::slice::from_ref(geom));
            let mut size = vk::AccelerationStructureBuildSizesInfoKHR::default();
            self.ac.get_acceleration_structure_build_sizes(
                vk::AccelerationStructureBuildTypeKHR::DEVICE,
                &entry,
                &[*count],
                &mut size,
            );
            offsets.push((storage, size.acceleration_structure_size, scratch));
            storage += size.acceleration_structure_size.next_multiple_of(256);
            scratch += size.build_scratch_size.max(1).next_multiple_of(align);
            info.push(entry);
            ranges.push(
                vk::AccelerationStructureBuildRangeInfoKHR::default().primitive_count(*count),
            );
        }
        let backing = self.alloc(storage, B::ACCELERATION_STRUCTURE_STORAGE_KHR, false);
        self.bufs.push(backing);
        let temp = self.alloc(scratch + align, B::STORAGE_BUFFER, false);
        let mut addresses = Vec::new();
        for (entry, (offset, size, work)) in info.iter_mut().zip(offsets) {
            let ac = self
                .ac
                .create_acceleration_structure(
                    &vk::AccelerationStructureCreateInfoKHR::default()
                        .buffer(backing.h)
                        .offset(offset)
                        .size(size)
                        .ty(Ty::BOTTOM_LEVEL),
                    None,
                )
                .unwrap();
            self.acc.push(ac);
            entry.dst_acceleration_structure = ac;
            entry.scratch_data = vk::DeviceOrHostAddressKHR {
                device_address: temp.addr.next_multiple_of(align) + work,
            };
            addresses.push(
                self.ac.get_acceleration_structure_device_address(
                    &vk::AccelerationStructureDeviceAddressInfoKHR::default()
                        .acceleration_structure(ac),
                ),
            );
        }
        let ranges: Vec<_> = ranges.iter().map(std::slice::from_ref).collect();
        self.submit("blas_build", |c| {
            self.ac.cmd_build_acceleration_structures(c, &info, &ranges)
        });
        self.destroy(temp);
        addresses
    }

    pub unsafe fn build(
        &mut self,
        geom: vk::AccelerationStructureGeometryKHR,
        count: u32,
        top: bool,
        existing: Option<vk::AccelerationStructureKHR>,
    ) -> (vk::AccelerationStructureKHR, u64) {
        use vk::AccelerationStructureTypeKHR as Ty;
        let ty = if top { Ty::TOP_LEVEL } else { Ty::BOTTOM_LEVEL };
        let gg = [geom];
        let mut flags = vk::BuildAccelerationStructureFlagsKHR::PREFER_FAST_TRACE;
        if self.refit {
            flags |= vk::BuildAccelerationStructureFlagsKHR::ALLOW_UPDATE;
        }
        let mut info = vk::AccelerationStructureBuildGeometryInfoKHR::default()
            .ty(ty)
            .flags(flags)
            .mode(vk::BuildAccelerationStructureModeKHR::BUILD)
            .geometries(&gg);
        let mut sz = vk::AccelerationStructureBuildSizesInfoKHR::default();
        self.ac.get_acceleration_structure_build_sizes(
            vk::AccelerationStructureBuildTypeKHR::DEVICE,
            &info,
            &[count],
            &mut sz,
        );
        // Rebuild only with the exact same format, counts and allocation as the initial BUILD.
        let ac = existing.unwrap_or_else(|| {
            let backing = self.alloc(
                sz.acceleration_structure_size,
                B::ACCELERATION_STRUCTURE_STORAGE_KHR,
                false,
            );
            self.bufs.push(backing);
            let ac = self
                .ac
                .create_acceleration_structure(
                    &vk::AccelerationStructureCreateInfoKHR::default()
                        .buffer(backing.h)
                        .size(backing.len)
                        .ty(ty),
                    None,
                )
                .unwrap();
            self.acc.push(ac);
            ac
        });
        // Only edit sessions with fixed counts, index buffers and geometry types can opt in.
        let scratch_size = if let Some(src) = existing.filter(|_| self.refit) {
            info = info
                .mode(vk::BuildAccelerationStructureModeKHR::UPDATE)
                .src_acceleration_structure(src);
            sz.update_scratch_size
        } else {
            sz.build_scratch_size
        };
        let scratch = self.alloc(scratch_size + 1024, B::STORAGE_BUFFER, false);
        info = info
            .dst_acceleration_structure(ac)
            .scratch_data(vk::DeviceOrHostAddressKHR {
                device_address: (scratch.addr + 1023) & !1023,
            });
        self.submit(
            match (top, existing.is_some() && self.refit) {
                (true, true) => "tlas_refit",
                (true, false) => "tlas_build",
                (false, true) => "blas_refit",
                (false, false) => "blas_build",
            },
            |c| {
                self.ac.cmd_build_acceleration_structures(
                    c,
                    &[info],
                    &[&[vk::AccelerationStructureBuildRangeInfoKHR::default()
                        .primitive_count(count)]],
                )
            },
        );
        self.destroy(scratch);
        (
            ac,
            self.ac.get_acceleration_structure_device_address(
                &vk::AccelerationStructureDeviceAddressInfoKHR::default()
                    .acceleration_structure(ac),
            ),
        )
    }
}
impl Gpu {
    // No scene-owned handle may survive a project switch.
    pub unsafe fn reset_project(&mut self) {
        let _ = self.d.device_wait_idle();
        if let Some(bridge) = self.bridge.take() {
            bridge.destroy(&self.d);
        }
        if let Some(cache) = self.deform.take() {
            cache.destroy(&self.d);
        }
        if let Some(cache) = self.trace.take() {
            cache.destroy(&self.d);
        }
        for x in self.acc.drain(..).rev() {
            self.ac.destroy_acceleration_structure(x, None)
        }
        if let Some(b) = self.readback.take() {
            self.destroy(b);
        }
        self.end_frame((0, 0));
    }
}
impl Drop for Gpu {
    fn drop(&mut self) {
        unsafe {
            self.reset_project();
            self.programs.destroy(&self.d);
            if let Some(p) = self.profile() {
                p.destroy(&self.d);
            }
            self.d.destroy_command_pool(self.pool, None);
            self.d.destroy_device(None);
            self.inst.destroy_instance(None);
        }
    }
}
