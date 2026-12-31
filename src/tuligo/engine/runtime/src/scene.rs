use crate::{gpu::*, model::*, settings::*, trace::Input};
use ash::vk::{self, BufferUsageFlags as B};
use glam::{vec3, Mat4, Vec3};
use rayon::prelude::*;
use std::f32::consts::{PI, TAU};
const NONE: u32 = u32::MAX;
const STORE: B = B::STORAGE_BUFFER;
fn axes() -> Mat4 {
    // Keep submillimetre details clear of the ray offset without changing GLB units.
    let scale = 0.1 * knob("ray_scale", 1.);
    assert!(scale.is_finite() && scale > 0.);
    Mat4::from_cols_array(&[
        scale, 0., 0., 0., 0., 0., -scale, 0., 0., scale, 0., 0., 0., 0., 0., 1.,
    ])
}
fn frame(w: u32, h: u32, camera: &Value) -> [f32; 114] {
    let point = |key: &str| {
        let p = Vec3::from_array(std::array::from_fn(|i| {
            camera[key][i].as_f64().unwrap() as f32
        }));
        axes().transform_point3(p)
    };
    let origin = point("eye_m");
    let aim = point("target_m");
    let sensor = camera["sensor_mm"].as_f64().unwrap() as f32;
    let lens = camera["lens_mm"].as_f64().unwrap() as f32;
    let view = Mat4::look_at_rh(origin, aim, Vec3::Y);
    let roll = camera["roll_deg"].as_f64().unwrap_or(0.).to_radians() as f32;
    let view = if roll == 0. {
        view
    } else {
        Mat4::from_rotation_z(-roll) * view
    };
    let a = w as f32 / h as f32;
    let mut proj = Mat4::perspective_rh(2. * (sensor * 0.5 / lens / a).atan(), a, 0.01, 1000.);
    // Off-axis perspective. Both offsets are fractions of sensor width.
    proj.z_axis.x = 2. * camera["shift_x"].as_f64().unwrap_or(0.) as f32;
    proj.z_axis.y = 2. * a * camera["shift_y"].as_f64().unwrap_or(0.) as f32;
    let mut f = [0.; 114];
    for (i, m) in [proj, view, view.inverse(), proj.inverse(), view, proj]
        .into_iter()
        .enumerate()
    {
        f[16 * i..16 * i + 16].copy_from_slice(&m.to_cols_array())
    }
    f[96..99].copy_from_slice(&origin.to_array());
    f[100..103].copy_from_slice(&(aim - origin).normalize().to_array());
    f[104] = w as f32;
    f[105] = h as f32;
    assert!(f.iter().all(|v| v.is_finite()), "Invalid camera basis");
    f
}
pub unsafe fn update_camera(g: &Gpu, input: &Input, w: u32, h: u32, camera: &Value) {
    g.update(input.frame, bytes(&frame(w, h, camera)));
}
const SKY: (usize, usize) = (2048, 1024);
const LIGHT: [&str; 5] = ["sun_angle", "warmth", "fill", "direct", "cloud_cover"];
use serde_json::Value;
fn sky(art: &Value) -> (Vec<[f32; 4]>, Vec<[u32; 4]>) {
    let (w, h) = SKY;
    let knob = |key: &str, default: f32| art[key].as_f64().map(|v| v as f32).unwrap_or(default);
    let n = w * h;
    let (a, e) = (
        fixed("azimuth_deg").to_radians(),
        fixed("elevation_deg").to_radians(),
    );
    let sun = vec3(a.cos() * e.cos(), e.sin(), -a.sin() * e.cos());
    let rad = (knob("sun_angle", 1.63) * 0.5).to_radians();
    let clouds = knob("cloud_cover", 0.);
    let warm = knob("warmth", 0.6);
    let fill = knob("fill", 1.);
    let direct = knob(
        "direct",
        if art.get("environment").is_some() {
            0.
        } else {
            7.8
        },
    );
    // Extend horizon radiance into the lower hemisphere on isolated architectural views.
    let horizon = art["horizon_blend_deg"]
        .as_f64()
        .unwrap_or(0.)
        .clamp(0., 90.)
        .to_radians()
        .sin() as f32;
    let colors: Vec<_> = if let Some(spec) = art.get("environment") {
        crate::environment::sky(spec, w, h, sun, rad, direct)
    } else if let Some(boxes) = art["softboxes"].as_array() {
        // Distant rectangular emitters in the same Z-up convention as the camera.
        let lamps: Vec<_> = boxes
            .iter()
            .map(|lamp| {
                let a = (lamp["azimuth_deg"].as_f64().unwrap() as f32).to_radians();
                let e = (lamp["elevation_deg"].as_f64().unwrap() as f32).to_radians();
                let normal = vec3(a.cos() * e.cos(), e.sin(), -a.sin() * e.cos());
                let right = vec3(-a.sin(), 0., -a.cos());
                let hw = array(&lamp["size_deg"], [30., 30.]).map(|v| {
                    assert!(v > 0. && v < 179.);
                    (0.5 * v as f32).to_radians().tan()
                });
                let color = Vec3::from_array(array(&lamp["radiance"], [1.; 3]).map(|v| v as f32));
                assert!(color.is_finite() && color.min_element() >= 0.);
                (normal, right / hw[0], normal.cross(right) / hw[1], color)
            })
            .collect();
        assert!(fill > 0.);
        (0..n)
            .into_par_iter()
            .map(|i| {
                let phi = ((i % w) as f32 + 0.5) / w as f32 * TAU - PI;
                let el = ((i / w) as f32 + 0.5) / h as f32 * PI;
                let ray = vec3(el.sin() * phi.sin(), el.cos(), el.sin() * phi.cos());
                let mut val = Vec3::splat(fill * (0.85 + 0.15 * ray.y));
                for &(axis, u, v, rgb) in &lamps {
                    let z = ray.dot(axis);
                    if z > 0. {
                        let t = (1. - ray.dot(u).abs().max(ray.dot(v).abs()) / z) * 32.;
                        val += rgb * t.clamp(0., 1.);
                    }
                }
                [val.x, val.y, val.z, 1.]
            })
            .collect()
    } else if art["field_sky"].is_number() {
        crate::field::sky(art, w, h, a)
    } else {
        (0..n)
            .into_par_iter()
            .map(|i| {
                let phi = ((i % w) as f32 + 0.5) / w as f32 * TAU - PI;
                let el = ((i / w) as f32 + 0.5) / h as f32 * PI;
                let z = el.cos();
                let k = sun
                    .dot(vec3(el.sin() * phi.sin(), z, el.sin() * phi.cos()))
                    .clamp(-1., 1.);
                let halo = vec3(1., 0.69, 0.39)
                    * (1.8 * (35. * (k - 1.)).exp() + 0.57 * (4. * (k - 1.)).exp());
                let ground = vec3(0.074, 0.087, 0.086);
                let val = if z < -horizon {
                    ground
                } else {
                    let altitude = z.max(0.);
                    let sky =
                        fill * (if clouds > 0. {
                            crate::patina::sky(phi, altitude, clouds, k)
                        } else {
                            vec3(0.84, 0.908, 0.982)
                                .lerp(vec3(0.125, 0.289, 0.565), altitude.powf(0.41))
                        }) + halo
                            + if z >= 0. && k > rad.cos() {
                                vec3(1., 0.94 - 0.29 * warm, 0.88 - 0.51 * warm)
                                    * (direct / (TAU * (1. - rad.cos())))
                            } else {
                                Vec3::ZERO
                            };
                    if z < 0. {
                        let t = (-z / horizon).min(1.);
                        sky.lerp(ground, t * t * (3. - 2. * t))
                    } else {
                        sky
                    }
                };
                [val.x, val.y, val.z, 1.]
            })
            .collect()
    };
    let mut table = Vec::with_capacity(n);
    let mut q = Vec::with_capacity(n);
    let mut sum = 0f64;
    for (i, c) in colors.iter().enumerate() {
        let x = std::f64::consts::PI / h as f64;
        let t = x * (i / w) as f64;
        let area = (t.cos() - (t + x).cos()) * std::f64::consts::TAU / w as f64;
        let lum = c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722;
        sum += lum as f64 * area;
        q.push(lum as f64 * area);
        table.push([1f32.to_bits(), lum.to_bits(), i as u32, 0]);
    }
    let mut small = vec![];
    let mut large = vec![];
    for (i, x) in q.iter_mut().enumerate() {
        *x *= n as f64 / sum;
        table[i][1] = (f32::from_bits(table[i][1]) / sum as f32).to_bits();
        if *x < 1. {
            small.push(i)
        } else {
            large.push(i)
        }
    }
    while !small.is_empty() && !large.is_empty() {
        let l = small.pop().unwrap();
        let r = large.pop().unwrap();
        table[l][0] = (q[l] as f32).to_bits();
        table[l][2] = r as _;
        q[r] += q[l] - 1.;
        if q[r] < 1. {
            small.push(r)
        } else {
            large.push(r)
        }
    }
    (colors, table)
}
fn waves() -> Vec<u8> {
    let cross = knob("cross", 0.0);
    let wave = knob("wave", 1.);
    let breeze = knob("breeze", 0.);
    let mut data = vec![0u8; 1024 * 1024 * 4];
    data.par_chunks_exact_mut(4).enumerate().for_each(|(i, c)| {
        let x = (i % 1024) as f32 * TAU / 1024.;
        let y = (i / 1024) as f32 * TAU / 1024.;
        let mut a = 0.;
        let mut b = 0.;
        for (j, (p, q)) in [
            (-5., 5.),
            (-7., 9.),
            (-11., 15.),
            (-9., 21.),
            (-15., 16.),
            (-19., 25.),
            (-23., 16.),
            (-26., 30.),
            (-11., 34.),
            (-28., 35.),
            (-43., 39.),
            (-48., 15.),
            (-33., 52.),
            (-49., 49.),
            (-53., 58.),
            (-27., 71.),
        ]
        .into_iter()
        .enumerate()
        {
            let v = (x * p
                + y * q
                + 1.56 * (x * ((j % 4) as f32 + 1.) + y * ((j % 5) as f32 + 1.)).sin()
                + 0.71 * (x * 7. - y * (j + 2) as f32).cos())
            .cos()
                * 0.0215
                * wave
                / (p * p + q * q).sqrt();
            a += p * v;
            b += q * v;
        }
        if cross > 0. {
            a *= 1. - 0.38 * cross;
            b *= 1. - 0.38 * cross;
            for (j, (p, q)) in [
                (7., 11.),
                (15., 6.),
                (12., 23.),
                (21., 33.),
                (35., 17.),
                (23., 37.),
                (41., 32.),
                (25., 52.),
                (62., 28.),
                (46., 71.),
                (74., 42.),
                (49., 82.),
                (86., 17.),
                (113., 51.),
                (61., 109.),
                (91., 85.),
            ]
            .into_iter()
            .enumerate()
            {
                let warp = 1.05 * (x * (j % 6 + 1) as f32 - y * 5.).sin()
                    + 1.38 * (x * 3. + y * (j % 7 + 2) as f32).cos();
                let dh =
                    cross * wave * 0.021 * (p * x + q * y + warp).cos() / (p * p + q * q).sqrt();
                a += p * dh;
                b += q * dh;
            }
        }
        if breeze > 0. {
            let gust = crate::finish::noise(x / TAU, y / TAU, 4, 3);
            let swell = crate::finish::noise(x / TAU, y / TAU, 7, 9);
            let gain = 1. + breeze * (0.44 * gust + 0.15 * swell);
            let rot = breeze * 0.32 * swell;
            let (s, c) = rot.sin_cos();
            (a, b) = ((a * c - b * s) * gain, (a * s + b * c) * gain);
            for j in 1..=8 {
                let u = j as f32;
                let d = (x * (63. + u * 7.) + y * (134. - u * 11.) + 3. * swell + u * gust).sin();
                let phase = 2.4 * u;
                a += phase.sin() * 0.006 * d * wave * breeze;
                b += phase.cos() * 0.006 * d * wave * breeze;
            }
        }
        let v = vec3(a, b, 1.).normalize() * 127.5 + 127.5;
        c.copy_from_slice(&[v.x as u8, v.y as u8, v.z as u8, 255]);
    });
    data
}
unsafe fn jpg(g: &mut Gpu, f: &str) -> Pic {
    let mut img = image::open(library().join("assets").join(f))
        .unwrap()
        .to_rgba8();
    if !f.contains('/') {
        crate::finish::finish(&mut img, f);
    }
    g.image(
        img.width(),
        img.height(),
        Some(&img),
        vk::Format::R8G8B8A8_SRGB,
    )
}
// A GLB alpha blend alone is not an optical model. Only enable the offline
// tracer's transmission class when the art direction specifies it explicitly.
fn transmission(slot: &Value, data: &mut [u32; 64]) {
    if let Some(v) = slot.get("transmission") {
        let amount = v.as_f64().expect("numeric transmission");
        let ior = slot["ior"].as_f64().unwrap_or(1.5);
        assert!((0.0..=1.0).contains(&amount) && (1.0..=4.0).contains(&ior));
        if amount > 0. {
            data[6] = 1;
            data[8] = (1.0 - amount as f32).to_bits();
            data[9] = (ior as f32).to_bits();
        }
    }
}

