use super::*;
use std::f64::consts::TAU;

pub(super) fn rest(g: &Gait) -> Bones {
    let mut rest = Bones::new();
    let hip_z = g.ankle_height + g.shin + g.thigh;
    let mut add = |key: &str, x, y, z| {
        rest.insert(key.to_owned(), DMat4::from_translation(V::new(x, y, z)));
    };
    for (key, dz) in [
        ("pelvis", 0.),
        ("spine", 0.102),
        ("chest", 0.297),
        ("neck", 0.512),
        ("head", 0.598),
    ] {
        add(key, ANKLE_X, 0., hip_z + dz);
    }
    for (side, s) in [("L", -1.), ("R", 1.)] {
        let y = 0.09 * s;
        add(&format!("thigh.{side}"), ANKLE_X, y, hip_z);
        add(&format!("shin.{side}"), ANKLE_X, y, g.ankle_height + g.shin);
        add(&format!("foot.{side}"), ANKLE_X, y, g.ankle_height);
        add(
            &format!("upper_arm.{side}"),
            ANKLE_X,
            s * 0.194,
            hip_z + 0.449,
        );
        add(&format!("forearm.{side}"), -0.043, s * 0.237, hip_z + 0.150);
        add(&format!("hand.{side}"), 0.024, s * 0.251, hip_z - 0.100);
    }
    rest
}

/// Two-sphere intersection projected onto the knee pole's sagittal plane.
pub(super) fn knee(ankle: V, hip: V, shin: f64, thigh: f64, pole: V) -> Result<V> {
    let d = hip - ankle;
    let length = d.length();
    if length <= (shin - thigh).abs() || length > shin + thigh + 1e-10 {
        return Err(format!("Leg cannot reach the foot target ({length:.5} m)"));
    }
    let axis = d / length;
    let fwd = pole - axis * axis.dot(pole);
    if fwd.length_squared() < 1e-16 {
        return Err("Knee pole parallel to leg".into());
    }
    let a = (length * length + shin * shin - thigh * thigh) / (2. * length);
    Ok(ankle + axis * a + fwd.normalize() * (shin * shin - a * a).max(0.).sqrt())
}

fn joint(q: DQuat, p: V) -> DMat4 {
    DMat4::from_rotation_translation(q, p)
}
fn leg_rotation(from: V, to: V, pole: V) -> DQuat {
    let z = (from - to).normalize();
    let y = z.cross(pole).normalize();
    DQuat::from_mat3(&glam::DMat3::from_cols(y.cross(z), y, z))
}
fn rx(d: f64) -> DQuat {
    DQuat::from_rotation_x(d.to_radians())
}
fn ry(d: f64) -> DQuat {
    DQuat::from_rotation_y(d.to_radians())
}
fn rz(d: f64) -> DQuat {
    DQuat::from_rotation_z(d.to_radians())
}

