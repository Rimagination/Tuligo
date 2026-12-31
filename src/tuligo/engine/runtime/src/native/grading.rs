//! Use the same tetrahedral display transform as the standalone filmgrade tool.
#[path = "../bin/filmgrade.rs"]
mod filmgrade;
use super::*;
use glam::Vec3;
use rayon::prelude::*;
const N: usize = 49;
pub(super) struct Grade {
    table: Vec<Vec3>,
    reveal: Option<[usize; 2]>,
}
impl Grade {
    pub(super) fn new(spec: &Value) -> Result<Self> {
        let mut spec = spec.clone();
        let ramp = spec
            .as_object_mut()
            .ok_or("Expected grade settings")?
            .remove("reveal_frames");
        let reveal: Option<[usize; 2]> = ramp
            .map(serde_json::from_value)
            .transpose()
            .map_err(error)?;
        if reveal.is_some_and(|[start, end]| start >= end) {
            return Err("Expected increasing reveal_frames".into());
        }
        Ok(Self {
            table: filmgrade::Look::load(&spec)?.lattice(N),
            reveal,
        })
    }
    pub(super) fn validate(&self, frames: usize) -> Result<()> {
        if self.reveal.is_some_and(|[_, end]| end >= frames) {
            return Err("Grade reveal must finish inside its clip".into());
        }
        Ok(())
    }
    fn blend(&self, frame: usize, x: f32) -> f32 {
        let Some([a, b]) = self.reveal else { return 1. };
        let t = (frame.saturating_sub(a) as f32 / (b - a) as f32).min(1.);
        let t = t * t * (3. - 2. * t);
        let v = ((t * 1.08 - x) / 0.08).clamp(0., 1.);
        v * v * (3. - 2. * v)
    }
    pub(super) fn apply(
        &self,
        dir: &Path,
        count: usize,
        full: usize,
        selected: Option<&[usize]>,
    ) -> Result<()> {
        self.validate(full)?;
        for i in 0..count {
            let frame = selected.map_or(i, |ids| ids[i]);
            if self.reveal.is_some_and(|[start, _]| frame <= start) {
                continue;
            }
            let file = dir.join(format!("{i:06}.png"));
            let mut img = image::open(&file).map_err(error)?.into_rgb16();
            let w = img.width() as usize;
            img.as_mut().par_chunks_mut(w * 3).for_each(|row| {
                for (x, p) in row.chunks_exact_mut(3).enumerate() {
                    let mix = self.blend(frame, (x as f32 + 0.5) / w as f32);
                    if mix > 0. {
                        let original = Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32) / 65535.;
                        let display = filmgrade::sample(&self.table, N, original);
                        p.copy_from_slice(
                            &original
                                .lerp(display, mix)
                                .to_array()
                                .map(|v| (v * 65535.).round() as u16),
                        );
                    }
                }
            });
            img.save(file).map_err(error)?;
        }
        Ok(())
    }
}
#[test]
fn reveal_is_bounded_and_frame_based() {
    let g = Grade::new(&json!({"reveal_frames":[2,6],"cool":0.35})).unwrap();
    assert!(g.validate(6).is_err());
    assert_eq!(g.blend(2, 0.), 0.);
    assert!(g.blend(4, 0.1) > g.blend(4, 0.9));
    assert_eq!(g.blend(6, 1.), 1.);
}