// Reserved ABI lanes, left untouched by texture loading and material factors.
fn volume(spec: &Value, scale: f32, data: &mut [u32; 64]) {
    let weight = spec["weight"].as_f64().expect("subsurface weight") as f32;
    let mfp = spec["mean_free_path_m"].as_f64().expect("mean_free_path_m") as f32;
    assert!((0.0..=1.0).contains(&weight) && mfp.is_finite() && mfp > 0.);
    assert!(data[6] == 0 && spec["albedo"].as_array().unwrap().len() == 3);
    data[15] = weight.to_bits();
    data[26] = (mfp * scale).to_bits();
    for (i, idx) in [27, 38, 39].into_iter().enumerate() {
        let v = spec["albedo"][i].as_f64().expect("subsurface albedo") as f32;
        assert!((0.0..=1.0).contains(&v));
        data[idx] = v.to_bits();
    }
}

#[test]
fn scattering_is_scaled_to_world_space() {
    let mut slot = [0; 64];
    volume(
        &serde_json::json!({"weight":0.56,"mean_free_path_m":0.02,"albedo":[0.9,0.7,0.5]}),
        0.5,
        &mut slot,
    );
    assert_eq!(f32::from_bits(slot[26]), 0.01);
    assert_eq!(f32::from_bits(slot[15]), 0.56);
    assert_eq!(f32::from_bits(slot[39]), 0.5);
    assert_eq!(slot[6], 0);
}

