//! Survivor contacts for a single trigger pull. Posed hitboxes and the
//! unpunched eye line are shared by every pellet in that shot.
use bevy::prelude::*;
use crate::bullet_penetration::{Character, Target};
use crate::campaign_settings::Difficulty;
use crate::collision::{EYE, HEIGHT, RADIUS, UNIT};
use crate::game_state::Squad;
use crate::studio_hitboxes::Boxes;

pub(crate) fn friendly_damage(amount: f32, difficulty: Difficulty, chainsaw: bool) -> f32 {
    let mut scale = match difficulty {
        Difficulty::Easy => 0.,
        Difficulty::Normal => 0.35 * 0.1,
        Difficulty::Advanced => 0.35 * 0.3,
        Difficulty::Expert => 0.5,
    };
    if chainsaw { scale *= crate::chainsaw::FRIENDLY_FIRE_SCALE; }
    let adjusted = amount * scale;
    if adjusted > 0. { adjusted.max(1.) } else { 0. }
}

pub(crate) fn aimed_at(eye: Vec3, aim: Vec3, feet: Vec3, height: f32) -> bool {
    // CalcClosestPointToLineT forms the second point one Source inch
    // away, then subtracts the first. Keep that rounding at map offsets.
    let source = |p: Vec3| Vec3::new(p.x, -p.z, p.y) / UNIT;
    let a = source(eye);
    let b = a + Vec3::new(aim.x, -aim.z, aim.y);
    let line = b - a;
    let base = source(feet);
    let center = base + Vec3::Z * (height / UNIT * 0.5);
    let div = line.dot(line);
    let t = if div < 0.00001 { 0. } else { (line.dot(center) - line.dot(a)) / div };
    let closest = a + line * t;
    (base.z..=base.z + height / UNIT).contains(&closest.z)
        && center.xy().distance_squared(closest.xy()) <= (RADIUS / UNIT).powi(2)
}

