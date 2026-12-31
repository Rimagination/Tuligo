use super::gpu::*;
#[path = "integrations/sobol.rs"]
mod sobol;
use ash::vk::{
    self, BufferUsageFlags as B, DescriptorType as Ty, PipelineBindPoint as BP,
    ShaderStageFlags as Sh,
};
use std::{ffi::CStr, io::Cursor};
pub struct Input {
    pub analytic: bool,
    pub tlas: vk::AccelerationStructureKHR,
    pub frame: Buf,
    pub data: Buf,
    pub maps: Vec<Pic>,
}
const FMT: vk::Format = vk::Format::R32G32B32A32_SFLOAT;
fn radical(mut n: u32, b: u32) -> f32 {
    let mut s = 0.;
    let mut f = 1.;
    while n > 0 {
        f /= b as f32;
        s += (n % b) as f32 * f;
        n /= b;
    }
    s - 0.5
}
const GROUP: u32 = 4;
const BATCH_WORDS: usize = 6 + 2 * GROUP as usize;
const PC_WORDS: usize = BATCH_WORDS + 3;

// Adaptive alpha is either the negative stop count or the running variance.
fn record_sample(histogram: &mut [u32], alpha: f32) {
    let n = if alpha < 0. {
        -alpha as usize
    } else {
        histogram.len() - 1
    };
    histogram[n] += 1;
}
fn summarize(
    histogram: &[u32],
    pixels: u64,
    minimum: u32,
    max: u32,
    error: f32,
) -> serde_json::Value {
    let mut bins = std::collections::BTreeMap::new();
    let mut samples = 0u64;
    for (i, &v) in histogram.iter().enumerate() {
        if v == 0 {
            continue;
        }
        let n = i as u32;
        assert!((minimum..=max).contains(&n) && (n == max || n % GROUP == 0));
        samples += u64::from(n) * u64::from(v);
        bins.insert(n, v as u64);
    }
    assert_eq!(pixels, bins.values().sum::<u64>());
    serde_json::json!({"min_spp":minimum,"max_spp":max,"relative_error":error,
        "samples":samples,"pixels":pixels,"mean_spp":samples as f64 / pixels as f64,
        "at_cap":bins.get(&max).copied().unwrap_or(0),"histogram":bins})
}

#[test]
fn counts_include_the_partial_last_group() {
    let mut histogram = [0; 42];
    for alpha in [-32., -32., -36., 0.25] {
        record_sample(&mut histogram, alpha);
    }
    let s = summarize(&histogram, 4, 32, 41, 0.03);
    assert_eq!(s["samples"], 141);
    assert_eq!(s["at_cap"], 1);
    assert_eq!(s["histogram"]["32"], 2);
}

// The legacy prefix is unchanged. The first jitter occupies words 6..8.
// For grouped raygen the old padding word carries the active sample count.
fn constants(first: u32, ch: u32, count: u32, grouped: bool) -> [u32; PC_WORDS] {
    let mut pc = [0u32; PC_WORDS];
    pc[..4].copy_from_slice(&[first, ch, 1, 1f32.to_bits()]);
    if grouped {
        pc[5] = count;
    }
    if ch == 0 {
        for k in 0..count {
            let sample = first + k + 1;
            let j = 6 + 2 * k as usize;
            pc[j] = radical(sample, 2).to_bits();
            pc[j + 1] = radical(sample, 3).to_bits();
        }
    }
    pc
}

#[test]
fn exact_sample_indices_and_partial_groups() {
    for spp in [1, 2, 3, 4, 5, 7, 8, 17, 96, 239, 240, 241] {
        let mut seen = 0;
        for first in (0..spp).step_by(GROUP as usize) {
            let pc = constants(first, 0, GROUP.min(spp - first), true);
            for k in 0..pc[5] {
                let j = 6 + 2 * k as usize;
                assert_eq!(pc[0] + k, seen);
                assert_eq!(&pc[j..j + 2], &constants(seen, 0, 1, false)[6..8]);
                seen += 1;
            }
        }
        assert_eq!(seen, spp);
    }
    for ch in [1, 2, 99] {
        let guide = constants(0, ch, 1, true);
        assert_eq!(guide[5], 1);
        assert_eq!(&guide[6..], &[0; PC_WORDS - 6]);
    }
}