#[test]
fn transmission_uses_material_class_not_alpha_mask() {
    let mut m = [0u32; 64];
    transmission(
        &serde_json::json!({"transmission":0.75,"ior":1.333}),
        &mut m,
    );
    assert_eq!(m[6], 1);
    assert_eq!(m[7], 0);
    assert_eq!(f32::from_bits(m[8]), 0.25);
    assert_eq!(f32::from_bits(m[9]), 1.333);
}

fn mat(key: &str, paints: &std::collections::HashMap<String, crate::garden::Paint>) -> [u32; 64] {
    let authored = look()["native_model"] == true && paints.contains_key(key);
    let (mut rgb, mut r, mut m, t): ([f32; 3], f32, f32, u32) = match key {
        _ if authored => paints[key],
        "rc" => ([0.94, 0.98, 0.93], 0.73, 0., 1),
        "stone" => ([0.87, 0.85, 0.83], 0.77, 0., 1),
        "turf" => ([0.195, 0.705, 0.226], 1., 0., 2),
        "tar" => ([0.708, 0.798, 0.863], 0.71, 0., 3),
        "rim" => ([0.553, 0.544, 0.511], 0.65, 0., NONE),
        "white" | "line" => ([0.72, 0.695, 0.615], 0.45, 0., NONE),
        "dark" => ([0.039, 0.055, 0.067], 0.38, 0.57, NONE),
        "steel" => ([0.049, 0.103, 0.132], 0.32, 0.64, NONE),
        "gal" => ([0.54, 0.601, 0.643], 0.275, 0.78, NONE),
        "blue" => ([0.009, 0.108, 0.219], 0.31, 0.45, NONE),
        "warn" => ([0.93, 0.188, 0.008], 0.36, 0.15, NONE),
        "skin" => ([0.077, 0.132, 0.196], 0.41, 0.41, NONE),
        "glass" => ([0.03, 0.081, 0.125], 0.14, 0.43, NONE),
        "brick" | "clay" => ([0.382, 0.117, 0.069], 0.67, 0., NONE),
        "pipe" => ([0.048, 0.224, 0.189], 0.31, 0.37, NONE),
        "foam" => ([0.541, 0.694, 0.65], 0.7, 0., NONE),
        "sand" => ([0.502, 0.409, 0.269], 0.74, 0., NONE),
        "sludge" => ([0.231, 0.118, 0.051], 0.75, 0., NONE),
        "w_blue" => ([0.003, 0.082, 0.093], 0.112, 0., NONE),
        "w_ox" => ([0.007, 0.051, 0.04], 0.175, 0., NONE),
        "w_mud" => ([0.042, 0.023, 0.011], 0.17, 0., NONE),
        "w_dark" => ([0.022, 0.042, 0.031], 0.178, 0., NONE),
        "river" => ([0.024, 0.067, 0.081], 0.185, 0., NONE),
        _ => paints
            .get(key)
            .copied()
            .unwrap_or(([0.47, 0.485, 0.49], 0.72, 0., NONE)),
    };
    if key.ends_with("leaves") || key.starts_with("shrub_") || key.starts_with("leaf_") {
        rgb = rgb.map(|v| v * knob("leaf", 1.));
    }
    if matches!(key, "rc" | "stone" | "rim") {
        rgb = rgb.map(|x| x * knob("surface", 1.));
    }
    let slot = &look()["materials"][key];
    if let Some(c) = slot["color"].as_array() {
        rgb = std::array::from_fn(|i| c[i].as_f64().unwrap() as f32);
    }
    if let Some(v) = slot["roughness"].as_f64() {
        r = v as f32;
    }
    if let Some(v) = slot["metallic"].as_f64() {
        m = v as f32;
    }
    if key.starts_with("w_") {
        rgb = rgb.map(|x| x * knob("water", 1.));
    }
    if key == "turf" {
        rgb = rgb.map(|q| q * knob("grass_lift", 1.));
    }
    let water = !authored && (key.starts_with("w_") || key == "river");
    let mut a = [0u32; 64];
    let clay = look()["clay"].as_bool() == Some(true) && !key.starts_with("bg_");
    if clay {
        rgb = [knob("studio_monochrome", 0.74).clamp(0., 1.); 3];
        r = 0.67;
        m = 0.;
    }
    a[..12].copy_from_slice(
        &[
            rgb[0],
            rgb[1],
            rgb[2],
            m,
            1.,
            r,
            0.,
            0.,
            1.,
            if water { 1.333 } else { 1.5 },
            0.5,
            1.,
        ]
        .map(f32::to_bits),
    );
    if !clay {
        transmission(slot, &mut a);
        if let Some(alpha) = slot["coverage"].as_f64() {
            a[4] = (alpha as f32).to_bits();
            if let Some(cutoff) = slot["cutoff"].as_f64() {
                a[7] = 1;
                a[10] = (cutoff as f32).to_bits();
            } else {
                a[7] = 2;
            }
        }
        a[12..15].copy_from_slice(&array(&slot["emission"], [0.; 3]).map(|x| (x as f32).to_bits()));
    }
    let normal = if slot["ripples"] == true {
        4
    } else if authored {
        NONE
    } else if water {
        4
    } else if key == "rc" {
        13
    } else if key == "turf" {
        12
    } else {
        NONE
    };
    for i in 0..4 {
        let o = 16 + 12 * i;
        a[o] = 1f32.to_bits();
        a[o + 5] = 1f32.to_bits();
        a[o + 8] = if clay {
            NONE
        } else if i == 0 {
            t
        } else if i == 2 {
            normal
        } else {
            NONE
        };
        a[o + 9] = 2;
    }
    a
}
fn da(device_address: u64) -> vk::DeviceOrHostAddressConstKHR {
    vk::DeviceOrHostAddressConstKHR { device_address }
}
pub struct Scene {
    pub input: Input,
    material_buf: Buf,
    materials: Vec<[u32; 64]>,
    slots: Vec<(String, usize)>,
    // InstanceID is the index in vk_inst. Collisions in 31 bits only cause
    // extra work. Every instance sharing a material contributes its bit.
    instance_masks: Vec<u32>,
    pub changed: u32,
    sky_table: Buf,
    pub current: Value,
    meshes: std::collections::HashMap<String, Resident>,
    water_uv: Vec<(Buf, Vec<glam::Vec2>)>,
    river_grid: Option<Vec<Vec3>>,
    wakes: Vec<crate::wake::Wake>,
    foam_meshes: Vec<(String, usize, Vec<Vec3>)>,
    instances: (u64, u32),
}

