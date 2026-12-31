//! Nearest-rank percentiles. Ties retain the first original sample index.
pub(super) struct Distribution {
    pub median: f64,
    pub p95: f64,
    pub p99: f64,
    pub max: f64,
    pub slowest: usize,
}
pub(super) fn distribution(samples: &mut [(usize, f64)]) -> Option<Distribution> {
    let n = samples.len();
    if n == 0 {
        return None;
    }
    samples.sort_unstable_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)));
    let (slowest, max) = samples[n - 1];
    Some(Distribution {
        median: (samples[(n - 1) / 2].1 + samples[n / 2].1) * 0.5,
        p95: samples[(n * 95).div_ceil(100) - 1].1,
        p99: samples[(n * 99).div_ceil(100) - 1].1,
        max,
        slowest,
    })
}