// Device-local LRU. Only prepare() changes the order and it runs with no
// live trace, so the active program is always last. No scene handles here.
// Descriptor layouts have identical definitions for equal image capacities.
const MAX_PROGRAMS: usize = 8;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Key {
    mode: (bool, bool, bool),
    skin: bool,
    words: usize,
    images: u32,
}
fn capacity(n: u32, batch: bool) -> u32 {
    if batch {
        n.max(64)
    } else {
        n
    }
}
#[test]
fn compatible_programs_require_matching_shaders_and_layouts() {
    let key = Key {
        mode: (true, false, false),
        skin: false,
        words: BATCH_WORDS,
        images: capacity(17, true),
    };
    assert_eq!(key.images, capacity(35, true));
    assert_eq!(capacity(17, false), 17);
    assert_ne!(
        key,
        Key {
            images: capacity(65, true),
            ..key
        }
    );
    assert_ne!(
        key,
        Key {
            mode: (true, true, false),
            ..key
        }
    );
    assert_ne!(key, Key { skin: true, ..key });
    assert_ne!(
        key,
        Key {
            words: BATCH_WORDS + 1,
            ..key
        }
    );
}
#[derive(Default)]
pub struct Programs(std::collections::VecDeque<Program>);
impl Programs {
    pub unsafe fn destroy(&mut self, d: &ash::Device) {
        for p in self.0.drain(..) {
            p.destroy(d)
        }
    }
}
struct Program {
    key: Key,
    rpl: vk::PipelineLayout,
    cp: vk::PipelineLayout,
    pipe: vk::Pipeline,
    compute: Option<vk::Pipeline>,
    records: Vec<u8>,
}
impl Program {
    unsafe fn destroy(self, d: &ash::Device) {
        d.destroy_pipeline(self.pipe, None);
        if let Some(comp) = self.compute {
            d.destroy_pipeline(comp, None);
        }
        for p in [self.cp, self.rpl] {
            d.destroy_pipeline_layout(p, None)
        }
    }
}
unsafe fn compile(g: &Gpu, layouts: &[vk::DescriptorSetLayout; 5], st: Sh, key: Key) -> Program {
    let Key {
        mode: (grouped, adaptive, tracked),
        skin,
        words,
        ..
    } = key;
    let d = &g.d;
    let pl = |ll: &[vk::DescriptorSetLayout], st, size| {
        d.create_pipeline_layout(
            &vk::PipelineLayoutCreateInfo::default()
                .set_layouts(ll)
                .push_constant_ranges(&[vk::PushConstantRange::default()
                    .stage_flags(st)
                    .size(size)]),
            None,
        )
        .unwrap()
    };
    let rt_st = st & !Sh::COMPUTE;
    let rpl = pl(&layouts[..4], rt_st, (words * 4) as u32);
    let cp = pl(
        &[layouts[0], layouts[1], layouts[2], layouts[4]],
        Sh::COMPUTE,
        16,
    );
    let stage = |file: &str, n: &'static CStr, k| {
        let b = crate::settings::shader(file);
        let bytes = ash::util::read_spv(&mut Cursor::new(&b)).unwrap();
        let m = d
            .create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&bytes), None)
            .unwrap();
        vk::PipelineShaderStageCreateInfo::default()
            .module(m)
            .name(n)
            .stage(k)
    };
    let stages = [
        stage(
            if skin && adaptive {
                "raygen_adaptive_skin"
            } else if skin && grouped {
                "raygen_batch_skin"
            } else if skin {
                "raygen_skin"
            } else if tracked && adaptive {
                "raygen_adaptive_tracked"
            } else if tracked {
                "raygen_batch_tracked"
            } else if adaptive {
                "raygen_adaptive"
            } else if grouped {
                "raygen_batch"
            } else {
                "raygen"
            },
            c"main_ray_gen",
            Sh::RAYGEN_KHR,
        ),
        stage("miss_sky", c"sky_miss", Sh::MISS_KHR),
        stage("miss_shadow", c"shadow_miss", Sh::MISS_KHR),
        stage("closest_hit", c"main_closest_hit", Sh::CLOSEST_HIT_KHR),
        stage("any_hit", c"trans_any", Sh::ANY_HIT_KHR),
        stage("depth", c"depth_guide", Sh::RAYGEN_KHR),
    ];
    let ign = vk::SHADER_UNUSED_KHR;
    let blank = vk::RayTracingShaderGroupCreateInfoKHR::default()
        .general_shader(ign)
        .any_hit_shader(ign)
        .closest_hit_shader(ign)
        .intersection_shader(ign);
    let general = |i| {
        blank
            .ty(vk::RayTracingShaderGroupTypeKHR::GENERAL)
            .general_shader(i)
    };
    let groups = [
        general(0),
        general(1),
        general(2),
        blank
            .ty(vk::RayTracingShaderGroupTypeKHR::TRIANGLES_HIT_GROUP)
            .closest_hit_shader(3)
            .any_hit_shader(4),
        general(5),
    ];
    let null = vk::PipelineCache::null();
    let pipe = g
        .ray
        .create_ray_tracing_pipelines(
            vk::DeferredOperationKHR::null(),
            null,
            &[vk::RayTracingPipelineCreateInfoKHR::default()
                .stages(&stages)
                .groups(&groups)
                .max_pipeline_ray_recursion_depth(1)
                .layout(rpl)],
            None,
        )
        .expect("offline pipeline")[0];
    let compute = if grouped {
        None
    } else {
        let cs = stage("accum", c"main", Sh::COMPUTE);
        let comp = d
            .create_compute_pipelines(
                null,
                &[vk::ComputePipelineCreateInfo::default()
                    .stage(cs)
                    .layout(cp)],
                None,
            )
            .unwrap()[0];
        Some((cs, comp))
    };
    let hs = g.rt_info.shader_group_handle_size as usize;
    let stride = g.rt_info.shader_group_base_alignment as usize;
    let handles = g
        .ray
        .get_ray_tracing_shader_group_handles(pipe, 0, 5, hs * 5)
        .unwrap();
    let mut records = vec![0u8; 5 * stride];
    for i in 0..5 {
        records[i * stride..i * stride + hs].copy_from_slice(&handles[i * hs..(i + 1) * hs]);
    }

    for s in &stages {
        g.d.destroy_shader_module(s.module, None)
    }
    let compute = compute.map(|(cs, comp)| {
        g.d.destroy_shader_module(cs.module, None);
        comp
    });
    Program {
        key,
        rpl,
        cp,
        pipe,
        compute,
        records,
    }
}