struct Resident {
    pos: Buf,
    norm: Buf,
    uv: Buf,
    indices: u64,
    vertices: u32,
    count: u32,
    blas: vk::AccelerationStructureKHR,
}

fn triangles(
    pos: u64,
    indices: u64,
    vertices: u32,
) -> vk::AccelerationStructureGeometryKHR<'static> {
    let tri = vk::AccelerationStructureGeometryTrianglesDataKHR::default()
        .vertex_format(vk::Format::R32G32B32_SFLOAT)
        .vertex_data(da(pos))
        .vertex_stride(12)
        .max_vertex(vertices - 1)
        .index_type(vk::IndexType::UINT32)
        .index_data(da(indices));
    vk::AccelerationStructureGeometryKHR::default()
        .geometry_type(vk::GeometryTypeKHR::TRIANGLES)
        .flags(vk::GeometryFlagsKHR::OPAQUE)
        .geometry(vk::AccelerationStructureGeometryDataKHR { triangles: tri })
}

fn instances(address: u64) -> vk::AccelerationStructureGeometryKHR<'static> {
    vk::AccelerationStructureGeometryKHR::default()
        .geometry_type(vk::GeometryTypeKHR::INSTANCES)
        .geometry(vk::AccelerationStructureGeometryDataKHR {
            instances: vk::AccelerationStructureGeometryInstancesDataKHR::default()
                .data(da(address)),
        })
}

// Strip only fields exclusively consumed by the two update functions.
// All other edits (including UV scale, textures and geometry) require a fresh process.
fn static_part(mut art: Value, slots: &[(String, usize)]) -> Value {
    art.as_object_mut().unwrap().remove("wave_phase");
    art.as_object_mut().unwrap().remove("wave_time_s");
    for k in LIGHT {
        art.as_object_mut().unwrap().remove(k);
    }
    for (name, _) in slots {
        if let Some(m) = art
            .get_mut("pbr")
            .and_then(|v| v.get_mut(name))
            .and_then(Value::as_object_mut)
        {
            for key in crate::pbr::FACTOR_KEYS {
                m.remove(key);
            }
        }
    }
    art
}

// Travelling waves on a horizontal Z-up grid. Evaluate from the rest vertices
// at absolute time, so that seeking and cold renders do not accumulate drift.
pub(crate) fn swell(p: Vec3, seconds: f32, amplitude: f32) -> (Vec3, Vec3) {
    let mut z = p.z;
    let mut normal = Vec3::Z;
    for (kx, ky, gain, offset) in [
        (0.39_f32, 0.66_f32, 0.46_f32, 0.),
        (-0.93, 0.29, 0.28, 1.73),
        (0.71, 1.84, 0.17, 4.15),
        (-1.59, 2.62, 0.10, 2.23),
        (3.32, 1.81, 0.045, 5.34),
    ] {
        let omega = (9.81 * (kx * kx + ky * ky).sqrt()).sqrt();
        let (s, c) = (kx * p.x + ky * p.y - omega * seconds + offset).sin_cos();
        z += amplitude * gain * s;
        normal -= vec3(kx, ky, 0.) * (amplitude * gain * c);
    }
    (vec3(p.x, p.y, z), normal.normalize())
}
// A second directional band between the long swell and the normal map.
// Slopes come from the same height field as the deformed surface.
pub(crate) fn wind_rows(
    v: &mut Vec3,
    normal: &mut Vec3,
    seconds: f32,
    height: f32,
    wind: (f32, f32),
) {
    let (s, c) = wind;
    let mut slope = *normal / normal.z;
    for (along, across, gain, phase) in [
        (3.81_f32, 0.54_f32, 0.40_f32, 1.1),
        (5.13, -0.94, 0.29, 3.6),
        (6.67, 1.62, 0.21, 0.5),
        (8.92, -1.23, 0.14, 5.9),
        (10.82, 0.44, 0.09, 4.0),
    ] {
        let k = vec3(c * along - s * across, s * along + c * across, 0.);
        let (a, b) = (k.dot(*v) - (9.81 * k.length()).sqrt() * seconds + phase).sin_cos();
        v.z += a * height * gain;
        slope -= k * (b * height * gain);
    }
    *normal = slope.normalize();
}
#[test]
fn wind_slopes_are_seekable_and_match_the_composite_surface() {
    let point = vec3(2., -4., 0.);
    let eval = |p| {
        let (mut v, mut n) = swell(p, 0.3, 0.04);
        wind_rows(&mut v, &mut n, 0.3, 0.022, 1.3_f32.sin_cos());
        (v, n)
    };
    let (v, n) = eval(point);
    assert_eq!((v, n), eval(point));
    for d in [Vec3::X, Vec3::Y] {
        let tangent = eval(point + d * 0.002).0 - eval(point - d * 0.002).0;
        assert!(tangent.normalize().dot(n).abs() < 1e-4);
    }
}
#[test]
fn swell_is_seekable_and_normals_match_surface() {
    let p = vec3(11., -5., -2.);
    let (a, n) = swell(p, 0.7, 0.15);
    assert_ne!(a, swell(p, 1.1, 0.15).0);
    assert_eq!(a, swell(p, 0.7, 0.15).0);
    assert_eq!(swell(p, 1., 0.), (p, Vec3::Z));
    for d in [Vec3::X, Vec3::Y] {
        let tangent = swell(p + d * 0.005, 0.7, 0.15).0 - swell(p - d * 0.005, 0.7, 0.15).0;
        assert!(tangent.dot(n).abs() < 1e-5);
    }
}

