use serde_json::Value;
use std::{fs, path::PathBuf, sync::OnceLock};
static SHOT: OnceLock<Value> = OnceLock::new();
static LOOK: OnceLock<(Value, crate::film::Post)> = OnceLock::new();
pub fn shot() -> &'static Value {
    SHOT.get_or_init(|| serde_json::from_slice(&fs::read("shot.json").unwrap()).unwrap())
}
pub fn look() -> &'static Value {
    &first().0
}
pub fn first() -> &'static (Value, crate::film::Post) {
    LOOK.get_or_init(|| {
        crate::film::split(
            serde_json::from_slice(
                &fs::read(std::env::var("AEC_ART").unwrap_or_else(|_| "art.json".to_string()))
                    .unwrap(),
            )
            .unwrap(),
        )
    })
}
pub fn knob(key: &str, default: f32) -> f32 {
    look()[key].as_f64().map(|v| v as f32).unwrap_or(default)
}
pub fn fixed(key: &str) -> f32 {
    shot()[key]
        .as_f64()
        .unwrap_or_else(|| panic!("Missing camera parameter {key}")) as f32
}
pub fn triple(key: &str) -> glam::Vec3 {
    glam::Vec3::from_array(std::array::from_fn(|i| {
        shot()[key][i].as_f64().unwrap() as f32
    }))
}
pub fn library() -> PathBuf {
    PathBuf::from(std::env::var_os("AEC_LIBRARY").expect("AEC_LIBRARY"))
}
// The legacy SDK can supply its own shader build. Standalone jobs have no runtime tree.
pub fn shader(file: &str) -> std::borrow::Cow<'static, [u8]> {
    if let Some(root) = std::env::var_os("AEC_RUNTIME") {
        return fs::read(PathBuf::from(root).join(format!("shaders/{file}.spv")))
            .unwrap()
            .into();
    }
    macro_rules! shaders {
        ($($name:literal),+) => {
            match file {
                $($name => &include_bytes!(concat!("../shaders/", $name, ".spv"))[..],)+
                _ => panic!("Unknown shader {file}"),
            }
        };
    }
    shaders!(
        "accum",
        "any_hit",
        "closest_hit",
        "depth",
        "miss_shadow",
        "miss_sky",
        "raygen",
        "raygen_adaptive",
        "raygen_adaptive_skin",
        "raygen_adaptive_tracked",
        "raygen_batch",
        "raygen_batch_skin",
        "raygen_batch_tracked",
        "raygen_skin"
    )
    .into()
}