// Each upper-body position follows its parent, but rotations are solved in
// world space. This keeps the head level as the pelvis tilts and shoulders turn.
fn upper_body(g: &Gait, rest: &Bones, pose: &mut Bones, phase: f64) {
    let drive = (phase - 0.12).cos();
    let sway = (phase + 0.17).sin();
    let breath = (phase * 2. - 0.42).sin();
    let mut add = |name: &str, parent: &str, q: DQuat| {
        let offset = (rest[name].w_axis - rest[parent].w_axis).truncate();
        let position = pose[parent].transform_point3(offset);
        pose.insert(name.into(), joint(q, position));
    };
    add(
        "spine",
        "pelvis",
        rz(1.5 * drive) * ry(3.2 + 0.7 * breath) * rx(-0.9 * sway),
    );
    add(
        "chest",
        "spine",
        rz(-6.4 * drive) * ry(3.7 + 0.6 * breath) * rx(-1.9 * sway),
    );
    add(
        "neck",
        "chest",
        rz(-1.7 * drive) * ry(1.1 - 0.6 * breath) * rx(-0.6 * sway),
    );
    add(
        "head",
        "neck",
        rz(-0.8 * drive) * ry(0.9 - 0.48 * breath) * rx(-0.28 * sway),
    );
    for (side, s) in [("L", -1.), ("R", 1.)] {
        let arm = format!("upper_arm.{side}");
        let forearm = format!("forearm.{side}");
        let hand = format!("hand.{side}");
        // The arm opposite the leading heel is forward. Elbow and wrist lag
        // the shoulder, with more elbow flexion as the hand approaches the front.
        let swing = -s * g.swing * (phase - 0.11).cos();
        let flex = -s * (phase - 0.38).cos();
        let shoulder =
            rz(-3.8 * drive) * DQuat::from_rotation_y(swing) * rx(s * (1.3 + 0.65 * flex));
        let fore = shoulder * ry(-3.4 + 6.5 * flex + 2.3 * s * sway);
        add(&arm, "chest", shoulder);
        add(&forearm, &arm, fore);
        add(
            &hand,
            &forearm,
            fore * ry(1.5 + 2.3 * s * (phase - 0.7).sin()) * rz(s * 3.),
        );
    }
}

pub(super) fn frame(g: &Gait, rest: &Bones, t: f64) -> Result<(Bones, [Foot; 2], f64)> {
    let contacts::Support {
        mut pelvis,
        feet,
        phase,
    } = contacts::sample(g, t)?;
    // Preserve the hip separation under rotation. Fit both phase offsets
    // together so an irregular stride cannot shear the pelvic girdle.
    let hip_offset = |p: f64| {
        if g.transfer {
            (
                0.016 * (TAU * (p + 0.038)).cos(),
                0.0048 * (TAU * (p - 0.04)).sin(),
            )
        } else {
            (0.038 * (TAU * p).cos(), -0.006 * (TAU * p).cos())
        }
    };
    let (lx, lz) = hip_offset(feet[0].phase);
    let (rx, rz) = hip_offset(feet[1].phase);
    let tilt = ((rz - lz) / 0.18).asin();
    let yaw = ((lx - rx) / (0.18 * tilt.cos())).asin();
    let pelvis_q = DQuat::from_rotation_z(yaw) * DQuat::from_rotation_x(tilt);
    let offsets = [-0.09, 0.09].map(|y| pelvis_q * V::Y * y);
    let mut drop = 0f64;
    if g.transfer {
        // Compute one correction for both legs before solving either knee.
        let radius = g.shin + g.thigh - 0.0018;
        for (offset, f) in offsets.iter().zip(&feet) {
            let d = pelvis + *offset - f.ankle;
            let dz2 = radius * radius - d.truncate().length_squared();
            if dz2 < 0. {
                return Err("Stride exceeds horizontal reach".into());
            }
            drop = drop.max(d.z - dz2.sqrt());
        }
        if drop > 0.3 * (g.shin + g.thigh) {
            return Err("Stride needs excessive hip lowering".into());
        }
        pelvis.z -= drop;
    }
    let mut pose = Bones::from([("pelvis".into(), joint(pelvis_q, pelvis))]);
    for (i, side) in SIDES.iter().enumerate() {
        let hip = pelvis + offsets[i];
        let ankle = feet[i].ankle;
        let pole = V::new(1., if i == 0 { -0.086 } else { 0.086 }, 0.);
        let knee = knee(ankle, hip, g.shin, g.thigh, pole)?;
        pose.insert(
            format!("thigh.{side}"),
            joint(leg_rotation(hip, knee, pole), hip),
        );
        pose.insert(
            format!("shin.{side}"),
            joint(leg_rotation(knee, ankle, pole), knee),
        );
        pose.insert(format!("foot.{side}"), joint(feet[i].rotation, ankle));
    }
    upper_body(g, rest, &mut pose, phase);
    Ok((pose, feet, drop))
}
