//! Stateless plan validation and sampling. Does not initialize a GPU or run scripts.
pub(crate) mod brush;
pub(crate) mod grid;
pub(crate) mod motion;
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn samples(spec: &Value, remaining: &mut usize) -> Result<Vec<f64>, String> {
    let values = spec
        .as_array()
        .filter(|x| x.len() == 3)
        .ok_or("Expected [frames, ease_in, ease_out]")?;
    let n = values[0]
        .as_u64()
        .filter(|&n| n > 0 && n <= *remaining as u64)
        .ok_or("Invalid motion length")? as usize;
    *remaining -= n;
    let scalar = |v: &Value| {
        v.as_f64()
            .filter(|n| (0.0..=1.0).contains(n))
            .ok_or("Vork easing requires values in 0..1")
    };
    let (a, b) = (scalar(&values[1])?, scalar(&values[2])?);
    let mut weights = Vec::with_capacity(n);
    weights.push(0.0); // shared endpoints must match exactly for cached frames
    weights.extend((1..n).map(|i| motion::ease(i as f64 / n as f64, a, b)));
    Ok(weights)
}

pub fn compile() -> Result<(), String> {
    let plan: Value =
        serde_json::from_reader(std::io::stdin().lock()).map_err(|e| e.to_string())?;
    let mut ops = BTreeMap::new();
    for (part, stack) in plan["stacks"].as_object().ok_or("Expected stacks")? {
        ops.insert(
            part,
            crate::forge::check_stack(stack).map_err(|e| format!("{part}: {e}"))?,
        );
    }
    let mut remaining = 100_000;
    let mut motion = Vec::new();
    for segment in plan["segments"].as_array().ok_or("Expected segments")? {
        motion.push(samples(segment, &mut remaining)?);
    }
    println!("{}", json!({"stacks":ops,"segments":motion}));
    Ok(())
}

#[test]
fn easing_preserves_cuts_and_bounds() {
    let mut n = 8;
    let w = samples(&json!([8, 0.9, 0.1]), &mut n).unwrap();
    assert_eq!(w[0], 0.0);
    assert!(w.windows(2).all(|p| p[0] < p[1]) && w[4] < 0.5 && w[7] < 1.0);
    assert!(samples(&json!([1, 0, 1]), &mut n).is_err());
    assert!(samples(&json!([1, -1, 1]), &mut 8).is_err());
}
