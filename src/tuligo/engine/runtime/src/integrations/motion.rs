// Adapted under MIT from vork/crates/moda-scene/src/blend/steps.rs. See vork.LICENSE and integrations.json.
pub fn ease(u: f64, ease_in: f64, ease_out: f64) -> f64 {
    if ease_in <= 0.0 && ease_out <= 0.0 {
        return u;
    }
    let (x1, x2) = (ease_in, 1.0 - ease_out);
    let bez = |p1: f64, p2: f64, s: f64| {
        let ms = 1.0 - s;
        3.0 * ms * ms * s * p1 + 3.0 * ms * s * s * p2 + s * s * s
    };
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    for _ in 0..60 {
        let mid = (lo + hi) / 2.0;
        if bez(x1, x2, mid) < u {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    bez(0.0, 1.0, (lo + hi) / 2.0)
}
