//! Read-only batches use device addresses into shared buffers. Editable meshes
//! retain their own buffers so updates/refits never affect adjacent geometry.
use super::*;
use std::collections::HashMap;

pub(crate) struct Prepared {
    pub(super) textures: crate::pbr::Prefetch,
    pub(super) sky: (Vec<[f32; 4]>, Vec<[u32; 4]>),
    pub(super) waves: Option<Vec<u8>>,
    pub(super) stream: Option<Stream>,
    pub(super) meshes: Groups,
    pub(super) paints: Paints,
    pub(super) context: Vec<crate::garden::Batch>,
    pub(super) elapsed: f64,
}

/// Runs on a worker while the renderer thread creates the Vulkan device.
/// No GPU objects, thread-local graphics state or mutable edits cross threads.
pub(crate) fn prepare() -> Prepared {
    let t = std::time::Instant::now();
    let sky = sky(look());
    let waves = look()["materials"]
        .as_object()
        .filter(|m| m.values().any(|v| v["ripples"] == true))
        .map(|_| waves());
    let mut paints = HashMap::new();
    let (stream, mut meshes) = read_model(&mut paints);
    let context = crate::garden::context(&mut paints);
    if let Some(model) = &stream {
        // Preserve streaming for larger scenes. Expanded triangle vertices
        // include position, normal, UV and one u32 index (36 bytes).
        if model.sizes.values().sum::<usize>() <= (160 << 20) / 36 {
            meshes = model
                .sizes
                .par_iter()
                .map(|(k, _)| (k.clone(), model.expand(k)))
                .collect();
        }
    }
    let textures = stream
        .as_ref()
        .map(|s| crate::pbr::prefetch(s.document()))
        .unwrap_or_default();
    Prepared {
        textures,
        sky,
        waves,
        stream,
        meshes,
        paints,
        context,
        elapsed: t.elapsed().as_secs_f64(),
    }
}

pub(super) fn read_model(paints: &mut Paints) -> (Option<Stream>, Groups) {
    let bytes = if let Ok(len) = std::env::var("TULIGO_GLB_BYTES") {
        use std::io::Read;
        let len = if len == "framed" {
            let mut buf = [0u8; 8];
            std::io::stdin()
                .lock()
                .read_exact(&mut buf)
                .expect("Missing GLB size");
            usize::try_from(u64::from_le_bytes(buf)).expect("Invalid GLB byte count")
        } else {
            len.parse::<usize>().expect("Invalid GLB byte count")
        };
        let mut bytes = vec![0; len];
        std::io::stdin()
            .lock()
            .read_exact(&mut bytes)
            .expect("Short GLB input");
        bytes
    } else {
        let file = std::env::var("AEC_MODEL").unwrap_or_else(|_| "Plant.glb".into());
        std::fs::read(file).unwrap()
    };
    if bytes.len() >= 8 * 1024 * 1024
        || crate::pbr::bindings()
            .as_object()
            .is_some_and(|m| m.values().any(|v| v["asset"] == "glb:uv0"))
    {
        (Some(Stream::from_bytes(bytes, paints)), Groups::new())
    } else {
        (None, crate::model::plant_bytes(bytes, paints))
    }
}

pub(super) type Batch = (String, Option<Mesh>, Vec<Mat4>);
pub(super) struct Packed {
    pub(super) addresses: [u64; 5],
    pub(super) blas: u64,
}

fn append(dst: &mut Vec<u8>, src: &[u8]) -> u64 {
    let start = dst.len().next_multiple_of(16);
    dst.resize(start, 0);
    dst.extend_from_slice(src);
    start as u64
}

#[test]
fn aligned_payloads_keep_distinct_bytes() {
    let mut v = vec![];
    assert_eq!(append(&mut v, &[7; 12]), 0);
    assert_eq!(append(&mut v, &[9; 16]), 16);
    assert_eq!(append(&mut v, &[5; 3]), 32);
    assert_eq!(&v[12..16], &[0; 4]);
    assert_eq!(&v[16..32], &[9; 16]);
}

/// Keep both CPU and GPU scratch bounded; a single large mesh can fall back
/// to the normal per-attribute streaming path.
pub(super) unsafe fn pack(
    g: &mut Gpu,
    batches: &[Batch],
    upload: &mut f64,
    build: &mut f64,
) -> (Vec<Option<Packed>>, usize) {
    const LIMIT: usize = 48 << 20;
    let mut result: Vec<_> = batches.iter().map(|_| None).collect();
    let mut start = 0;
    let mut submissions = 0;
    while start < batches.len() {
        let begin = std::time::Instant::now();
        let mut buf = Vec::new();
        let mut offsets = Vec::new();
        while start < batches.len() && offsets.len() < 96 {
            let (name, mesh, inst) = &batches[start];
            let Some(m) = mesh else {
                start += 1;
                continue;
            };
            let n = m.v.len();
            let need = n * 48 + m.f.len() * 4 + 80;
            if m.f.is_empty()
                || inst.is_empty()
                || need > LIMIT
                || name == "river"
                || name.starts_with("w_")
                || name.starts_with("wake_foam_")
            {
                start += 1;
                continue;
            }
            if buf.len() + need > LIMIT {
                break;
            }
            assert_eq!(n, m.n.len());
            assert_eq!(n, m.uv.len());
            let mut a = [0; 5];
            a[0] = append(&mut buf, bytes(&m.v));
            a[1] = append(&mut buf, bytes(&m.n));
            a[2] = append(&mut buf, &[]);
            buf.resize(buf.len() + 16 * n, 0);
            if !crate::pbr::bindings()[name].is_object() {
                for t in buf[a[2] as usize..].chunks_exact_mut(16) {
                    t[..4].copy_from_slice(&1f32.to_ne_bytes());
                    t[12..].copy_from_slice(&1f32.to_ne_bytes());
                }
            }
            a[3] = append(&mut buf, bytes(&m.uv));
            a[4] = append(&mut buf, bytes(&m.f));
            offsets.push((start, a, n as u32, (m.f.len() / 3) as u32));
            start += 1;
        }
        if offsets.is_empty() {
            continue;
        }
        let base = g
            .upload(
                &buf,
                STORE | B::ACCELERATION_STRUCTURE_BUILD_INPUT_READ_ONLY_KHR,
            )
            .addr;
        drop(buf);
        let geometry: Vec<_> = offsets
            .iter()
            .map(|(_, a, n, c)| (triangles(base + a[0], base + a[4], *n), *c))
            .collect();
        *upload += begin.elapsed().as_secs_f64();
        let begin = std::time::Instant::now();
        let blas = g.static_blas(&geometry);
        submissions += 1;
        for ((idx, offsets, _, _), blas) in offsets.into_iter().zip(blas) {
            result[idx] = Some(Packed {
                addresses: offsets.map(|x| base + x),
                blas,
            });
        }
        *build += begin.elapsed().as_secs_f64();
    }
    (result, submissions)
}
