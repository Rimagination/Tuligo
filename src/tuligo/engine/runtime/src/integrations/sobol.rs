//! Camera-only Rust port of SobolSample and FastOwenScrambler from pbrt-v4,
//! src/pbrt/util/lowdiscrepancy.h, git blob dfa9231979f655bfe150a64dae4d7832af82749f.
//! Copyright (c) 1998-2020 Matt Pharr, Wenzel Jakob, and Greg Humphreys.
//! Apache-2.0. See pbrt.LICENSE. Derive the two base direction vectors here.
//! Tuligo modification: deterministic camera dimensions, independent seeds and
//! pixel-centred offsets. The existing path RNG and guide samples are unchanged.
fn permute(v: u32, seed: u32) -> u32 {
    let mut v = v.reverse_bits();
    v ^= v.wrapping_mul(0x3d20adea);
    v = v.wrapping_add(seed).wrapping_mul((seed >> 16) | 1);
    v ^= v.wrapping_mul(0x05526c56);
    v ^= v.wrapping_mul(0x53a22864);
    v.reverse_bits()
}
pub fn pixel(mut index: u32) -> [f32; 2] {
    let x = index.reverse_bits();
    let mut y = 0;
    let mut dir = 1u32 << 31;
    while index != 0 {
        if index & 1 == 1 {
            y ^= dir;
        }
        dir ^= dir >> 1;
        index >>= 1;
    }
    [permute(x, 0xe3c5067b), permute(y, 0x57a912bf)]
        .map(|v| (v as f32 * (1. / 4294967296.)).min(f32::from_bits(0x3f7fffff)) - 0.5)
}
#[test]
fn every_dyadic_stratum_is_visited_once() {
    for x_bits in 0..=8 {
        let mut bins = [false; 256];
        for i in 0..256 {
            let [x, y] = pixel(i);
            assert!((-0.5..0.5).contains(&x) && (-0.5..0.5).contains(&y));
            let w = 1usize << x_bits;
            let slot =
                ((x + 0.5) * w as f32) as usize + w * ((y + 0.5) * (256 / w) as f32) as usize;
            assert!(!bins[slot]);
            bins[slot] = true;
        }
    }
}
