//! Bone-local studio boxes evaluated against the actual animated pose.
use bevy::prelude::*;
use l4d2_formats::anim::Skeleton;
use l4d2r_math::{Mat4 as XMat, Vec3 as XVec};
pub struct Boxes(Vec<(XMat, XVec, XVec, i32, usize)>);
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub distance: f32,
    pub group: i32,
    pub index: usize,
}
#[derive(Resource, Default)]
pub struct Audit {
    pub groups: Vec<i32>,
}
pub fn body_damage_factor(difficulty: crate::campaign_settings::Difficulty) -> f32 {
    // Recovered server.dll ConVar registrations, recorded in
    // local-research/recover-native-damage-defaults.py.
    use crate::campaign_settings::Difficulty::*;
    let factor = match difficulty {
        Easy => 2.,
        Normal => 1.,
        Advanced => 0.75,
        Expert => 0.5,
    };
    // z_non_head_damage_factor_multiplier (Realism 0.5).
    factor * crate::game_modes::non_head_damage_multiplier()
}
/// Ammo flags that guarantee a body shot kills a common (terrorammodef.cpp).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum OneShot {
    None,
    /// AMMO_ONE_SHOT_COMMON_ALWAYS: AMMO_TYPE_PISTOL_MAGNUM.
    Always,
    /// AMMO_ONE_SHOT_COMMON_EXCEPT_REALISM: hunting rifle and
    /// AMMO_TYPE_SNIPERRIFLE (military, Scout, AWP).
    ExceptRealism,
}
impl OneShot {
    pub fn of(class: &str) -> Self {
        match class {
            "weapon_pistol_magnum" => Self::Always,
            "weapon_hunting_rifle" | "weapon_sniper_military" | "weapon_sniper_scout"
            | "weapon_sniper_awp" => Self::ExceptRealism,
            _ => Self::None,
        }
    }
}
/// One bullet or pellet hitting a common infected.
#[derive(Clone, Copy, Debug)]
pub struct CommonHit {
    pub head: bool,
    pub melee: bool,
    /// DMG_BUCKSHOT: AMMO_TYPE_SHOTGUN / AMMO_TYPE_AUTOSHOTGUN.
    pub buckshot: bool,
    /// Infected to attacker, origin to origin, in Source units.
    pub range: f32,
    pub one_shot: OneShot,
    pub kind: crate::infected_population::Kind,
    pub realism: bool,
    /// A Witch (Infected, not ZOMBIE_NORMAL): Some(whether the buckshot
    /// bonus applies; not in Realism, mutation8 or mutation12).
    pub witch: Option<bool>,
}
/// The damage `Infected::TraceAttack` passes on for a common:
/// 1. buckshot within z_shotgun_bonus_damage_range 100 gains
///    (1 - range/100)^2 x (z_shotgun_bonus_damage_multiplier 5 - 1) x damage;
/// 2. a non-head, non-melee hit is scaled by z_non_head_damage_factor_<difficulty>
///    (difficulty +1 under z_use_next_difficulty_damage_factor) and by
///    z_non_head_damage_factor_multiplier;
/// 3. then one-shot ammo sets a Fallen Survivor's hit to half its max health
///    and raises anyone else's to at least their max health.
pub fn common_hit_damage(
    damage: f32,
    hit: CommonHit,
    difficulty: crate::campaign_settings::Difficulty,
) -> f32 {
    const BONUS_RANGE: f32 = 100.;
    const BONUS_MULTIPLIER: f32 = 5.;
    let mut damage = damage;
    if hit.buckshot && hit.witch != Some(false) && hit.range <= BONUS_RANGE {
        let factor = (1. - hit.range / BONUS_RANGE).powi(2);
        damage += factor * (damage * (BONUS_MULTIPLIER - 1.));
    }
    if !hit.head && !hit.melee {
        damage *= body_damage_factor(crate::game_modes::damage_difficulty(difficulty));
        // Only IsA( ZOMBIE_NORMAL ): never the Witch.
        let one_shot = hit.witch.is_none() && match hit.one_shot {
            OneShot::Always => true,
            OneShot::ExceptRealism => !hit.realism,
            OneShot::None => false,
        };
        if one_shot {
            let max = hit.kind.max_health();
            if hit.kind == crate::infected_population::Kind::Fallen {
                damage = ((max as i32) >> 1) as f32;
            } else if damage < max {
                damage = max;
            }
        }
    }
    damage
}
/// Who a survivor's bullet hits: commons and the Witch are `Infected`
/// (Infected::TraceAttack); special infected and the Tank are players
/// (CCSPlayer::TraceAttack + CTerrorPlayer::GetAdjustedDamage).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Victim {
    Common,
    Witch,
    Special,
    Tank,
}
impl Victim {
    pub fn of(model: &str) -> Self {
        if model.contains("/common_") {
            Self::Common
        } else if model.contains("witch") {
            Self::Witch
        } else if model.contains("hulk") {
            Self::Tank
        } else {
            Self::Special
        }
    }
    pub fn player(self) -> bool {
        matches!(self, Self::Special | Self::Tank)
    }
}
/// z_tank_autoshotgun_dmg_scale: buckshot from a tier-2 shotgun on a Tank.
pub const TANK_AUTOSHOTGUN_SCALE: f32 = 0.85;
/// z_tank_grenade_launcher_dmg_scale: launcher blasts on a Tank.
pub const TANK_GRENADE_LAUNCHER_SCALE: f32 = 3.;
/// A survivor's bullet on a special infected or Tank:
/// - CCSPlayer::TraceAttack (not DMG_BLAST): head x4 (buckshot x1.25),
///   stomach x1.25, legs x0.75, chest/arms/generic x1;
/// - GetAdjustedDamage: a Tank ignores the hitgroup and takes
///   z_tank_autoshotgun_dmg_scale from tier-2 shotgun buckshot; any
///   positive result is at least 1. No difficulty factor and no shotgun
///   proximity bonus (those are Infected::TraceAttack only).
pub fn player_hit_damage(damage: f32, group: Option<i32>, buckshot: bool, blast: bool, tank: bool, tier2_shotgun: bool) -> f32 {
    let mut adjusted = damage;
    if !blast {
        adjusted *= match group {
            Some(1) if buckshot => 1.25,
            Some(1) => 4.,
            Some(3) => 1.25,
            Some(6 | 7) => 0.75,
            _ => 1.,
        };
    }
    if tank {
        adjusted = damage;
        if tier2_shotgun && buckshot {
            adjusted *= TANK_AUTOSHOTGUN_SCALE;
        }
    }
    if adjusted > 0. { adjusted.max(1.) } else { adjusted }
}
impl Boxes {
    pub fn from_pose(sk: &Skeleton, pose: &[XMat], root: &Transform) -> Self {
        let root = XMat::from_cols_array(&root.to_matrix().to_cols_array());
        let source_to_render = XMat::from_cols(
            l4d2r_math::Vec4::new(0.0254, 0., 0., 0.),
            l4d2r_math::Vec4::new(0., 0., -0.0254, 0.),
            l4d2r_math::Vec4::new(0., 0.0254, 0., 0.),
            l4d2r_math::Vec4::W,
        );
        Self(
            sk.hitboxes
                .iter()
                .enumerate()
                .filter_map(|(index, b)| {
                    let matrix = root * source_to_render * *pose.get(b.bone)?;
                    let inverse = matrix.inverse();
                    inverse
                        .is_finite()
                        .then_some((inverse, b.min, b.max, b.group, index))
                })
                .collect(),
        )
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn trace(&self, origin: Vec3, direction: Vec3, limit: f32) -> Option<Hit> {
        self.0
            .iter()
            .filter_map(|(inverse, lo, hi, group, index)| {
                let p = inverse.transform_point3(XVec::from_array(origin.to_array()));
                let d = inverse.transform_vector3(XVec::from_array(direction.to_array()));
                // Leave the transformed direction unnormalised: the ray parameter
                // is still measured in world metres, regardless of bone/root scale.
                let distance = crate::ray_box(
                    Vec3::from_array(p.to_array()),
                    Vec3::from_array(d.to_array()),
                    Vec3::from_array(lo.to_array()),
                    Vec3::from_array(hi.to_array()),
                )?;
                (distance < limit).then_some(Hit {
                    distance,
                    group: *group,
                    index: *index,
                })
            })
            .min_by(|a, b| a.distance.total_cmp(&b.distance))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_pose_hitboxes_follow_rotation_and_animation_and_reject_misses_and_occlusion() {
        use crate::source_assets::SourceAssets;
        let root =
            std::path::Path::new(r"C:\Program Files (x86)\Steam\steamapps\common\Left 4 Dead 2");
        if !root.exists() {
            return;
        }
        let assets = std::cell::RefCell::new(SourceAssets::new(root, vec![]).unwrap());
        let sk = Skeleton::load_with("models/infected/common_male01.mdl", |p| {
            assets.borrow_mut().read(p).ok()
        })
        .unwrap();
        assert_eq!(sk.hitboxes.len(), 23);
        let seq = sk.find_sequence("ACT_TERROR_RUN_INTENSE").unwrap();
        let head = sk.hitboxes.iter().filter(|h| h.group == 1).last().unwrap();
        for clock in [0., 0.15, 0.35] {
            let pose = sk.pose_sequence_params(seq, clock, true, &[("move_x", 1.), ("move_y", 0.)]);
            for yaw in [0., 1.2] {
                let root = Transform::from_translation(Vec3::new(3., 2., -4.))
                    .with_rotation(Quat::from_rotation_y(yaw));
                let boxes = Boxes::from_pose(&sk, &pose, &root);
                let local = pose[head.bone].transform_point3((head.min + head.max) * 0.5);
                let center = root.transform_point(Vec3::from_array(
                    crate::binary::source_position(local.to_array()),
                ));
                let direction = root.rotation * Vec3::NEG_X;
                let origin = center - direction * 5.;
                let hit = boxes.trace(origin, direction, 10.).unwrap();
                assert_eq!(hit.group, 1);
                assert!(hit.distance > 4. && hit.distance < 5.1);
                assert!(boxes.trace(origin, direction, 1.).is_none());
                assert!(boxes.trace(origin + Vec3::Y * 3., direction, 10.).is_none());
            }
        }
    }
}
#[cfg(test)]
mod common_hit_tests {
    use super::*;
    use crate::campaign_settings::Difficulty::*;
    use crate::infected_population::Kind;
    fn hit() -> CommonHit {
        CommonHit { head: false, melee: false, buckshot: false, range: 500., one_shot: OneShot::None, kind: Kind::Common, realism: false, witch: None }
    }
    #[test]
    fn body_shots_use_the_difficulty_factor_and_heads_do_not() {
        assert_eq!(common_hit_damage(20., hit(), Easy), 40.);
        assert_eq!(common_hit_damage(20., hit(), Normal), 20.);
        assert_eq!(common_hit_damage(20., hit(), Advanced), 15.);
        assert_eq!(common_hit_damage(20., hit(), Expert), 10.);
        assert_eq!(common_hit_damage(20., CommonHit { head: true, ..hit() }, Expert), 20.);
        assert_eq!(common_hit_damage(20., CommonHit { melee: true, ..hit() }, Expert), 20.);
    }
    #[test]
    fn point_blank_buckshot_gets_the_quadratic_bonus() {
        let pellet = CommonHit { buckshot: true, ..hit() };
        // 0 units: x5. 50 units: +0.25 x 4 = x2. 100 and beyond: none.
        assert_eq!(common_hit_damage(25., CommonHit { range: 0., ..pellet }, Normal), 125.);
        assert_eq!(common_hit_damage(25., CommonHit { range: 50., ..pellet }, Normal), 50.);
        assert_eq!(common_hit_damage(25., CommonHit { range: 100., ..pellet }, Normal), 25.);
        assert_eq!(common_hit_damage(25., CommonHit { range: 150., ..pellet }, Normal), 25.);
        // The bonus comes before the body factor (and applies to heads too).
        assert_eq!(common_hit_damage(25., CommonHit { range: 50., ..pellet }, Expert), 25.);
        assert_eq!(common_hit_damage(25., CommonHit { range: 50., head: true, ..pellet }, Expert), 50.);
    }
    #[test]
    fn one_shot_ammo_kills_commons_and_halves_the_fallen() {
        let magnum = CommonHit { one_shot: OneShot::Always, ..hit() };
        assert_eq!(common_hit_damage(30., magnum, Expert), 50.);
        assert_eq!(common_hit_damage(80., magnum, Normal), 80.);
        assert_eq!(common_hit_damage(80., CommonHit { kind: Kind::Fallen, ..magnum }, Normal), 500.);
        assert_eq!(common_hit_damage(30., CommonHit { kind: Kind::Jimmy, ..magnum }, Normal), 1000.);
        let sniper = CommonHit { one_shot: OneShot::ExceptRealism, ..hit() };
        assert_eq!(common_hit_damage(30., sniper, Expert), 50.);
        assert_eq!(common_hit_damage(30., CommonHit { realism: true, ..sniper }, Expert), 15.);
        assert_eq!(common_hit_damage(30., CommonHit { realism: true, ..magnum }, Expert), 50.);
        // Headshots skip the rule entirely.
        assert_eq!(common_hit_damage(30., CommonHit { head: true, ..magnum }, Expert), 30.);
        assert_eq!(OneShot::of("weapon_sniper_awp"), OneShot::ExceptRealism);
        assert_eq!(OneShot::of("weapon_pistol_magnum"), OneShot::Always);
        assert_eq!(OneShot::of("weapon_rifle"), OneShot::None);
    }
    #[test]
    fn the_witch_skips_one_shots_and_loses_the_buckshot_bonus_in_realism() {
        let witch = CommonHit { witch: Some(true), ..hit() };
        let magnum = CommonHit { one_shot: OneShot::Always, ..witch };
        assert_eq!(common_hit_damage(30., magnum, Expert), 15.);
        let pellet = CommonHit { buckshot: true, range: 0., ..witch };
        assert_eq!(common_hit_damage(25., pellet, Normal), 125.);
        assert_eq!(common_hit_damage(25., CommonHit { witch: Some(false), ..pellet }, Normal), 25.);
    }
    #[test]
    fn specials_take_cs_hitgroup_damage_and_tanks_take_it_raw() {
        assert_eq!(Victim::of("models/infected/common_male01.mdl"), Victim::Common);
        assert_eq!(Victim::of("models/infected/witch_bride.mdl"), Victim::Witch);
        assert_eq!(Victim::of("models/infected/hulk_dlc3.mdl"), Victim::Tank);
        assert_eq!(Victim::of("models/infected/hunter.mdl"), Victim::Special);
        assert_eq!(player_hit_damage(33., Some(1), false, false, false, false), 132.);
        assert_eq!(player_hit_damage(20., Some(1), true, false, false, false), 25.);
        assert_eq!(player_hit_damage(20., Some(3), false, false, false, false), 25.);
        assert_eq!(player_hit_damage(20., Some(6), false, false, false, false), 15.);
        assert_eq!(player_hit_damage(20., Some(2), false, false, false, false), 20.);
        assert_eq!(player_hit_damage(20., None, false, false, false, false), 20.);
        assert_eq!(player_hit_damage(20., Some(1), false, true, false, false), 20.);
        assert_eq!(player_hit_damage(33., Some(1), false, false, true, false), 33.);
        assert_eq!(player_hit_damage(20., Some(1), true, false, true, true), 17.);
        assert_eq!(player_hit_damage(0.4, Some(6), false, false, false, false), 1.);
    }
}