pub(crate) enum Recipient {
    Bot(usize),
    Remote(String),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DirectHit {
    Survivor,
    Protected,
    Transfer(Entity),
}

// GetAdjustedDamage handles survivor-fired trace attacks before forgiveness
// and difficulty scaling. Mode::Charge with a passenger is not a pummel.
pub(crate) fn direct_hit<'a>(
    who: &Recipient, group: i32, chainsaw: bool, xbox360: bool,
    specials: impl Iterator<Item = (Entity, &'a crate::special_infected::ai::AiSpecial)>,
) -> DirectHit {
    use crate::special_infected::{SpecialClass, ai::{Mode, Victim}};
    let Recipient::Bot(index) = who else { return DirectHit::Survivor };
    for (id, ai) in specials {
        if ai.mode != Mode::Pin(Victim::Bot(*index)) { continue; }
        match ai.class {
            SpecialClass::Charger => return DirectHit::Transfer(id),
            SpecialClass::Jockey => return if matches!(group, 1 | 2)
                || (group == 0 && chainsaw) || (group == 3 && xbox360) {
                DirectHit::Transfer(id)
            } else {
                DirectHit::Protected
            },
            _ => {}
        }
    }
    DirectHit::Survivor
}

pub(crate) struct Member {
    pub who: Recipient,
    pub feet: Vec3,
    pub height: f32,
    pub eye: Vec3,
    pub incap: bool,
    aimed: bool,
    boxes: Option<Boxes>,
}

impl Member {
    pub fn apply(&self, squad: Option<&mut Squad>, raw: f32, difficulty: Difficulty, chainsaw: bool) {
        // A chainsaw is a separate inflictor, so the bullet forgiveness
        // cylinder does not apply. A forgiven bullet still met the body.
        if !chainsaw && !self.aimed { return; }
        let amount = friendly_damage(raw, difficulty, chainsaw);
        if amount <= 0. { return; }
        match &self.who {
            Recipient::Remote(name) => crate::net_play::friendly_fire(name, amount),
            Recipient::Bot(i) => {
                if let Some(m) = squad.and_then(|s| s.0.get_mut(*i)) { m.state.damage(amount); }
            }
        }
    }
}

pub(crate) fn snapshot(squad: Option<&Squad>, eye: Vec3, aim: Vec3,
    mut boxes: impl FnMut(usize, &str) -> Option<Boxes>) -> Vec<Member> {
    if crate::xbox_link::joined_xbox() { return Vec::new(); }
    let mut team = Vec::new();
    if let Some(q) = squad.filter(|_| !crate::net_play::guest()) {
        for (i, m) in q.0.iter().enumerate().filter(|(_, m)| !m.state.dead) {
            let incap = m.state.incap;
            let height = if incap { 0.65 } else { crate::special_infected::pinned_height(&m.state).unwrap_or(HEIGHT) };
            let offset = if incap { m.state.downed_eye() } else { EYE };
            team.push(Member { who: Recipient::Bot(i), feet: m.position, height, incap,
                eye: m.position + Vec3::Y * offset, aimed: aimed_at(eye, aim, m.position, height),
                boxes: boxes(i, &m.model) });
        }
    }
    for (name, feet, incap) in crate::net_play::remote_survivors() {
        let height = if incap { 0.65 } else { HEIGHT };
        team.push(Member { who: Recipient::Remote(name), feet, height, incap,
            eye: feet + Vec3::Y * if incap { 0.5 } else { EYE },
            aimed: aimed_at(eye, aim, feet, height), boxes: None });
    }
    team
}

pub(crate) fn add_contacts<T>(targets: &mut Vec<Target<T>>, team: &[Member],
    eye: Vec3, ray: Vec3, range: f32, shooter_incap: bool, chainsaw: bool) {
    for (index, member) in team.iter().enumerate() {
        if chainsaw && member.incap { continue; }
        let contact = if let Some(boxes) = member.boxes.as_ref().filter(|_| !chainsaw) {
            boxes.trace(eye, ray, range).map(|hit| (hit.distance, hit.group))
        } else {
            let pad = if chainsaw { Vec3::splat(crate::chainsaw::HULL * UNIT) } else { Vec3::ZERO };
            crate::ray_box(eye, ray, member.feet - Vec3::new(RADIUS, 0., RADIUS) - pad,
                member.feet + Vec3::new(RADIUS, member.height, RADIUS) + pad)
                .map(|d| (d, 0))
        };
        if let Some((distance, group)) = contact.filter(|(d, _)| *d < range) {
            targets.push(Target { distance, tank: false, absorbs: chainsaw,
                value: Character::Survivor { index, shooter_incap, group } });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(feet: Vec3) -> Member {
        Member { who: Recipient::Bot(0), feet, height: HEIGHT, eye: feet + Vec3::Y * EYE,
            incap: false, aimed: true, boxes: None }
    }

    #[test]
    fn jockey_protects_all_groups_and_transfers_only_matching_attacks() {
        use crate::special_infected::{SpecialClass, ai::{AiSpecial, Mode, Victim}};
        let id = Entity::PLACEHOLDER;
        let mut ai = AiSpecial::new(SpecialClass::Jockey);
        ai.mode = Mode::Pin(Victim::Bot(1));
        let hit = |group, saw, xbox| direct_hit(&Recipient::Bot(1), group, saw, xbox,
            std::iter::once((id, &ai)));
        for group in [1, 2] {
            assert_eq!(hit(group, false, false), DirectHit::Transfer(id));
        }
        for group in [0, 3, 4, 5, 6, 7] {
            assert_eq!(hit(group, false, false), DirectHit::Protected);
        }
        assert_eq!(hit(0, true, false), DirectHit::Transfer(id));
        assert_eq!(hit(3, false, true), DirectHit::Transfer(id));
        assert_eq!(direct_hit(&Recipient::Bot(0), 1, false, false,
            std::iter::once((id, &ai))), DirectHit::Survivor);
        ai.class = SpecialClass::Charger;
        ai.mode = Mode::Charge { direction: Vec3::X, carried: Some(Victim::Bot(1)) };
        assert_eq!(direct_hit(&Recipient::Bot(1), 1, false, false,
            std::iter::once((id, &ai))), DirectHit::Survivor);
    }

    #[test]
    fn eye_line_and_actual_spread_ray_are_independent() {
        let eye = Vec3::Y * EYE;
        let mut friend = member(Vec3::new(0.8, 0., -4.));
        friend.aimed = aimed_at(eye, Vec3::NEG_Z, friend.feet, HEIGHT);
        assert!(!friend.aimed);
        let mut targets = Vec::<Target<()>>::new();
        let ray = (friend.eye - eye).normalize();
        add_contacts(&mut targets, &[friend], eye, ray, 10., false, false);
        assert_eq!(targets.len(), 1);
        assert!(aimed_at(eye, Vec3::NEG_Z, Vec3::new(RADIUS, 0., -4.), HEIGHT));
        assert!(!aimed_at(eye, Vec3::NEG_Z, Vec3::new(RADIUS + UNIT, 0., -4.), HEIGHT));
    }

    #[test]
    fn chainsaw_sweeps_four_inches_and_ignores_downed_friends() {
        let mut friend = member(Vec3::new(RADIUS + 3. * UNIT, 0., -1.));
        let mut targets = Vec::<Target<()>>::new();
        let mut trace = |member: &Member, saw| {
            targets.clear();
            add_contacts(&mut targets, std::slice::from_ref(member), Vec3::Y * EYE,
                Vec3::NEG_Z, 50. * UNIT, false, saw);
            targets.first().map(|t| t.distance)
        };
        assert_eq!(trace(&friend, false), None);
        assert_eq!(trace(&friend, true), Some(1. - RADIUS - 4. * UNIT));
        friend.incap = true;
        assert_eq!(trace(&friend, true), None);
    }

    #[test]
    fn installed_coach_pose_controls_contact_when_available() {
        use l4d2_formats::anim::Skeleton;
        let root = std::path::Path::new(r"C:\Program Files (x86)\Steam\steamapps\common\Left 4 Dead 2");
        let assets = std::cell::RefCell::new(crate::source_assets::SourceAssets::new(root, vec![]).unwrap());
        let sk = Skeleton::load_with("models/survivors/survivor_coach.mdl", |p| {
            assets.borrow_mut().read(p).ok()
        }).unwrap();
        let head = sk.hitboxes.iter().find(|h| h.group == 1).expect("Coach head hitbox");
        let pose = sk.pose_sequence(0, 0., true);
        let local = pose[head.bone].transform_point3((head.min + head.max) * 0.5);
        let root = Transform::from_xyz(0., 0., -4.);
        let center = root.transform_point(Vec3::from_array(crate::binary::source_position(local.to_array())));
        let mut friend = member(root.translation);
        friend.boxes = Some(Boxes::from_pose(&sk, &pose, &root));
        let mut contacts = Vec::<Target<()>>::new();
        add_contacts(&mut contacts, std::slice::from_ref(&friend), center + Vec3::X * 4.,
            Vec3::NEG_X, 8., false, false);
        assert_eq!(contacts.len(), 1);
        assert!(contacts[0].distance < 4.);
        // A posed miss cannot fall back to an unrelated movement hull.
        friend.feet += Vec3::X * 10.;
        let eye = friend.feet + Vec3::Y * EYE + Vec3::Z * 4.;
        contacts.clear();
        add_contacts(&mut contacts, &[friend], eye, Vec3::NEG_Z, 8., false, false);
        assert!(contacts.is_empty());
    }
}
