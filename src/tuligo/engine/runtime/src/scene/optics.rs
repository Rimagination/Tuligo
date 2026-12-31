//! Optical layer parameters live in unused uint lanes of the existing
//! material ABI. See optical_layers.slangi. Volume walks share four lanes
//! with the shallow-water model, so the frontend rejects their combination.
use serde_json::Value;

pub(crate) fn encode(slot: &Value, scale: f32, data: &mut [u32; 64]) -> Result<(), String> {
    let kinds = ["coat_f0", "leaf_transmission", "water_layer"];
    let mut selected = kinds.iter().filter(|k| slot.get(**k).is_some());
    let Some(&kind) = selected.next() else {
        return Ok(());
    };
    if selected.next().is_some() || slot.get("transmission").is_some() {
        return Err("Choose one of coat_f0, leaf_transmission, water_layer or transmission".into());
    }
    let number = |v: &Value, key: &str, default: f32, lo: f32, hi: f32| -> Result<f32, String> {
        let Some(value) = v.get(key) else {
            return Ok(default);
        };
        let x = value
            .as_f64()
            .ok_or_else(|| format!("Expected numeric {key}"))? as f32;
        if !(lo..=hi).contains(&x) {
            return Err(format!("{key} must be in {lo}..={hi}"));
        }
        Ok(x)
    };
    match kind {
        "coat_f0" => {
            let f = number(slot, kind, 0., 0., 1.)?;
            if f > 0. {
                data[50] = 1;
            }
            data[51] = f.to_bits();
            data[62] = number(slot, "coat_roughness", 0.045, 0., 1.)?.to_bits();
            data[63] = number(slot, "panel_warp", 0., 0., 0.1)?.to_bits();
        }
        "leaf_transmission" => {
            let f = number(slot, kind, 0., 0., 1.)?;
            if f > 0. {
                data[50] = 2;
            }
            data[51] = f.to_bits();
        }
        "water_layer" => {
            let spec = &slot[kind];
            if !spec.is_object() || slot.get("cutoff").is_some() {
                return Err("Expected a water_layer object without alpha cutoff".into());
            }
            let rgb = |key: &str| -> Result<[f32; 3], String> {
                let v: [f32; 3] = serde_json::from_value(spec[key].clone())
                    .map_err(|_| format!("Expected three numbers for {key}"))?;
                if !v
                    .iter()
                    .all(|x| x.is_finite() && (0.0..=10000.0).contains(x))
                {
                    return Err(format!("Invalid {key}"));
                }
                Ok(v)
            };
            // A water proxy is one interface, even when the GLB specifies
            // alpha blend. Shadow queries ignore this non-opaque boundary.
            data[7] = 3;
            data[9] = number(spec, "ior", 1.333, 1., 3.)?.to_bits();
            data[50] = 3;
            for (lane, value) in [26, 27, 38].into_iter().zip(rgb("extinction_per_m")?) {
                let attenuation = value / scale;
                if !attenuation.is_finite() || attenuation < 0. {
                    return Err("Invalid water scale".into());
                }
                data[lane] = attenuation.to_bits();
            }
            for (lane, value) in [39, 62, 63].into_iter().zip(rgb("scatter")?) {
                data[lane] = value.to_bits();
            }
        }
        _ => unreachable!(),
    }
    Ok(())
}

#[test]
fn layer_tags_and_world_units() {
    use serde_json::json;
    let mut data = [0; 64];
    encode(&json!({"coat_f0":0.13}), 0.1, &mut data).unwrap();
    assert_eq!(data[50], 1);
    assert_eq!(f32::from_bits(data[51]), 0.13);
    let spec = json!({"water_layer":{"extinction_per_m":[1,2,3],"scatter":[0,0.02,0.04]}});
    encode(&spec, 0.1, &mut data).unwrap();
    assert_eq!((data[50], data[7]), (3, 3));
    assert_eq!(f32::from_bits(data[27]), 20.);
    assert_eq!(f32::from_bits(data[63]), 0.04);
    for invalid in [
        json!({"coat_f0":0.5,"leaf_transmission":0.2}),
        json!({"leaf_transmission":1.1}),
        json!({"water_layer":{"extinction_per_m":[0,1,-1],"scatter":[0,0,0]}}),
    ] {
        assert!(encode(&invalid, 1., &mut data).is_err());
    }
}
