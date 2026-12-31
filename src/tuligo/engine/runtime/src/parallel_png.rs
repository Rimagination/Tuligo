//! Deterministic RGB PNG for the two native hot paths. Each strip starts
//! with an empty DEFLATE dictionary; sync flush ends on a byte boundary.
//! PNG row prediction continues across strip boundaries.
use flate2::{Compress, Compression, FlushCompress, Status};
use rayon::prelude::*;
use std::io::{self, Write};

fn chunk(out: &mut impl Write, tag: &[u8; 4], data: &[u8]) -> io::Result<()> {
    let mut crc = crc32fast::Hasher::new();
    crc.update(tag);
    crc.update(data);
    out.write_all(&(data.len() as u32).to_be_bytes())?;
    out.write_all(tag)?;
    out.write_all(data)?;
    out.write_all(&crc.finalize().to_be_bytes())
}

fn adler_append(first: u32, next: u32, n: usize) -> u32 {
    const M: u64 = 65521;
    let a = u64::from(first & 65535);
    let b = u64::from(first >> 16);
    let x = (a + M - 1 + u64::from(next & 65535)) % M;
    let y = (b + u64::from(next >> 16) + (n as u64 % M) * (a + M - 1)) % M;
    ((y << 16) | x) as u32
}

#[inline]
fn predict(left: u8, up: u8, corner: u8) -> u8 {
    let a = up as i16 - corner as i16;
    let b = left as i16 - corner as i16;
    let (da, db, dc) = (a.abs(), b.abs(), (a + b).abs());
    if da <= db && da <= dc {
        left
    } else if db <= dc {
        up
    } else {
        corner
    }
}

