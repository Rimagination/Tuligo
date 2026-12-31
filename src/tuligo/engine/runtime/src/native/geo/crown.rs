//! Shared by the offline baker and the exporter. One model unit = tree height.
use glam::Vec3;

pub struct Card {
    pub origin: Vec3,
    pub right: Vec3,
    pub down: Vec3,
}
pub fn layout(model: usize, lod: usize) -> Vec<Card> {
    let (r, z) = [(0.56, -0.03), (0.66, 0.29)][model];
    let mut cards = Vec::new();
    for axis in 0..3 {
        let (center, right, down, normal) = match axis {
            0 => (Vec3::new(0., 0.5, z), Vec3::X * 2. * r, -Vec3::Y, Vec3::Z),
            1 => (Vec3::new(0., 0.5, z), Vec3::Z * 2. * r, -Vec3::Y, Vec3::X),
            _ => (
                Vec3::new(0., 0.63, z),
                Vec3::X * 2. * r,
                Vec3::Z * 2. * r,
                Vec3::Y,
            ),
        };
        let offsets: &[f32] = match (lod, axis) {
            (0, 2) => &[-0.14, 0.14],
            (0, _) => &[-0.28, 0., 0.28],
            (2, 1) => &[],
            _ => &[0.],
        };
        for d in offsets {
            cards.push(Card {
                origin: center + normal * d * r * 2. - (right + down) * 0.5,
                right,
                down,
            });
        }
    }
    cards
}
pub fn columns(lod: usize) -> u32 {
    if lod == 0 {
        4
    } else {
        2
    }
}