impl Scene {
    pub unsafe fn displace_river(&self, g: &mut Gpu) -> (usize, usize) {
        let Some(rest) = &self.river_grid else {
            return (0, 0);
        };
        let m = &self.meshes["river"];
        let t = self.current["wave_time_s"].as_f64().unwrap_or(0.) as f32;
        let a = knob("swell_m", 0.);
        let chop = knob("wind_rows_m", 0.);
        let wind = knob("wind_heading_deg", 90.).to_radians().sin_cos();
        let surface = |p| {
            let (mut v, mut n) = swell(p, t, a);
            if chop > 0. {
                wind_rows(&mut v, &mut n, t, chop, wind);
            }
            for wake in &self.wakes {
                wake.apply(&mut v, &mut n, t);
            }
            (v, n)
        };
        let (v, n): (Vec<_>, Vec<_>) = rest.par_iter().map(|&p| surface(p)).unzip();
        let mut uploads = vec![(m.pos, 0, bytes(&v)), (m.norm, 0, bytes(&n))];
        let foam: Vec<Vec<Vec3>> = self
            .foam_meshes
            .iter()
            .map(|(_, i, points)| {
                points
                    .par_iter()
                    .map(|&p| surface(self.wakes[*i].foam(p, t)).0)
                    .collect()
            })
            .collect();
        for ((name, _, _), points) in self.foam_meshes.iter().zip(&foam) {
            uploads.push((self.meshes[name].pos, 0, bytes(points)));
        }
        g.update_spans(&uploads);
        self.refresh(
            g,
            std::iter::once("river").chain(self.foam_meshes.iter().map(|m| m.0.as_str())),
        );
        (v.len(), foam.iter().map(Vec::len).sum())
    }
    // Absolute normal-map advection in tiles, independent of camera and frame order.
    unsafe fn current_uv(&self, g: &Gpu, art: &Value) {
        let phase = art["wave_phase"].as_f64().unwrap_or(0.) as f32;
        for (buffer, base) in &self.water_uv {
            let uv: Vec<_> = base
                .iter()
                .map(|p| *p - glam::Vec2::new(phase, phase * 0.27))
                .collect();
            g.update(*buffer, bytes(&uv));
        }
    }
    pub unsafe fn patch(&self, g: &mut Gpu, patch: &crate::edit::Patch) -> usize {
        let mut uploads = Vec::with_capacity(3 * patch.spans.len());
        for span in &patch.spans {
            let data = &patch.groups[&span.key];
            let m = &self.meshes[&span.key];
            assert!(span.dst + span.src.len() <= m.vertices as usize);
            // The flat mesh has sequential indices. Neither indices nor tangents depend on TRS.
            uploads.push((
                m.pos,
                span.dst as u64 * 12,
                bytes(&data.v[span.src.clone()]),
            ));
            uploads.push((
                m.norm,
                span.dst as u64 * 12,
                bytes(&data.n[span.src.clone()]),
            ));
            uploads.push((m.uv, span.dst as u64 * 8, bytes(&data.uv[span.src.clone()])));
        }
        g.update_spans(&uploads);
        self.refresh(g, patch.groups.keys().map(String::as_str))
    }

    pub unsafe fn compute_patch(
        &self,
        g: &mut Gpu,
        dirty: &[Draw],
        audit: Option<&crate::edit::Patch>,
    ) -> (usize, usize) {
        let pipeline = g.deform.as_ref().unwrap();
        let mut names = std::collections::BTreeSet::new();
        let mut written = 0;
        g.submit("deform", |c| {
            for d in dirty {
                let part = &pipeline.parts[&d.2];
                let m = &self.meshes[&part.key];
                assert!(part.dst.end <= m.vertices as usize);
                pipeline.write(g, c, d, m.pos, m.norm);
                names.insert(part.key.clone());
                written += part.dst.len();
            }
        });
        if let Some(audit) = audit {
            // Check actual device outputs against an independent CPU expansion.
            // The caller also checks that expansion against a cold GLB rebuild.
            assert_eq!(
                written,
                audit.spans.iter().map(|s| s.src.len()).sum::<usize>()
            );
            for s in &audit.spans {
                let m = &self.meshes[&s.key];
                let reference = &audit.groups[&s.key];
                for (buf, data, stride) in [
                    (m.pos, bytes(&reference.v[s.src.clone()]), 12),
                    (m.norm, bytes(&reference.n[s.src.clone()]), 12),
                    (m.uv, bytes(&reference.uv[s.src.clone()]), 8),
                ] {
                    g.download(buf, |b| {
                        let start = s.dst * stride;
                        let actual = &b[start..start + data.len()];
                        let err = bytemuck::cast_slice::<_, f32>(actual)
                            .iter()
                            .zip(bytemuck::cast_slice::<_, f32>(data))
                            .map(|(a, b)| {
                                assert!(a.is_finite() && b.is_finite());
                                (a - b).abs()
                            })
                            .fold(0f32, f32::max);
                        println!(
                            "Device mesh {:?} stride={} max_error={err:e} identical={}",
                            s.key,
                            stride,
                            actual == data
                        );
                        assert!(
                            err <= 1e-6,
                            "GPU geometry mismatch in {} at {}: {err}",
                            s.key,
                            s.dst
                        );
                    });
                }
            }
        }
        (self.refresh(g, names.iter().map(String::as_str)), written)
    }