// Lifetime is bounded by one GPU and its immutable input scene. The scene
// updates buffers and acceleration structures in place between dispatches.
pub struct Pipeline {
    hit: bool,
    mark: (usize, usize),
    mode: (bool, bool, bool),
    layouts: [vk::DescriptorSetLayout; 5],
    pool: vk::DescriptorPool,
    sets: Vec<vk::DescriptorSet>,
    sampler: vk::Sampler,
    clamp: vk::Sampler,
    table: Buf,
    out: Pic,
    accum: Pic,
    paths: Option<Buf>,
}
impl Pipeline {
    pub unsafe fn destroy(&self, d: &ash::Device) {
        d.destroy_descriptor_pool(self.pool, None);
        for &l in &self.layouts {
            d.destroy_descriptor_set_layout(l, None)
        }
        d.destroy_sampler(self.sampler, None);
        d.destroy_sampler(self.clamp, None);
    }
}
unsafe fn prepare(
    g: &mut Gpu,
    w: u32,
    h: u32,
    x: &Input,
    mode: (bool, bool, bool),
    words: usize,
) -> Pipeline {
    let mark = g.frame_mark();
    let (grouped, _, tracked) = mode;
    let skin = crate::settings::look()["subsurface"]
        .as_object()
        .is_some_and(|m| !m.is_empty());
    let out = g.image(w, h, None, FMT);
    let accum = if grouped && !tracked {
        out
    } else {
        g.image(w, h, None, FMT)
    };
    let paths = tracked.then(|| g.storage(u64::from(w) * u64::from(h) * 4));
    let d = &g.d;
    let st = Sh::RAYGEN_KHR | Sh::CLOSEST_HIT_KHR | Sh::MISS_KHR | Sh::ANY_HIT_KHR | Sh::COMPUTE;
    let layout = |v: &[(Ty, u32)]| {
        let list: Vec<_> = v
            .iter()
            .enumerate()
            .map(|(i, &(ty, n))| {
                vk::DescriptorSetLayoutBinding::default()
                    .binding(i as u32)
                    .descriptor_type(ty)
                    .descriptor_count(n)
                    .stage_flags(st)
            })
            .collect();
        d.create_descriptor_set_layout(
            &vk::DescriptorSetLayoutCreateInfo::default().bindings(&list),
            None,
        )
        .unwrap()
    };
    let images = capacity(x.maps.len() as u32, crate::settings::multiple());
    let layouts = [
        layout(&[(Ty::SAMPLER, 25)]),
        layout(&[(Ty::SAMPLED_IMAGE, images)]),
        layout(&[(Ty::UNIFORM_BUFFER, 1), (Ty::UNIFORM_BUFFER, 1)]),
        layout(&[
            (Ty::ACCELERATION_STRUCTURE_KHR, 1),
            (Ty::STORAGE_IMAGE, 1),
            (Ty::STORAGE_BUFFER, 1),
        ]),
        layout(&[(Ty::STORAGE_IMAGE, 1), (Ty::STORAGE_IMAGE, 1)]),
    ];
    let sizes = [
        (Ty::SAMPLER, 25),
        (Ty::SAMPLED_IMAGE, images),
        (Ty::UNIFORM_BUFFER, 2),
        (Ty::STORAGE_IMAGE, 3),
        (Ty::STORAGE_BUFFER, 1),
        (Ty::ACCELERATION_STRUCTURE_KHR, 1),
    ]
    .map(|(ty, descriptor_count)| vk::DescriptorPoolSize {
        ty,
        descriptor_count,
    });
    let pool = d
        .create_descriptor_pool(
            &vk::DescriptorPoolCreateInfo::default()
                .pool_sizes(&sizes)
                .max_sets(5),
            None,
        )
        .unwrap();
    let sets = d
        .allocate_descriptor_sets(
            &vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(pool)
                .set_layouts(&layouts),
        )
        .unwrap();
    let sampler = d
        .create_sampler(
            &vk::SamplerCreateInfo::default()
                .min_filter(vk::Filter::LINEAR)
                .mag_filter(vk::Filter::LINEAR)
                .address_mode_u(vk::SamplerAddressMode::REPEAT)
                .address_mode_v(vk::SamplerAddressMode::REPEAT),
            None,
        )
        .unwrap();
    let clamp = d
        .create_sampler(
            &vk::SamplerCreateInfo::default()
                .min_filter(vk::Filter::LINEAR)
                .mag_filter(vk::Filter::LINEAR)
                .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE),
            None,
        )
        .unwrap();
    let mut samplers = [vk::DescriptorImageInfo::default().sampler(sampler); 25];
    samplers[24].sampler = clamp;
    let mut imgs: Vec<_> = x
        .maps
        .iter()
        .map(|p| {
            vk::DescriptorImageInfo::default()
                .image_view(p.view)
                .image_layout(vk::ImageLayout::GENERAL)
        })
        .collect();
    // Never bind a previous scene's image, including unused array entries.
    imgs.resize(images as usize, imgs[0]);
    let idata = |p: Pic| {
        vk::DescriptorImageInfo::default()
            .image_layout(vk::ImageLayout::GENERAL)
            .image_view(p.view)
    };
    let mut acc = vk::WriteDescriptorSetAccelerationStructureKHR::default();
    let top = [x.tlas];
    acc = acc.acceleration_structures(&top);
    let info = |b: Buf| {
        vk::DescriptorBufferInfo::default()
            .buffer(b.h)
            .range(vk::WHOLE_SIZE)
    };
    let write = |set, binding, ty| {
        vk::WriteDescriptorSet::default()
            .dst_set(sets[set as usize])
            .dst_binding(binding)
            .descriptor_type(ty)
    };
    d.update_descriptor_sets(
        &[
            write(0, 0, Ty::SAMPLER).image_info(&samplers),
            write(1, 0, Ty::SAMPLED_IMAGE).image_info(&imgs),
            write(2, 0, Ty::UNIFORM_BUFFER).buffer_info(&[info(x.frame)]),
            write(2, 1, Ty::UNIFORM_BUFFER).buffer_info(&[info(x.data)]),
            write(3, 0, Ty::ACCELERATION_STRUCTURE_KHR)
                .descriptor_count(1)
                .push_next(&mut acc),
            write(3, 1, Ty::STORAGE_IMAGE).image_info(&[idata(out)]),
            write(4, 0, Ty::STORAGE_IMAGE).image_info(&[idata(out)]),
            write(4, 1, Ty::STORAGE_IMAGE).image_info(&[idata(accum)]),
        ],
        &[],
    );
    if let Some(p) = paths {
        d.update_descriptor_sets(
            &[write(3, 2, Ty::STORAGE_BUFFER).buffer_info(&[info(p)])],
            &[],
        );
    }
    let key = Key {
        mode,
        skin,
        words,
        images,
    };
    let index = g.programs.0.iter().position(|p| p.key == key);
    let program = if let Some(i) = index {
        g.programs.0.remove(i).unwrap()
    } else {
        if g.programs.0.len() == MAX_PROGRAMS {
            g.programs.0.pop_front().unwrap().destroy(d);
        }
        compile(g, &layouts, st, key)
    };
    let table = g.upload(&program.records, B::SHADER_BINDING_TABLE_KHR);
    assert_eq!(table.addr % g.rt_info.shader_group_base_alignment as u64, 0);
    g.programs.0.push_back(program);
    Pipeline {
        mark,
        mode,
        layouts,
        pool,
        sets,
        sampler,
        clamp,
        hit: index.is_some(),
        table,
        out,
        accum,
        paths,
    }
}

