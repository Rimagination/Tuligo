#[cfg(feature = "fit")]
mod fit;
#[cfg(feature = "fit")]
mod landmarks;
mod mesh;
mod shape;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(String::as_str) {
        #[cfg(feature="fit")]
        Some("fit") if a.len()==5 => fit::run(a[2].as_ref(),a[3].as_ref(),a[4].as_ref()),
        Some("apply"|"lite") if (5..=6).contains(&a.len())=>{
            let gain=a.get(5).map(|s|s.parse()).transpose()?.unwrap_or(1.);
            mesh::apply(a[2].as_ref(),a[3].as_ref(),a[4].as_ref(),gain,a[1]=="lite")
        }
        _=>Err("apply|lite BASE.glb SHAPE.json OUTPUT.glb [strength] (fit feature: fit MODEL_DIR YAN_INPUT OUTPUT)".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;
    use serde_json::json;

    #[test]
    fn zero_gain_preserves_points_and_eye_openings_are_protected() {
        let profile = json!({"format":"gnm68-mm-v1","points":vec![[0.;3];68]});
        let input = Vec3::new(0.081, -0.116, 0.);
        let eye = Vec3::new(0.09, 0.002, -0.032);
        let neutral = shape::Cage::new(&profile, 0.).unwrap();
        let active = shape::Cage::new(&profile, 1.).unwrap();
        assert_eq!(neutral.deform(input, Vec3::X, None).0, input);
        assert_eq!(active.deform(eye, Vec3::X, None).0, eye);
        let (p, n, t) = active.deform(input, Vec3::X, Some(Vec3::Y));
        assert_ne!(p, input);
        assert!(n.is_normalized() && t.unwrap().dot(n).abs() < 1e-5);
        assert!(shape::Cage::new(&profile, f32::NAN).is_err());
    }
}
