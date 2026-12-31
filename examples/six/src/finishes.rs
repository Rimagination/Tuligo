use super::*;

// Texture colors in the native baker use sRGB, unlike linear GLB factors.
pub fn apply(name: &str, job: &mut Value) {
    let art = &mut job["art"];
    let mut maps = json!({});
    let mut add = |slot: &str,
                   finish: &str,
                   color: P,
                   tile: f64,
                   cells: u32,
                   rough: f64,
                   variation: f64,
                   relief: f64| {
        maps[slot] = json!({"tile_m":tile,"generate":{
        "size":[512,512],"seed":17,"cells":cells,"finish":finish,"color":color,
        "roughness":rough,"variation":variation,"relief":relief,"pores":0.19
        }});
    };
    match name {
        "panda" => {
            for (slot, color) in [
                ("Fur", [0.868, 0.383, 0.162]),
                ("Cream", [0.974, 0.881, 0.731]),
                ("Bean", [0.324, 0.152, 0.104]),
                ("Rufous", [0.635, 0.208, 0.084]),
                ("Lagoon", [0.023, 0.493, 0.561]),
            ] {
                add(slot, "linen", color, 0.456, 13, 0.874, 0.412, 0.012);
            }
        }
        "radio" => {
            add(
                "Cabinet",
                "walnut",
                [0.592, 0.304, 0.123],
                2.23,
                9,
                0.371,
                0.391,
                0.006,
            );
            add(
                "Bakelite",
                "walnut",
                [0.466, 0.242, 0.098],
                1.26,
                13,
                0.371,
                0.324,
                0.006,
            );
            art["materials"] = json!({"Enamel":{"coat_f0":0.062,"coat_roughness":0.058}});
        }
        "villa" => {
            add(
                "Plaster",
                "stoneware",
                [0.915, 0.869, 0.769],
                2.05,
                12,
                0.755,
                0.157,
                0.006,
            );
            add(
                "Stone",
                "stoneware",
                [0.711, 0.627, 0.529],
                2.28,
                14,
                0.771,
                0.261,
                0.012,
            );
            add(
                "Cedar",
                "walnut_axial",
                [0.629, 0.341, 0.172],
                2.41,
                13,
                0.469,
                0.32,
                0.009,
            );
            art["materials"] = json!({"Window":{"coat_f0":0.12,"coat_roughness":0.026,"panel_warp":0.002},
 "Pool":{"ripples":true,"uv_scale":0.93,"water_layer":{"ior":1.333,"extinction_per_m":[3.4,1.1,0.4],"scatter":[0.004,0.03,0.026]}}});
            art["wave"] = json!(0.72);
        }
        "watch" => {
            art["materials"] =
                json!({"Dial":{"coat_f0":0.075,"coat_roughness":0.08},"Ruby":{"coat_f0":0.18}});
        }
        "valley" => {
            for (slot, color) in [
                ("Rock", [0.564, 0.664, 0.717]),
                ("Slate", [0.339, 0.489, 0.517]),
                ("Sand", [0.882, 0.739, 0.513]),
                ("Field", [0.665, 0.779, 0.345]),
                ("Snow", [0.961, 0.983, 1.]),
            ] {
                add(slot, "stoneware", color, 0.734, 19, 0.861, 0.37, 0.03);
            }
            art["materials"] = json!({"Stream":{"ripples":true,"uv_scale":2.7}});
        }
        "plane" => {
            add(
                "Prop",
                "walnut",
                [0.503, 0.213, 0.057],
                1.66,
                11,
                0.338,
                0.492,
                0.018,
            );
            art["materials"] = json!({"Yellow":{"coat_f0":0.105,"coat_roughness":0.047},"Red":{"coat_f0":0.137,"coat_roughness":0.046}});
        }
        "guitar" => {
            add(
                "Spruce",
                "walnut",
                [0.752, 0.39, 0.129],
                2.71,
                12,
                0.454,
                0.327,
                0.003,
            );
            add(
                "Rosewood",
                "walnut",
                [0.475, 0.211, 0.111],
                1.768,
                9,
                0.26,
                0.426,
                0.003,
            );
            art["materials"] = json!({"Spruce":{"coat_f0":0.028,"coat_roughness":0.186}});
        }
        "flacon" => {
            add(
                "Celadon",
                "glaze",
                [0.032, 0.558, 0.532],
                1.26,
                11,
                0.152,
                0.153,
                0.0015,
            );
            art["materials"] = json!({"Celadon":{"coat_f0":0.066,"coat_roughness":0.052}});
        }
        _ => unreachable!(),
    }
    if !maps.as_object().unwrap().is_empty() {
        art["pbr"] = maps;
    }
    art["microcontrast"] = json!(0.24);
}

// Keep the model, camera, lighting and eye highlights fixed across all finishes.
pub fn samples(output: &std::path::Path) -> std::io::Result<()> {
    let mut paths = vec![];
    for name in ["linen", "walnut", "celadon", "clay", "copper", "silver"] {
        let mut job = panda::scene();
        job["views"].as_array_mut().unwrap().truncate(1);
        let v = &mut job["views"][0];
        v["width"] = json!(960);
        v["height"] = json!(720);
        v["spp"] = json!(96);
        job["art"]["studio_set"]["floor_rgb"] = json!([0.396, 0.381, 0.344]);
        job["art"]["microcontrast"] = json!(0.24);
        if name == "linen" {
            apply("panda", &mut job);
        } else {
            let (finish, base, rough, metal, tile, variation, relief) = match name {
                "walnut" => (
                    "walnut",
                    [0.61, 0.337, 0.173],
                    0.344,
                    0.,
                    2.34,
                    0.393,
                    0.008,
                ),
                "celadon" => (
                    "glaze",
                    [0.215, 0.675, 0.637],
                    0.149,
                    0.,
                    0.53,
                    0.123,
                    0.002,
                ),
                "clay" => (
                    "stoneware",
                    [0.872, 0.631, 0.451],
                    0.882,
                    0.,
                    0.764,
                    0.287,
                    0.009,
                ),
                "copper" => (
                    "plain",
                    [0.963, 0.666, 0.437],
                    0.222,
                    0.964,
                    1.,
                    0.037,
                    0.0005,
                ),
                "silver" => (
                    "plain",
                    [0.83, 0.874, 0.939],
                    0.107,
                    0.981,
                    1.,
                    0.01,
                    0.00015,
                ),
                _ => unreachable!(),
            };
            for (slot, gain) in [
                ("Fur", 1.),
                ("Bean", 0.67),
                ("Cream", 1.21),
                ("Rufous", 0.828),
                ("Lagoon", 0.816),
                ("Pink", 1.06),
                ("Leaf", 0.895),
            ] {
                let color = base.map(|x: f64| (x * gain).min(1.));
                job["art"]["pbr"][slot] = json!({"tile_m":tile,"generate":{
                "finish":finish,"size":[256,256],"color":color,"metallic":metal,"variation":variation,
                "relief":relief,"roughness":rough,"cells":10,"seed":42,"pores":if name=="clay" {0.384}else{0.035}
                }});
            }
        }
        let file = format!("sample-{name}.json");
        fs::write(output.join(&file), serde_json::to_vec_pretty(&job)?)?;
        paths.push(file);
    }
    fs::write(
        output.join("materials.json"),
        serde_json::to_vec_pretty(&json!({"projects":paths}))?,
    )
}
