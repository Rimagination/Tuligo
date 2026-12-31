//! The only owner is the current film job. Never retain previous scene state.
use glam::Vec3;
use serde_json::{json, Value};
use std::time::Instant;

#[derive(Default)]
pub struct Workspace {
    pub normal: Vec<Vec3>,
    pub albedo: Vec<Vec3>,
    pub scratch: Vec<Vec3>,
    pub bright: Vec<Vec3>,
    pub blur: Vec<Vec3>,
    pub rgb: Vec<u16>,
    pub png: crate::parallel_png::Scratch,
}
impl Workspace {
    pub fn bytes(&self) -> usize {
        (self.normal.capacity()
            + self.albedo.capacity()
            + self.scratch.capacity()
            + self.bright.capacity()
            + self.blur.capacity())
            * std::mem::size_of::<Vec3>()
            + self.rgb.capacity() * 2
            + self.png.bytes()
    }
    pub fn trim(&mut self) {
        if self.bytes() > 96 * 1024 * 1024 {
            *self = Self::default();
        }
    }
}

// Timestamps only at stage boundaries. No clocks in pixel loops.
#[derive(Default)]
pub struct Stats {
    start: Option<Instant>,
    marks: Vec<(&'static str, f64)>,
    pub growths: usize,
    pub reused: usize,
}
impl Stats {
    pub fn new(enabled: bool) -> Self {
        Self {
            start: enabled.then(Instant::now),
            ..Self::default()
        }
    }
    pub fn mark(&mut self, stage: &'static str) {
        if let Some(t) = self.start {
            let now = Instant::now();
            self.marks.push((stage, (now - t).as_secs_f64()));
            self.start = Some(now);
        }
    }
    pub fn enabled(&self) -> bool {
        self.start.is_some()
    }
    pub fn png(&mut self, png: &crate::parallel_png::Scratch) {
        if self.enabled() {
            self.marks.push(("png_filter_workers", png.predict_s));
            self.marks.push(("png_deflate_workers", png.deflate_s));
        }
    }
    pub fn begin(&mut self) {
        if self.start.is_some() {
            self.start = Some(Instant::now());
        }
    }
    pub fn buffer<T: Default + Clone>(&mut self, buf: &mut Vec<T>, len: usize) -> Vec<T> {
        let mut out = std::mem::take(buf);
        if out.capacity() < len {
            self.growths += 1;
            out = Vec::with_capacity(len);
        } else {
            self.reused += 1;
        }
        out.resize(len, T::default());
        out
    }
    pub fn report(&self, bytes: usize) -> Option<Value> {
        self.start?;
        let mut stages = json!({});
        for &(k, v) in &self.marks {
            stages[k] = json!(v);
        }
        Some(
            json!({"stages_s":stages,"workspace_bytes":bytes,"image_growths":self.growths,"image_reuses":self.reused}),
        )
    }
}
#[test]
fn scratch_reuses_capacity_and_respects_active_size() {
    let mut s = Stats::new(true);
    let mut v = vec![Vec3::ONE; 50];
    let p = v.as_ptr();
    let next = s.buffer(&mut v, 20);
    assert_eq!(p, next.as_ptr());
    assert_eq!(next.len(), 20);
    assert_eq!(s.reused, 1);
    assert!(Stats::default().report(0).is_none());
}
