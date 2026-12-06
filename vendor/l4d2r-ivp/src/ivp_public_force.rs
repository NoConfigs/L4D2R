//! Ordinary public 100971e0/100972b0/100973b0 numeric writes.
//! Wake/registry ownership and conditional speed caps belong to the caller.
use crate::ivp_joint_apply::Body;
use bevy::prelude::Vec3;

#[derive(Clone, Copy, Debug)]
pub enum Force {
    Center(Vec3),
    Offset { force: Vec3, point: Vec3 },
    Torque(Vec3),
}
fn convert(v: Vec3, factor: f32) -> [f32; 3] {
    [v.x * factor, -(v.z * factor), v.y * factor]
}
fn local(body: &Body, v: [f32; 3]) -> [f32; 3] {
    let r = body.current.rotation.transpose().to_cols_array();
    std::array::from_fn(|i| (r[3+i] * v[1] + r[i] * v[0]) + r[6+i] * v[2])
}
pub fn validate(force: Force) -> Result<(), &'static str> {
    let valid = match force {
        Force::Center(v) | Force::Torque(v) => v.is_finite(),
        Force::Offset { force, point } => force.is_finite() && point.is_finite(),
    };
    if valid { Ok(()) } else { Err("invalid public force vector") }
}
pub fn add(body: &mut Body, force: Force) -> Result<(), &'static str> {
    validate(force)?;
    let mut next = *body;
    match force {
        Force::Center(v) => {
            let delta = convert(v, f32::from_bits(0x3cd013a9)).map(|x| x * next.inverse[3]);
            next.pending_linear[0] = next.pending_linear[0] + delta[0];
            next.pending_linear[1] = delta[1] + next.pending_linear[1];
            next.pending_linear[2] = delta[2] + next.pending_linear[2];
        }
        Force::Offset { force, point } => {
            let force = convert(force, f32::from_bits(0x3cd013a9));
            let point = convert(point, f32::from_bits(0x3cd013a9));
            let origin = next.current.position.to_array();
            let p: [f32;3] = std::array::from_fn(|i| point[i] - origin[i]);
            let cross = [p[1]*force[2]-p[2]*force[1], p[2]*force[0]-p[0]*force[2], p[0]*force[1]-p[1]*force[0]];
            let torque = local(&next, cross);
            for i in 0..3 {
                next.pending_angular[i] = next.pending_angular[i] + next.inverse[i] * torque[i];
                next.pending_linear[i] = force[i] * next.inverse[3] + next.pending_linear[i];
            }
        }
        Force::Torque(v) => {
            let torque = local(&next, convert(v, f32::from_bits(0x3c8efa35)));
            for i in 0..3 {
                next.pending_angular[i] = (next.inverse[i] * torque[i]) * 1.0 + next.pending_angular[i];
            }
        }
    }
    if !next.pending_linear.into_iter().chain(next.pending_angular).all(f32::is_finite) {
        return Err("public force overflow");
    }
    *body = next;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn center_force_preserves_angular_signed_zero_and_rejects_overflow_atomically() {
        let fixture: serde_json::Value = serde_json::from_str(&crate::native_fixture("native-ivp-group-apply.json")).unwrap();
        let mut body = crate::ivp_joint_apply::tests::body(&fixture["cases"][0]["samples"][0]["input"]);
        body.pending_angular = [-0.0, 0.0, -0.0, 1.0];
        let angular = body.pending_angular.map(f32::to_bits);
        add(&mut body, Force::Center(Vec3::ZERO)).unwrap();
        assert_eq!(body.pending_angular.map(f32::to_bits), angular);
        body.inverse[3] = f32::MAX;
        let before = crate::ivp_joint_apply::tests::snapshot(body);
        assert_eq!(add(&mut body, Force::Center(Vec3::splat(f32::MAX))), Err("public force overflow"));
        assert_eq!(crate::ivp_joint_apply::tests::snapshot(body), before);
    }
}