#[derive(Default)]
struct Strip {
    raw: Vec<u8>,
    current: Vec<u8>,
    packed: Vec<u8>,
    checksum: u32,
    predict_s: f64,
    deflate_s: f64,
}
#[derive(Default)]
pub(crate) struct Scratch {
    buffers: Vec<Strip>,
    pub measure: bool,
    pub predict_s: f64,
    pub deflate_s: f64,
}
impl Scratch {
    pub(crate) fn bytes(&self) -> usize {
        self.buffers
            .iter()
            .map(|s| s.raw.capacity() + s.current.capacity() + s.packed.capacity())
            .sum()
    }
}
fn encode(
    scratch: &mut Scratch,
    out: &mut impl Write,
    w: usize,
    h: usize,
    depth: u8,
    compact: bool,
    row: impl Fn(usize, &mut [u8]) + Sync,
) -> io::Result<()> {
    let stride = if depth == 8 { 3 } else { 6 };
    let bytes = w * stride;
    let mut header = [0; 13];
    header[..4].copy_from_slice(&(w as u32).to_be_bytes());
    header[4..8].copy_from_slice(&(h as u32).to_be_bytes());
    header[8] = depth;
    header[9] = 2;
    out.write_all(b"\x89PNG\r\n\x1a\n")?;
    chunk(out, b"IHDR", &header)?;
    chunk(out, b"IDAT", &[0x78, 0x9c])?;
    let height = ((if compact { 512 * 1024 } else { 192 * 1024 }) / (bytes + 1)).max(1);
    let strips = h.div_ceil(height);
    let mut adler = 1u32;
    let measure = scratch.measure;
    scratch.predict_s = 0.;
    scratch.deflate_s = 0.;
    // Limit live compressed data for 4K atlases and 8K film.
    for start in (0..strips).step_by(32) {
        let count = (strips - start).min(32);
        if scratch.buffers.len() < count {
            scratch.buffers.resize_with(count, Strip::default);
        }
        let group = &mut scratch.buffers[..count];
        group
            .par_iter_mut()
            .enumerate()
            .with_max_len(1)
            .try_for_each(|(index, strip)| -> io::Result<()> {
                let t = measure.then(std::time::Instant::now);
                let i = start + index;
                let y0 = i * height;
                let rows = (h - y0).min(height);
                let raw = &mut strip.raw;
                raw.resize((bytes + 1) * rows, 0);
                let mut previous = vec![0; if compact { bytes } else { 0 }];
                if compact && y0 > 0 {
                    row(y0 - 1, &mut previous);
                }
                let mut current = std::mem::take(&mut strip.current);
                current.resize(bytes, 0);
                for (dy, line) in raw.chunks_exact_mut(bytes + 1).enumerate() {
                    row(y0 + dy, &mut current);
                    if compact {
                        line[0] = 4;
                        for k in 0..stride {
                            line[k + 1] = current[k].wrapping_sub(previous[k]);
                        }
                        for k in stride..bytes {
                            line[k + 1] = current[k].wrapping_sub(predict(
                                current[k - stride],
                                previous[k],
                                previous[k - stride],
                            ));
                        }
                        std::mem::swap(&mut current, &mut previous);
                    } else {
                        line[0] = 1;
                        line[1..=stride].copy_from_slice(&current[..stride]);
                        for k in stride..bytes {
                            line[k + 1] = current[k].wrapping_sub(current[k - stride]);
                        }
                    }
                }
                if let Some(t) = t {
                    strip.predict_s = t.elapsed().as_secs_f64();
                }
                let last = i + 1 == strips;
                let level = if compact {
                    Compression::new(6)
                } else {
                    Compression::fast()
                };
                let mut deflate = Compress::new(level, false);
                strip.current = current;
                let packed = &mut strip.packed;
                packed.clear();
                packed.reserve(raw.len() + raw.len() / 8 + 65536);
                let flush = if last {
                    FlushCompress::Finish
                } else {
                    FlushCompress::Sync
                };
                let status = deflate
                    .compress_vec(raw, packed, flush)
                    .map_err(io::Error::other)?;
                if deflate.total_in() != raw.len() as u64
                    || packed.len() == packed.capacity()
                    || (last && status != Status::StreamEnd)
                    || (!last && !packed.ends_with(&[0, 0, 255, 255]))
                {
                    return Err(io::Error::other("incomplete PNG strip"));
                }
                strip.checksum = adler2::adler32_slice(raw);
                if let Some(t) = t {
                    strip.deflate_s = t.elapsed().as_secs_f64() - strip.predict_s;
                }
                Ok(())
            })?;
        for strip in group {
            if measure {
                scratch.predict_s += strip.predict_s;
                scratch.deflate_s += strip.deflate_s;
            }
            adler = adler_append(adler, strip.checksum, strip.raw.len());
            chunk(out, b"IDAT", &strip.packed)?;
        }
    }
    chunk(out, b"IDAT", &adler.to_be_bytes())?;
    chunk(out, b"IEND", &[])
}
pub(crate) fn atlas<T: Sync>(
    pixels: &[T],
    size: usize,
    compact: bool,
    key: fn(&T) -> [u8; 3],
) -> io::Result<Vec<u8>> {
    assert_eq!(pixels.len(), size * size);
    let mut out = Vec::new();
    encode(
        &mut Scratch::default(),
        &mut out,
        size,
        size,
        8,
        compact,
        |y, line| {
            for (p, t) in line.chunks_exact_mut(3).zip(&pixels[y * size..]) {
                p.copy_from_slice(&key(t));
            }
        },
    )?;
    Ok(out)
}
pub(crate) fn film_cached(
    out: &mut impl Write,
    w: usize,
    h: usize,
    pixels: &[u16],
    scratch: &mut Scratch,
) -> io::Result<()> {
    assert_eq!(pixels.len(), 3 * w * h);
    encode(scratch, out, w, h, 16, false, |y, line| {
        for (p, v) in line.chunks_exact_mut(2).zip(&pixels[y * w * 3..]) {
            p.copy_from_slice(&v.to_be_bytes());
        }
    })
}
#[test]
fn round_trip_across_odd_strip_boundaries() {
    let mut scratch = Scratch::default();
    for size in [1usize, 17, 513, 31, 513] {
        let image = (0..size * size)
            .map(|i| [(i * 53) as u8, (i >> 7) as u8, (i * i + 17) as u8])
            .collect::<Vec<_>>();
        for compact in [false, true] {
            let bytes = atlas(&image, size, compact, |p| *p).unwrap();
            assert_eq!(
                image::load_from_memory(&bytes)
                    .unwrap()
                    .into_rgb8()
                    .as_raw()
                    .as_slice(),
                image.as_flattened()
            );
        }
        let p = (0..size * size * 3)
            .map(|i| (i * 31337) as u16)
            .collect::<Vec<_>>();
        let mut bytes = vec![];
        film_cached(&mut bytes, size, size, &p, &mut scratch).unwrap();
        let mut fresh = vec![];
        film_cached(&mut fresh, size, size, &p, &mut Scratch::default()).unwrap();
        assert_eq!(fresh, bytes);
        assert_eq!(
            image::load_from_memory(&bytes)
                .unwrap()
                .into_rgb16()
                .into_raw(),
            p
        );
    }
}