    unsafe fn refresh<'a>(&self, g: &mut Gpu, names: impl Iterator<Item = &'a str>) -> usize {
        let mut count = 0;
        for name in names {
            count += 1;
            let m = &self.meshes[name];
            g.build(
                triangles(m.pos.addr, m.indices, m.vertices),
                m.count,
                false,
                Some(m.blas),
            );
        }
        if count != 0 {
            g.build(
                instances(self.instances.0),
                self.instances.1,
                true,
                Some(self.input.tlas),
            );
        }
        count
    }

    pub unsafe fn revise(&mut self, g: &Gpu, next: Value) -> bool {
        if static_part(self.current.clone(), &self.slots) != static_part(next.clone(), &self.slots)
        {
            return false;
        }
        let mut count = 0;
        self.changed = 0;
        if self.current["wave_time_s"] != next["wave_time_s"] {
            self.changed = u32::MAX;
        }
        if self.current["wave_phase"] != next["wave_phase"] {
            self.current_uv(g, &next);
            self.changed = u32::MAX;
        }
        for (name, i) in &self.slots {
            let spec = &next["pbr"][name];
            if self.current["pbr"][name] != *spec {
                crate::pbr::factors(spec, &mut self.materials[*i]);
                self.changed |= self.instance_masks[*i];
                g.update_at(
                    self.material_buf,
                    (*i * 256) as u64,
                    bytes(&self.materials[*i]),
                );
                count += 1;
            }
        }
        let lighting = LIGHT.iter().any(|k| self.current[*k] != next[*k]);
        if lighting {
            self.changed = u32::MAX;
            let (pixels, table) = sky(&next);
            g.update_sky(self.input.maps[0], &pixels);
            g.update(self.sky_table, bytes(&table));
        }
        self.current = next;
        println!(
            "Scene reused: BLAS/TLAS, geometry and textures; PBR slots={count} sky={lighting}"
        );
        true
    }
}

#[test]
fn reuse_is_limited_to_factors_and_lighting() {
    let slots = vec![("rc".into(), 0)];
    let a = serde_json::json!({"direct":1,"pbr":{"rc":{"gain":1,"asset":"a","tile_m":5}}});
    let key = static_part(a.clone(), &slots);
    let mut b = a;
    b["direct"] = 2.into();
    b["pbr"]["rc"]["gain"] = 3.into();
    assert_eq!(static_part(b.clone(), &slots), key);
    for k in ["asset", "tile_m", "finish", "variation"] {
        let mut c = b.clone();
        c["pbr"]["rc"][k] = "changed".into();
        assert_ne!(static_part(c, &slots), key);
    }
    b["unexpected"] = true.into();
    assert_ne!(static_part(b, &slots), key);
}

pub(crate) mod optics;
mod static_build;
pub(crate) use static_build::prepare;

