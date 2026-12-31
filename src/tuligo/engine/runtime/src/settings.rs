use serde_json::Value;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{fs, path::PathBuf, sync::OnceLock};

// The SDK borrows settings for 'static. Keep only the immutable JSON and
// post settings until worker exit. All scene/film tasks join before select.
#[derive(Default)]
struct Project {
    shot: OnceLock<Value>,
    look: OnceLock<(Value, crate::film::Post)>,
    bindings: OnceLock<Value>,
}
static PROJECTS: OnceLock<Vec<Project>> = OnceLock::new();
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
pub const MAX_PROJECTS: usize = 64;
pub fn select(index: usize, count: usize) {
    assert!(index < count && count <= MAX_PROJECTS);
    let slots = PROJECTS.get_or_init(|| (0..count).map(|_| Project::default()).collect());
    assert_eq!(slots.len(), count);
    ACTIVE.store(index, Ordering::Release);
}
fn current() -> &'static Project {
    let slots = PROJECTS.get_or_init(|| vec![Project::default()]);
    &slots[ACTIVE.load(Ordering::Acquire)]
}
pub fn multiple() -> bool {
    PROJECTS.get().is_some_and(|slots| slots.len() > 1)
}
pub fn bindings() -> &'static Value {
    current().bindings.get_or_init(|| {
        std::env::var_os("AEC_PBR")
            .map(|path| serde_json::from_slice(&fs::read(path).unwrap()).unwrap())
            .unwrap_or(Value::Null)
    })
}
pub fn shot() -> &'static Value {
    current()
        .shot
        .get_or_init(|| serde_json::from_slice(&fs::read("shot.json").unwrap()).unwrap())
}
pub fn look() -> &'static Value {
    &first().0
}
pub fn first() -> &'static (Value, crate::film::Post) {
    current().look.get_or_init(|| {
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