pub unsafe fn render(
    g: &mut Gpu,
    w: u32,
    h: u32,
    spp: u32,
    x: &Input,
    policy: &serde_json::Value,
    scrambled: bool,
    raw: bool,
    changed: Option<u32>,
    buffers: crate::film::Layers,
    metrics: &mut serde_json::Value,
) -> (
    crate::film::Layers,
    serde_json::Value,
    Option<Vec<glam::Vec3>>,
) {
    let grouped = std::env::var_os("AEC_TRACE_REFERENCE").is_none();
    let skin = crate::settings::look()["subsurface"]
        .as_object()
        .is_some_and(|m| !m.is_empty());
    // A walk can intersect an instance absent from the opaque hit history.
    let tracked = grouped && changed.is_some() && !skin;
    if skin {
        metrics["subsurface_walk"] = true.into();
    }
    let adaptive = !policy.is_null();
    let (minimum, error) = if adaptive {
        assert!(grouped, "Adaptive sampling requires grouped tracing");
        let n = u32::try_from(policy["min_spp"].as_u64().unwrap()).unwrap();
        let e = policy["relative_error"].as_f64().unwrap() as f32;
        assert!((16..=spp).contains(&n) && e > 0. && e <= 1.);
        (n, e)
    } else {
        (spp, 0.)
    };
    let core_words = if adaptive {
        BATCH_WORDS + 2
    } else if grouped {
        BATCH_WORDS
    } else {
        8
    };
    let words = core_words + usize::from(tracked);
    let mode = (grouped, adaptive, tracked);
    if g.trace.as_ref().is_some_and(|p| p.mode != mode) {
        let old = g.trace.take().unwrap();
        old.destroy(&g.d);
        g.end_frame(old.mark);
    }
    let reused = g.trace.is_some();
    if !reused {
        g.trace = Some(prepare(g, w, h, x, mode, words));
    }
    let cache = g.trace.as_ref().unwrap();
    let program = g.programs.0.back().unwrap();
    if !reused {
        metrics["program_cache_hit"] = cache.hit.into();
        metrics["image_capacity"] = program.key.images.into();
    }
    let (out, accum, table, rpl, cp, pipe, compute) = (
        cache.out,
        cache.accum,
        cache.table,
        program.rpl,
        program.cp,
        program.pipe,
        program.compute,
    );
    let sets = &cache.sets;
    let dirty = if reused && tracked {
        changed.unwrap()
    } else {
        u32::MAX
    };
    let rt_st = Sh::RAYGEN_KHR | Sh::CLOSEST_HIT_KHR | Sh::MISS_KHR | Sh::ANY_HIT_KHR;
    let stride = g.rt_info.shader_group_base_alignment as usize;
    metrics["pipeline_reused"] = reused.into();
    metrics["tracking"] = tracked.into();
    let bind_output = |image: Pic| {
        if tracked {
            let images = [vk::DescriptorImageInfo::default()
                .image_layout(vk::ImageLayout::GENERAL)
                .image_view(image.view)];
            g.d.update_descriptor_sets(
                &[vk::WriteDescriptorSet::default()
                    .dst_set(sets[3])
                    .dst_binding(1)
                    .descriptor_type(Ty::STORAGE_IMAGE)
                    .image_info(&images)],
                &[],
            );
        }
    };
    let region = |n: usize, k: usize| vk::StridedDeviceAddressRegionKHR {
        device_address: table.addr + (n * stride) as u64,
        size: (stride * k) as _,
        stride: stride as _,
    };
    let d = &g.d;
    let sample = |c, i: u32, ch: u32, count: u32| {
        d.cmd_bind_pipeline(c, BP::RAY_TRACING_KHR, pipe);
        d.cmd_bind_descriptor_sets(c, BP::RAY_TRACING_KHR, rpl, 0, &sets[..4], &[]);
        let mut pc = constants(i, ch, count, grouped);
        pc[4] = u32::from(x.analytic);
        // A centre-only guide aliases high-frequency weave and can reintroduce
        // noise in the RT filter. Integrate the guide over the same pixel footprint.
        if g.bridge.is_some() && grouped && matches!(ch, 1 | 2) {
            for k in 0..count {
                let slot = i + k;
                let offset = 6 + 2 * k as usize;
                let uv = [slot % 4, slot / 4].map(|v| ((v as f32 + 0.5) * 0.25 - 0.5).to_bits());
                pc[offset..offset + 2].copy_from_slice(&uv);
            }
        }
        if scrambled && ch == 0 {
            for k in 0..count {
                let off = 6 + 2 * k as usize;
                pc[off..off + 2].copy_from_slice(&sobol::pixel(i + k).map(f32::to_bits));
            }
        }
        pc[BATCH_WORDS] = minimum;
        pc[BATCH_WORDS + 1] = error.to_bits();
        if tracked {
            pc[core_words] = dirty;
        }
        d.cmd_push_constants(c, rpl, rt_st, 0, bytes(&pc[..words]));
        g.ray.cmd_trace_rays(
            c,
            &region(if ch == 99 { 4 } else { 0 }, 1),
            &region(1, 2),
            &region(3, 1),
            &vk::StridedDeviceAddressRegionKHR::default(),
            w,
            h,
            1,
        );
        if let Some(comp) = compute.filter(|_| ch == 0) {
            g.pass_boundary(c, "accumulation");
            g.bar(c);
            d.cmd_bind_pipeline(c, BP::COMPUTE, comp);
            d.cmd_bind_descriptor_sets(c, BP::COMPUTE, cp, 3, &[sets[4]], &[]);
            d.cmd_push_constants(c, cp, Sh::COMPUTE, 0, bytes(&[w, h, i, 0]));
            d.cmd_dispatch(c, w.div_ceil(8), h.div_ceil(8), 1);
            g.bar(c);
        }
    };
    let rgb = |p: [f32; 4]| glam::vec3(p[0], p[1], p[2]);
    bind_output(out);
    g.submit("depth", |c| sample(c, 0, 99, 1));
    let depth = g.read(out, buffers.1, |p| p[0]);
    let guide_samples = if g.bridge.is_some() && grouped {
        16u32
    } else {
        1
    };
    let guide = |ch| {
        g.submit(if ch == 1 { "normal" } else { "albedo" }, |c| {
            for first in (0..guide_samples).step_by(GROUP as usize) {
                if first != 0 {
                    g.bar(c);
                }
                sample(c, first, ch, GROUP.min(guide_samples - first));
            }
        })
    };
    guide(1);
    if let Some(bridge) = &g.bridge {
        bridge.copy(g, out, 2);
    }
    let host_guides = g.bridge.is_none()
        || std::env::var_os("GUIDES").is_some()
        || std::env::var_os("TULIGO_EXR").is_some();
    let norm = if host_guides {
        g.read(out, buffers.2, rgb)
    } else {
        Vec::new()
    };
    guide(2);
    if let Some(bridge) = &g.bridge {
        bridge.copy(g, out, 1);
    }
    let albedo = if host_guides {
        g.read(out, buffers.3, rgb)
    } else {
        Vec::new()
    };
    bind_output(accum);
    let start = std::time::Instant::now();
    let step = if grouped { GROUP } else { 1 };
    println!(
        "Trace mode={} max_group={} dispatches={}",
        if adaptive {
            "adaptive"
        } else if grouped {
            "grouped"
        } else {
            "reference"
        },
        step,
        spp.div_ceil(step)
    );
    // A single queue submit for several ordered passes. Preserve accumulation
    // barriers and keep submission length bounded on desktop drivers.
    let batch = if grouped && u64::from(w) * u64::from(h) <= 6_000_000 {
        4 * step
    } else {
        step
    };
    for first in (0..spp).step_by(batch as usize) {
        let completed = (first + batch).min(spp);
        g.submit("ray_trace", |c| {
            for start in (first..completed).step_by(step as usize) {
                if start != first {
                    g.pass_boundary(c, "ray_trace");
                    g.bar(c);
                }
                sample(c, start, 0, step.min(completed - start));
            }
        });
        if first == 0 || completed % 8 == 0 || completed == spp {
            println!(
                "SPP {}/{} {:.3}s",
                completed,
                spp,
                start.elapsed().as_secs_f64()
            );
        }
    }
    let pixels = u64::from(w) * u64::from(h);
    let retraced = if dirty != u32::MAX {
        g.download(cache.paths.unwrap(), |raw| {
            raw.chunks_exact(4).filter(|b| b[3] & 128 != 0).count() as u64
        })
    } else {
        pixels
    };
    metrics["traced_pixels"] = retraced.into();
    metrics["reused_pixels"] = (pixels - retraced).into();
    let mut stats = serde_json::Value::Null;
    if let Some(bridge) = &g.bridge {
        bridge.copy(g, accum, 0);
        let (clean, meta, histogram) = bridge.execute(g, adaptive);
        metrics["denoise"] = meta;
        metrics["denoise"]["guide_spp"] = guide_samples.into();
        let hdr = if raw || host_guides {
            g.read(accum, buffers.0, rgb)
        } else {
            Vec::new()
        };
        if let Some(hist) = histogram {
            stats = summarize(&hist, pixels, minimum, spp, error);
        }
        return ((hdr, depth, norm, albedo), stats, Some(clean));
    }
    let hdr = if adaptive {
        // Fold counts into the histogram while the Vulkan staging band is
        // mapped. Only RGB needs to survive the readback.
        let mut histogram = vec![0; spp as usize + 1];
        let hdr = g.read(accum, buffers.0, |p| {
            record_sample(&mut histogram, p[3]);
            rgb(p)
        });
        stats = summarize(&histogram, pixels, minimum, spp, error);
        hdr
    } else {
        g.read(accum, buffers.0, rgb)
    };
    ((hdr, depth, norm, albedo), stats, None)
}