pub unsafe fn load(
    g: &mut Gpu,
    w: u32,
    h: u32,
    mut source: Option<&mut crate::edit::Source>,
    mut prepared: Option<static_build::Prepared>,
    timing: &mut Value,
) -> Scene {
    let start = std::time::Instant::now();
    let now = || start.elapsed().as_secs_f64();
    let mut data = [0u64; 14];
    let mut slots = vec![];
    let (img, sky_table) = {
        let (colors, table) = prepared
            .as_mut()
            .map(|p| std::mem::take(&mut p.sky))
            .unwrap_or_else(|| sky(look()));
        let image = g.image(
            SKY.0 as _,
            SKY.1 as _,
            Some(bytes(&colors)),
            vk::Format::R32G32B32A32_SFLOAT,
        );
        (image, g.upload(&table, STORE))
    };
    let lamps = crate::environment::area_lights(look(), axes()).expect("Invalid area lights");
    if !lamps.is_empty() {
        data[6] = g.upload(bytes(&lamps), STORE).addr;
        data[9] = lamps.len() as u64 | (1u64 << 32);
        println!("Analytic area lights: {}", lamps.len());
    }
    data[10] = 2u64 << 32;
    data[11] = sky_table.addr;
    data[12] = SKY.0 as u64 | ((SKY.1 as u64) << 32);
    data[13] = 1;
    let mut maps = vec![img];
    let environment = now();
    let mut geos = vec![];
    let mut materials = vec![];
    let mut inst = vec![];
    let mut vk_inst = vec![];
    let usage = STORE | B::ACCELERATION_STRUCTURE_BUILD_INPUT_READ_ONLY_KHR;
    let editable = source.is_some();
    let mut meshes = std::collections::HashMap::new();
    let pack_static = prepared.is_some();
    let prefetched = prepared
        .as_mut()
        .map(|p| std::mem::take(&mut p.textures))
        .unwrap_or_default();
    let (mut paints, stream, plant, mut extra, mut waves_ready, cpu_s) = if let Some(p) = prepared {
        (p.paints, p.stream, p.meshes, p.context, p.waves, p.elapsed)
    } else {
        let mut paints = Paints::new();
        let (stream, plant) = if let Some(src) = source.as_deref_mut() {
            (None, src.initial(&mut paints))
        } else {
            static_build::read_model(&mut paints)
        };
        let extra = crate::garden::context(&mut paints);
        (paints, stream, plant, extra, None, 0.)
    };
    let geometry = now();
    let embedded = source
        .as_deref()
        .map(|s| {
            let (doc, data, _) = s.geometry();
            (doc, data)
        })
        .or_else(|| stream.as_ref().map(Stream::document));
    // Avoid loading city trees, ocean waves and pavement for a product shot.
    // Unused descriptors must remain bound at their original indices.
    let uses_stock = |key: &String| {
        let m = mat(key, &paints);
        let mapped = crate::pbr::bindings()[key].is_object();
        m[60] != NONE
            || (!mapped && (m[24] != NONE || m[36] != NONE || (m[48] != NONE && m[48] != 4)))
    };
    if look()["specimens"].is_object()
        || extra.iter().any(|(k, _, _)| uses_stock(k))
        || plant.keys().any(uses_stock)
        || stream
            .as_ref()
            .is_some_and(|s| s.sizes.keys().any(uses_stock))
    {
        for f in [
            "concrete_wall_004.jpg",
            "grass_ground.jpg",
            "clean_asphalt.jpg",
        ] {
            maps.push(jpg(g, f));
        }
        maps.push(g.image(1024, 1024, Some(&waves()), vk::Format::R8G8B8A8_UNORM));
        maps.push(g.image(
            64,
            64,
            Some(&crate::garden::windows()),
            vk::Format::R8G8B8A8_SRGB,
        ));
        for k in ["island_tree_01", "island_tree_02"] {
            for suffix in ["", "_leaves", "_branches"] {
                maps.push(jpg(g, &format!("{k}/textures/{k}{suffix}_diff_1k.jpg")));
            }
        }
        let mut turf = vec![0u8; 1024 * 1024 * 4];
        turf.par_chunks_exact_mut(4).enumerate().for_each(|(i, b)| {
            let x = (i % 1024) as f32 * TAU / 1024.;
            let y = (i / 1024) as f32 * TAU / 1024.;
            let (u, v) = (x / TAU, y / TAU);
            let n = crate::finish::noise;
            let a = n(u, v, 7, 4) + 0.36 * n(u, v, 15, 14) + 0.3 * n(u, v, 47, 45);
            let dy = n(u, v, 6, 9) + 0.41 * n(u, v, 25, 32) + 0.22 * n(u, v, 37, 51);
            let t = (i as u32).wrapping_mul(0x5bd1e995);
            let k = (t ^ (t >> 13)).wrapping_mul(0x5bd1e995);
            let v = vec3(
                0.046 * a + knob("grain", 0.53) * ((k % 8192) as f32 / 4096. - 1.),
                0.058 * dy + knob("grain", 0.53) * ((k >> 16) as f32 / 32768. - 1.),
                1.,
            )
            .normalize()
                * 127.5
                + 127.5;
            b.copy_from_slice(&[v.x as u8, v.y as u8, v.z as u8, 255]);
        });
        maps.push(g.image(1024, 1024, Some(&turf), vk::Format::R8G8B8A8_UNORM));
        maps.push(g.image(
            1024,
            1024,
            Some(&crate::finish::relief()),
            vk::Format::R8G8B8A8_UNORM,
        ));
    } else {
        maps.resize(14, img);
        let needs_wave = |k: &String| mat(k, &paints)[48] == 4;
        if extra.iter().any(|(k, _, _)| needs_wave(k))
            || plant.keys().any(needs_wave)
            || stream
                .as_ref()
                .is_some_and(|s| s.sizes.keys().any(needs_wave))
        {
            maps[4] = g.image(
                1024,
                1024,
                Some(&waves_ready.take().unwrap_or_else(waves)),
                vk::Format::R8G8B8A8_UNORM,
            );
        }
    }
    if look()["specimens"].is_object() {
        let start = maps.len() as u32;
        for key in crate::field::SPECIES {
            maps.push(jpg(g, &format!("field43/{key}.jpg")));
        }
        crate::field::plants(&look()["specimens"], &mut extra, &mut paints, start);
    }
    let expanded_stream = stream.is_some() && !plant.is_empty();
    for (k, v) in plant {
        extra.push((k, v, vec![Mat4::IDENTITY]));
    }
    let mut batches: Vec<_> = extra
        .into_iter()
        .map(|(name, mesh, x)| (name, Some(mesh), x))
        .collect();
    if let Some(s) = stream.as_ref().filter(|_| !expanded_stream) {
        for name in s.sizes.keys() {
            batches.push((name.clone(), None, vec![Mat4::IDENTITY]));
        }
    }
    batches.sort_by(|x, y| x.0.cmp(&y.0));
    let mut bound = std::collections::BTreeSet::new();
    let mut scattering = std::collections::BTreeSet::new();
    let mut water_uv = Vec::new();
    let mut river_grid = None;
    let wakes = crate::wake::Wake::read(look());
    let mut foam_meshes = Vec::new();
    let procedural = now();
    let (textures, texture_stats) = crate::pbr::upload_embedded(g, &mut maps, embedded, prefetched);
    let textures_ready = now();
    let (mut expand, mut upload, mut blas_time) = (0., 0., 0.);
    let mut detail = std::collections::HashMap::new();
    let (mut packed, packed_groups) = if pack_static {
        static_build::pack(g, &batches, &mut upload, &mut blas_time)
    } else {
        (Vec::new(), 0)
    };
    for (index, (name, mesh, transforms)) in batches.into_iter().enumerate() {
        let begin = now();
        let mesh = mesh.unwrap_or_else(|| stream.as_ref().unwrap().expand(&name));
        let expanded = now();
        expand += expanded - begin;
        let len = mesh.v.len();
        if mesh.f.is_empty() || transforms.is_empty() {
            continue;
        }
        assert!(len == mesh.n.len() && len == mesh.uv.len());
        let (addresses, address) = if let Some(batch) = packed.get_mut(index).and_then(Option::take)
        {
            (batch.addresses, batch.blas)
        } else {
            let readable = if editable {
                usage | B::TRANSFER_SRC
            } else {
                usage
            };
            // Zero requests signed tangent reconstruction from the authored UVs.
            let tangent = if crate::pbr::bindings()[&name].is_object() {
                [0f32; 4]
            } else {
                [1f32, 0., 0., 1.]
            };
            let [pos, norm, tangents, uv, indices] = g.upload_mesh(
                [
                    bytes(&mesh.v),
                    bytes(&mesh.n),
                    bytes(&vec![tangent; len]),
                    bytes(&mesh.uv),
                    bytes(&mesh.f),
                ],
                readable,
            );
            let (tan, ix) = (tangents.addr, indices.addr);
            let foam_id = name
                .strip_prefix("wake_foam_")
                .and_then(|s| s.parse::<usize>().ok())
                .filter(|&i| i < wakes.len());
            let displace = (name == "river" && knob("swell_m", 0.) > 0.) || foam_id.is_some();
            if let Some(i) = foam_id {
                foam_meshes.push((name.clone(), i, mesh.v));
            } else if displace {
                assert!(river_grid.is_none(), "Use a single river surface");
                river_grid = Some(mesh.v);
            } else {
                drop(mesh.v);
            }
            drop(mesh.n);
            if (name == "river" || name.starts_with("w_"))
                && !crate::pbr::bindings()[&name].is_object()
            {
                water_uv.push((uv, mesh.uv));
            } else {
                drop(mesh.uv);
            }
            let vertices = u32::try_from(len).unwrap();
            let count = u32::try_from(mesh.f.len() / 3).unwrap();
            drop(mesh.f);
            let uploaded = now();
            upload += uploaded - expanded;
            let (blas, address) = g.build(triangles(pos.addr, ix, vertices), count, false, None);
            blas_time += now() - uploaded;
            if editable || displace {
                // Stable sort above keeps the GLB group after any same-named context meshes.
                meshes.insert(
                    name.clone(),
                    Resident {
                        pos,
                        norm,
                        uv,
                        indices: ix,
                        vertices,
                        count,
                        blas,
                    },
                );
            }

            ([pos.addr, norm.addr, tan, uv.addr, ix], address)
        };
        let mi = geos.len() as u32;
        geos.push(addresses);

        // Share the geometry of repeated foliage while assigning stable tint
        // variants by placement. Keep individually animated PBR slots unique.
        let foliage = transforms.len() > 1
            && look()["clay"] != true
            && look()["materials"][&name]["leaf_transmission"]
                .as_f64()
                .unwrap_or(0.)
                > 0.
            && !crate::pbr::bindings()[&name].is_object();
        let num_tints = if foliage
            || name.ends_with("leaves")
            || name.starts_with("shrub_")
            || name.starts_with("leaf_")
        {
            5
        } else {
            1
        };
        let mat_start = materials.len() as u32;
        let mut base = mat(&name, &paints);
        let slot = &look()["materials"][&name];
        if look()["clay"] != true && !crate::pbr::bindings()[&name].is_object() {
            let scale = slot["uv_scale"].as_f64().unwrap_or(1.) as f32;
            for lane in [16, 21, 40, 45] {
                base[lane] = scale.to_bits();
            }
            let amount = slot["mottling"].as_f64().unwrap_or(0.) as f32;
            if amount > 0. && base[24] == NONE {
                base[24] = *detail.entry(amount.to_bits()).or_insert_with(|| {
                    let map = crate::finish::mottling(amount);
                    maps.push(g.image(1024, 1024, Some(&map), vk::Format::R8G8B8A8_UNORM));
                    maps.len() as u32 - 1
                });
                for v in &mut base[..3] {
                    *v = (2. * f32::from_bits(*v)).to_bits();
                }
            }
        }
        crate::pbr::attach(
            g, &mut maps, &name, &mut base, &mut bound, embedded, &textures,
        );
        if look()["clay"] != true {
            optics::encode(slot, 0.1 * knob("ray_scale", 1.), &mut base).expect("Invalid optics");
        }
        if let Some(spec) = look()["subsurface"].get(&name) {
            volume(spec, 0.1 * knob("ray_scale", 1.), &mut base);
            scattering.insert(name.clone());
        }
        if num_tints == 1 && bound.contains(&name) {
            slots.push((name.clone(), mat_start as usize));
        }
        for tint in [
            [1., 1., 1.],
            [0.69, 1.18, 1.22],
            [1.83, 1.52, 0.85],
            [1.52, 1.12, 0.68],
            [0.64, 0.91, 0.97],
        ]
        .iter()
        .take(num_tints)
        {
            let mut variant = base;
            for k in 0..3 {
                variant[k] = (f32::from_bits(base[k]) * (1. + knob("grove", 0.7) * (tint[k] - 1.)))
                    .to_bits();
            }
            materials.push(variant);
        }
        for local in transforms {
            let model = axes() * local;
            let id = inst.len() as u32;
            let mut obj = [0u32; 52];
            let phase =
                ((local.w_axis.x * 47. + local.w_axis.y * 19.).sin() * 10241.).abs() as usize;
            obj[..4].copy_from_slice(&[mi, 1, mat_start + (phase % num_tints) as u32, 1]);
            for (slot, m) in [model, model.inverse(), model].into_iter().enumerate() {
                obj[4 + 16 * slot..20 + 16 * slot]
                    .copy_from_slice(&m.to_cols_array().map(f32::to_bits));
            }
            inst.push(obj);
            let mut raw = [0u32; 16];
            raw[..12].copy_from_slice(&model.transpose().to_cols_array().map(f32::to_bits)[..12]);
            raw[12] = id | 0xff000000;
            let mut flags = vk::GeometryInstanceFlagsKHR::TRIANGLE_FACING_CULL_DISABLE;
            if base[7] != 0 {
                flags |= vk::GeometryInstanceFlagsKHR::FORCE_NO_OPAQUE;
            }
            raw[13] = flags.as_raw() << 24;
            raw[14] = address as u32;
            raw[15] = (address >> 32) as u32;
            vk_inst.push(raw);
        }
    }
    if let Some(specs) = look()["pbr"].as_object() {
        for key in specs.keys() {
            assert!(bound.contains(key), "Unbound PBR slot {key}")
        }
    }
    if let Some(specs) = look()["subsurface"].as_object() {
        for name in specs.keys() {
            assert!(scattering.contains(name), "Unbound subsurface slot {name}");
        }
    }
    println!("BLAS {} · TLAS {} instances", geos.len(), inst.len());
    let meshes_ready = now();
    let vin = g.upload(&vk_inst, usage).addr;
    let (top, _) = g.build(instances(vin), vk_inst.len() as _, true, None);
    let material_buf = g.upload(bytes(&materials), STORE);
    data[0] = material_buf.addr;
    data[1] = g.upload(bytes(&geos), STORE).addr;
    let table = g
        .upload(
            &(0..materials.len().max(geos.len()) as u32).collect::<Vec<_>>(),
            STORE,
        )
        .addr;
    data[2] = table;
    data[3] = table;
    data[7] = g.upload(bytes(&inst), STORE).addr;
    let input = Input {
        analytic: !lamps.is_empty(),
        tlas: top,
        frame: g.upload(bytes(&frame(w, h, shot())), B::UNIFORM_BUFFER),
        data: g.upload(&data, B::UNIFORM_BUFFER),
        maps,
    };
    let mut instance_masks = vec![0u32; materials.len()];
    for (id, instance) in inst.iter().enumerate() {
        instance_masks[instance[2] as usize] |= 1u32 << (id % 31);
    }
    let scene = Scene {
        input,
        water_uv,
        river_grid,
        wakes,
        foam_meshes,
        materials,
        material_buf,
        slots,
        instance_masks,
        changed: u32::MAX,
        sky_table,
        current: look().clone(),
        meshes,
        instances: (vin, vk_inst.len() as u32),
    };
    if look()["wave_phase"].is_number() {
        scene.current_uv(g, look());
    }
    *timing = serde_json::json!({
        "cpu_overlap_s":cpu_s, "packed_groups":packed_groups,"environment_s":environment, "geometry_s":geometry-environment,
        "textures":texture_stats,"procedural_s":procedural-geometry, "embedded_s":textures_ready-procedural,
        "expand_s":expand, "upload_s":upload, "blas_s":blas_time,
        "materials_instances_s":meshes_ready-textures_ready-expand-upload-blas_time,
        "tlas_tables_s":now()-meshes_ready, "blas_count":geos.len(),"instances":vk_inst.len()
    });
    scene
}
