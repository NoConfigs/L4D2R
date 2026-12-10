//! Authored finite pickup stock and visible dropped inventory.
use crate::{
    game::{Pickup, Taken},
    game_state::{Gun, Match, Rules, Squad},
    viewer::RenderModels,
};
use bevy::prelude::*;
#[derive(Component)]
pub struct Stock {
    pub initial: i32,
    pub remaining: i32,
}
#[derive(Component)]
pub struct Dropped(pub Option<Gun>);
#[derive(Component)]
pub(crate) struct EmptyM60 {
    age: f32,
    velocity: Vec3,
}
const EMPTY_M60_HOLD: f32 = 2.0;
const EMPTY_M60_FADE: f32 = 32. / 30.;
fn empty_m60_alpha(age: f32) -> f32 {
    (1. - (age - EMPTY_M60_HOLD) / EMPTY_M60_FADE).clamp(0., 1.)
}
pub(crate) fn spawn_empty_m60(
    commands: &mut Commands,
    models: Option<&RenderModels>,
    weapon: &crate::game_state::Weapon,
    eye: Vec3,
    yaw: f32,
) {
    use crate::collision::UNIT;
    let ahead = Quat::from_rotation_y(yaw) * Vec3::NEG_Z;
    let origin = eye + (ahead * 8. - Vec3::Y * 12.) * UNIT;
    if std::env::var_os("L4D2R_M60_CAPTURE").is_some() {
        println!("M60 capture: empty drop, switching to secondary");
    }
    let root = commands.spawn((
        Name::new("empty_m60"),
        // Part of the round cleanup but deliberately has no Pickup component.
        Dropped(None),
        EmptyM60 { age: 0., velocity: (ahead * 225. + Vec3::Y * 140.) * UNIT },
        Transform::from_translation(origin)
            .with_rotation(Quat::from_rotation_y(yaw + std::f32::consts::FRAC_PI_2)),
        Visibility::Inherited,
    )).id();
    if let Some(handles) = models.and_then(|m| m.0.get(&(weapon.model.clone(), 0, 0))) {
        for (mesh, material) in handles {
            commands.spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material.clone()),
                Transform::default(),
                crate::viewer::DynamicModelLighting::default(),
                ChildOf(root),
            ));
        }
    }
}

#[derive(Component)]
pub(crate) struct EmptyM60FadeMaterial;
pub(crate) fn tick_empty_m60(
    mut commands: Commands,
    time: Res<Time>,
    state: Res<Match>,
    collision: Res<crate::collision::Collision>,
    mut drops: Query<(Entity, &mut EmptyM60, &mut Transform, Option<&Children>)>,
    mut draws: Query<(
        &mut MeshMaterial3d<crate::viewer::SourceMaterial>,
        Option<&EmptyM60FadeMaterial>,
    )>,
    mut materials: Option<ResMut<Assets<crate::viewer::SourceMaterial>>>,
) {
    if state.paused {
        return;
    }
    let delta = time.delta_secs().min(0.1);
    for (entity, mut drop, mut transform, children) in &mut drops {
        drop.age += delta;
        let alpha = empty_m60_alpha(drop.age);
        if alpha <= 0. {
            if std::env::var_os("L4D2R_M60_CAPTURE").is_some() {
                println!("M60 capture: expired at {:.2}s", drop.age);
            }
            commands.entity(entity).despawn();
            continue;
        }
        if drop.velocity != Vec3::ZERO {
            let touching = crate::projectiles::flight(
                &collision, &mut transform.translation, &mut drop.velocity, delta, true,
            );
            if !touching || drop.velocity != Vec3::ZERO {
                transform.rotate_local_x(delta * 3.0);
            }
        }
        if alpha >= 1. {
            continue;
        }
        let (Some(children), Some(materials)) = (children, materials.as_deref_mut()) else {
            continue;
        };
        for child in children.iter() {
            let Ok((mut handle, mark)) = draws.get_mut(child) else { continue };
            if mark.is_some() {
                if let Some(mut own) = materials.get_mut(&handle.0) {
                    own.base.base_color.set_alpha(alpha);
                }
            } else if let Some(mut own) = materials.get(&handle.0).cloned() {
                own.base.alpha_mode = AlphaMode::Blend;
                own.base.base_color.set_alpha(alpha);
                if std::env::var_os("L4D2R_M60_CAPTURE").is_some() {
                    println!("M60 capture: model fading at {:.2}s", drop.age);
                }
                handle.0 = materials.add(own);
                commands.entity(child).insert(EmptyM60FadeMaterial);
            }
        }
    }
}

#[derive(Component)]
pub(crate) struct DropHull(pub Vec3);
#[derive(Component)]
pub(crate) struct DroppedCanister {
    pub kind: crate::projectiles::Kind,
    pub health: f32,
}
impl DroppedCanister {
    fn new(class: &str) -> Option<Self> {
        Some(Self {
            kind: match class {
                "weapon_gascan" => crate::projectiles::Kind::Molotov,
                "weapon_propanetank" => crate::projectiles::Kind::Pipe,
                _ => return None,
            },
            health: 20.,
        })
    }
}
#[derive(Component, Clone, Copy)]
pub struct PickupPlacement(pub Vec3);
#[derive(Component)]
pub struct PickupOwner(pub Entity);
#[derive(Component)]
pub struct PickupMapEntity(pub usize);
/// An item sitting inside a map prop (a medical cabinet's pills or kits):
/// reach traces ignore that prop's own collision, which encloses the item.
#[derive(Component, Clone, Copy)]
pub struct PickupInside(pub usize);
pub fn pickup_active(
    binding: Option<&PickupMapEntity>,
    logic: Option<&crate::l4d2r_cinematic::MapLogic>,
) -> bool {
    binding.is_none_or(|b| logic.is_some_and(|l| l.world.ents.get(b.0).is_some_and(|e| e.alive)))
}
/// Physical canisters share one pose between their renderer, their
/// collision proxy and the hand-use query.
pub(crate) fn physical_pickup(logic: &crate::l4d2r_cinematic::MapLogic, id: usize) -> bool {
    logic.world.ents.get(id).is_some_and(|entity| {
        entity.me.classname.starts_with("prop_physics")
            && entity.me.mdl.as_deref().and_then(crate::source_breakables::explosive_kind).is_some()
    })
}
pub(crate) fn current_pickup_center(
    pickup: &Pickup,
    binding: Option<&PickupMapEntity>,
    logic: Option<&crate::l4d2r_cinematic::MapLogic>,
) -> Vec3 {
    logic.zip(binding)
        .filter(|(logic, binding)| physical_pickup(logic, binding.0))
        .and_then(|(logic, binding)| logic.bounds(binding.0))
        .map_or(pickup.origin, |(lo, hi)| (lo + hi) * 0.5)
}
/// Long melee pickups are authored leaning against scenery. Preserve that
/// pose instead of dropping their pivot onto a different collision surface.
pub fn spawn_position(
    collision: &crate::collision::Collision,
    class: &str,
    origin: Vec3,
    lo: Vec3,
    hi: Vec3,
) -> Vec3 {
    if class.starts_with("weapon_melee_") {
        origin
    } else {
        supported_position(collision, origin, lo, hi).unwrap_or(origin)
    }
}
/// Place the posed model's lowest point on the support below the spawn.
pub fn supported_position(
    collision: &crate::collision::Collision,
    origin: Vec3,
    lo: Vec3,
    hi: Vec3,
) -> Option<Vec3> {
    if !lo.is_finite() || !hi.is_finite() {
        return None;
    }
    let center = (lo + hi) * 0.5;
    let start = origin + Vec3::new(center.x, lo.y.max(0.) + 0.1, center.z);
    let end = start - Vec3::Y * 4.;
    let hit = collision.trace(start, end, Vec3::ZERO);
    if hit.start_solid || hit.fraction >= 1. || hit.normal.y < 0.7 {
        return None;
    }
    let surface = start.y - 4. * hit.fraction;
    Some(Vec3::new(origin.x, surface - lo.y + 0.003, origin.z))
}
pub fn stock(count: i32) -> Stock {
    let count = if count < 0 { -1 } else { count.max(1) };
    Stock {
        initial: count,
        remaining: count,
    }
}
pub fn drop_item(
    commands: &mut Commands,
    models: Option<&RenderModels>,
    meshes: Option<&Assets<Mesh>>,
    rules: &Rules,
    collision: &crate::collision::Collision,
    class: &str,
    mut position: Vec3,
    gun: Option<Gun>,
) -> Entity {
    let rotation = if class == "weapon_first_aid_kit" {
        Quat::from_rotation_z(-std::f32::consts::FRAC_PI_2)
    } else {
        Quat::IDENTITY
    };
    let handles = rules
        .weapons
        .get(class)
        .and_then(|w| models.and_then(|m| m.0.get(&(w.model.clone(), 0, 0))));
    let mut center = Vec3::ZERO;
    let mut half = Vec3::splat(0.12);
    if let Some(meshes) = meshes {
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = Vec3::splat(f32::NEG_INFINITY);
        for (mesh, _) in handles.into_iter().flatten() {
            if let Some(bevy::mesh::VertexAttributeValues::Float32x3(positions)) = meshes
                .get(mesh)
                .and_then(|m| m.attribute(Mesh::ATTRIBUTE_POSITION))
            {
                for p in positions {
                    let p = rotation * Vec3::from_array(*p);
                    lo = lo.min(p);
                    hi = hi.max(p);
                }
            }
        }
        if let Some(supported) = supported_position(collision, position, lo, hi) {
            position = supported;
        } else if lo.is_finite() {
            position.y -= lo.y;
        }
        if lo.is_finite() && hi.is_finite() {
            center = (lo + hi) * 0.5;
            half = ((hi - lo) * 0.5).max(Vec3::splat(0.02));
        }
    }
    let root = commands
        .spawn((
            Pickup {
                class: class.into(),
                origin: position + center,
            },
            stock(1),
            Dropped(gun),
            DropHull(half),
            Name::new(format!("{class}_drop")),
            Transform::from_translation(position).with_rotation(rotation),
            Visibility::Inherited,
        ))
        .id();
    if let Some(canister) = DroppedCanister::new(class) {
        commands.entity(root).insert(canister);
    }
    if let Some(handles) = rules
        .weapons
        .get(class)
        .and_then(|w| models.and_then(|m| m.0.get(&(w.model.clone(), 0, 0))))
    {
        for (mesh, material) in handles {
            commands.spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material.clone()),
                Transform::default(),
                crate::viewer::DynamicModelLighting::default(),
                ChildOf(root),
            ));
        }
    }
    root
}
/// An item placed exactly at an authored transform (no drop to the
/// ground), e.g. the pills on a medical cabinet's item attachments.
pub fn place_item(
    commands: &mut Commands,
    models: Option<&RenderModels>,
    meshes: Option<&Assets<Mesh>>,
    rules: &Rules,
    class: &str,
    placement: Transform,
) -> Entity {
    let handles = rules
        .weapons
        .get(class)
        .and_then(|w| models.and_then(|m| m.0.get(&(w.model.clone(), 0, 0))));
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = Vec3::splat(f32::NEG_INFINITY);
    for (mesh, _) in handles.into_iter().flatten() {
        if let Some(bevy::mesh::VertexAttributeValues::Float32x3(positions)) =
            meshes.and_then(|m| m.get(mesh)).and_then(|m| m.attribute(Mesh::ATTRIBUTE_POSITION))
        {
            for p in positions {
                let p = placement.rotation * Vec3::from_array(*p);
                lo = lo.min(p);
                hi = hi.max(p);
            }
        }
    }
    let (center, half) = if lo.is_finite() && hi.is_finite() {
        ((lo + hi) * 0.5, ((hi - lo) * 0.5).max(Vec3::splat(0.02)))
    } else {
        (Vec3::ZERO, Vec3::splat(0.12))
    };
    let root = commands
        .spawn((
            Pickup {
                class: class.into(),
                origin: placement.translation + center,
            },
            stock(1),
            Dropped(None),
            DropHull(half),
            Name::new(format!("{class}_placed")),
            placement,
            Visibility::Inherited,
        ))
        .id();
    for (mesh, material) in handles.into_iter().flatten() {
        commands.spawn((
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            Transform::default(),
            crate::viewer::DynamicModelLighting::default(),
            ChildOf(root),
        ));
    }
    root
}
/// CWeaponCSBase::CanWeaponBeAbsorbedBySpawn: primaries, pistols and
/// grenades, except the chainsaw, grenade launcher and M60 (their own
/// overrides return false).
pub fn absorbable(class: &str) -> bool {
    match class {
        "weapon_grenade_launcher" | "weapon_rifle_m60" | "weapon_chainsaw" => false,
        "weapon_pistol" | "weapon_pistol_magnum" => true,
        "weapon_molotov" | "weapon_pipe_bomb" | "weapon_vomitjar" => true,
        c => {
            c.starts_with("weapon_smg")
                || c.starts_with("weapon_rifle")
                || c.contains("shotgun")
                || c == "weapon_hunting_rifle"
                || c.starts_with("weapon_sniper_")
        }
    }
}
fn grenade(class: &str) -> bool {
    matches!(class, "weapon_molotov" | "weapon_pipe_bomb" | "weapon_vomitjar")
}
/// SF_ITEM_ABSORB_ALL_WEAPONS.
const ABSORB_ALL: i32 = 0x4;
/// CCSPlayer::CSWeaponDrop / CPistol::Drop: a dropped weapon is absorbed by
/// the first weapon spawn (map order) of its type within 200 units of
/// `center` that accepts it (CWeaponSpawn::AbsorbWeapon). Returns whether
/// it was absorbed instead of dropped.
pub fn absorb(
    commands: &mut Commands,
    class: &str,
    gun: Option<&Gun>,
    center: Vec3,
    spawns: &Query<(Entity, &Pickup, &PickupMapEntity), With<Stock>>,
    stocks: &mut Query<&mut Stock>,
    logic: Option<&crate::l4d2r_cinematic::MapLogic>,
    rendered: &Query<(Entity, &Name, &Transform, Option<&PickupOwner>), Without<Pickup>>,
) -> bool {
    use crate::collision::UNIT;
    let Some(logic) = logic else { return false };
    if !absorbable(class) {
        return false;
    }
    let upgraded = gun.is_some_and(|g| g.laser || g.ammo_upgrade.is_some() || g.upgraded_rounds > 0);
    let mut candidates: Vec<_> = spawns.iter().collect();
    candidates.sort_by_key(|(_, _, map)| map.0);
    for (entity, pickup, map) in candidates {
        let Some(ent) = logic.world.ents.get(map.0) else { continue };
        let classname = ent.me.classname.as_str();
        if !(classname.ends_with("_spawn") && classname.starts_with("weapon_"))
            || matches!(classname, "weapon_melee_spawn" | "weapon_scavenge_item_spawn" | "weapon_ammo_spawn")
        {
            continue;
        }
        let flags = ent.me.kv_i32("spawnflags").unwrap_or(0);
        let any = flags & ABSORB_ALL != 0 && !grenade(class);
        if pickup.class != class && !any {
            continue;
        }
        if pickup.origin.distance_squared(center) >= (200. * UNIT) * (200. * UNIT) {
            continue;
        }
        // AbsorbWeapon.
        if !any && upgraded {
            continue;
        }
        let Ok(mut stock) = stocks.get_mut(entity) else { continue };
        if grenade(class) && stock.initial == stock.remaining {
            continue;
        }
        if stock.remaining >= 0 {
            if stock.remaining == 0 {
                // Was emptied: show it again.
                commands.entity(entity).remove::<Taken>().insert(Visibility::Inherited);
                for (e, name, t, owner) in rendered {
                    if owner.is_some_and(|owner| owner.0 == entity)
                        || (t.translation.distance(pickup.origin) < 0.2
                            && (name.as_str().starts_with(&format!("{}_spawn", pickup.class))
                                || name.as_str().starts_with("weapon_spawn")
                                || name.as_str().starts_with("weapon_item_spawn")))
                    {
                        commands.entity(e).remove::<Taken>().insert(Visibility::Inherited);
                    }
                }
            }
            stock.remaining += 1;
        }
        return true;
    }
    false
}
pub fn consume(
    commands: &mut Commands,
    entity: Entity,
    class: &str,
    origin: Vec3,
    stocks: &mut Query<&mut Stock>,
    rendered: &Query<(Entity, &Name, &Transform, Option<&PickupOwner>), Without<Pickup>>,
) -> bool {
    let exhausted = if let Ok(mut count) = stocks.get_mut(entity) {
        if count.remaining < 0 {
            false
        } else {
            count.remaining = (count.remaining - 1).max(0);
            count.remaining == 0
        }
    } else {
        true
    };
    if exhausted {
        commands.entity(entity).insert((Taken, Visibility::Hidden));
        for (e, name, t, owner) in rendered {
            if owner.is_some_and(|owner| owner.0 == entity)
                || (t.translation.distance(origin) < 0.2
                    && (name.as_str().starts_with(&format!("{class}_spawn"))
                        || name.as_str().starts_with("weapon_spawn")
                        || name.as_str().starts_with("weapon_melee_spawn")
                        || name.as_str().starts_with("weapon_item_spawn")))
            {
                commands.entity(e).insert((Taken, Visibility::Hidden));
            }
        }
    }
    exhausted
}
pub fn bot_pickups(
    mut commands: Commands,
    state: Res<Match>,
    rules: Res<Rules>,
    mut squad: ResMut<Squad>,
    collision: Res<crate::collision::Collision>,
    pickups: Query<(Entity, &Pickup, Option<&PickupMapEntity>), Without<Taken>>,
    mut stocks: Query<&mut Stock>,
    rendered: Query<(Entity, &Name, &Transform, Option<&PickupOwner>), Without<Pickup>>,
    logic: Option<Res<crate::l4d2r_cinematic::MapLogic>>,
    (mut scavenge, inside, spawns, models, meshes, dropped, mut claims): (
        Option<ResMut<scavenge::Scavenge>>,
        Query<&PickupInside>,
        Query<(Entity, &Pickup, &PickupMapEntity), With<Stock>>,
        Option<Res<RenderModels>>,
        Option<Res<Assets<Mesh>>>,
        Query<&Dropped>,
        Query<&mut crate::upgrades::Claims>,
    ),
) {
    let _timing = crate::performance::scope("loot::bot_pickups");
    if state.infected || state.paused || crate::game_state::bots_stopped() {
        return;
    }
    let mut exhausted = std::collections::HashSet::new();
    for (index, member) in squad.0.iter_mut().enumerate() {
        if member.state.dead || member.state.incap || member.state.action > 0. || crate::game_state::remote(index) {
            continue;
        }
        // Retail bots only take the item they set out to scavenge, once it
        // is inside the 75-unit use range. Without the scavenge state (unit
        // fixtures) any wanted item within reach is taken.
        let target = scavenge.as_ref().map(|s| s.target(index));
        // Stuck on the way: retail collects the item where it is.
        let stuck = scavenge.as_ref().is_some_and(|s| s.stuck(index));
        let reach = if stuck {
            f32::INFINITY
        } else if target.is_some() {
            scavenge::USE_RANGE
        } else {
            2.2
        };
        let selected = pickups
            .iter()
            .filter(|(e, p, binding)| {
                target.is_none_or(|t| t == Some(*e))
                    && pickup_active(*binding, logic.as_deref())
                    && !exhausted.contains(e)
                    && stocks.get(*e).map_or(true, |s| s.remaining != 0)
                    && p.origin.distance(member.position) < reach
                    && (stuck || {
                        let (from, to) = (member.position + Vec3::Y, p.origin + Vec3::Y * 0.2);
                        match inside.get(*e) {
                            Ok(owner) => collision.prop_trace(owner.0, from, to, Vec3::ZERO),
                            Err(_) => collision.trace(from, to, Vec3::ZERO),
                        }
                        .fraction
                            > 0.99
                    })
                    && bot_wants(&member.state, &member.model, &p.class, dropped.get(*e).ok().and_then(|d| d.0.as_ref()), &rules)
                    && claims.get(*e).map_or(true, |c| index + 1 >= 4 || !c.0[index + 1])
            })
            .min_by(|a, b| {
                a.1.origin
                    .distance_squared(member.position)
                    .total_cmp(&b.1.origin.distance_squared(member.position))
            });
        if let Some((e, p, _)) = selected {
            if let Some(scavenge) = scavenge.as_mut() {
                scavenge.used(index);
            }
            match p.class.as_str() {
                "weapon_first_aid_kit" => member.state.medkit = true,
                "weapon_defibrillator" => member.state.defibrillator = true,
                "weapon_pain_pills" => member.state.pills = true,
                "weapon_adrenaline" => member.state.adrenaline = true,
                "upgrade_laser_sight" => {
                    // Infinite: the laser box is not used up.
                    if let Some(g) = member.state.primary.as_mut() {
                        g.laser = true;
                    }
                    continue;
                }
                "upgrade_ammo_incendiary" | "upgrade_ammo_explosive" => {
                    let kind = if p.class.ends_with("incendiary") {
                        crate::upgrades::Kind::Incendiary
                    } else {
                        crate::upgrades::Kind::Explosive
                    };
                    if let Ok(mut c) = claims.get_mut(e) {
                        crate::upgrades::claim(&mut member.state, &rules, &mut c, index + 1, kind);
                    }
                    continue;
                }
                "weapon_ammo" => {
                    if let Some(g) = &mut member.state.primary {
                        g.reserve = rules
                            .weapons
                            .get(&g.class)
                            .map_or(g.reserve, |w| w.reserve_capacity());
                    }
                    continue;
                }
                _ => {
                    if let Some(w) = rules.weapons.get(&p.class) {
                        // A dropped gun is that weapon entity, with its own
                        // clip, reserve and upgrades; a spawn gives a new one.
                        let gun = dropped.get(e).ok().and_then(|d| d.0.clone()).unwrap_or(Gun {
                            laser: false,
                            ammo_upgrade: None,
                            upgraded_rounds: 0,
                            class: w.class.clone(),
                            ammo: w.clip,
                            reserve: w.reserve_capacity(),
                        });
                        // CTerrorPlayer::BumpWeapon -> DropWeaponInSlot: the gun
                        // holding the slot is absorbed by a nearby spawn or
                        // tossed 48 units behind the bot's eye angles.
                        let mut dropped = Vec::new();
                        if matches!(w.class.as_str(), "weapon_pistol" | "weapon_pistol_magnum") {
                            let old = member.state.pistol.clone();
                            let pairs = w.class == "weapon_pistol" && old.class == "weapon_pistol";
                            if !member.state.pickup_secondary(gun) {
                                continue;
                            }
                            if !pairs {
                                if old.class == "weapon_pistol_dual" {
                                    dropped.extend([("weapon_pistol".to_string(), None), ("weapon_pistol".to_string(), None)]);
                                } else {
                                    dropped.push((old.class.clone(), Some(old)));
                                }
                            }
                        } else {
                            if let Some(old) = member.state.primary.replace(gun) {
                                dropped.push((old.class.clone(), Some(old)));
                            }
                            member.state.slot = 1;
                            member.state.reload = 0.;
                            member.state.reload_phase = 0;
                        }
                        let center = member.position + Vec3::Y * crate::collision::HEIGHT * 0.5;
                        let toss = bot_drop_toss(&collision, center, member.aim);
                        for (class, old) in dropped {
                            if !absorb(&mut commands, &class, old.as_ref(), center, &spawns, &mut stocks, logic.as_deref(), &rendered) {
                                drop_item(&mut commands, models.as_deref(), meshes.as_deref(), &rules, &collision, &class, toss, old);
                            }
                        }
                    }
                }
            }
            if consume(&mut commands, e, &p.class, p.origin, &mut stocks, &rendered) {
                exhausted.insert(e);
            }
        }
    }
}
/// CSWeaponDrop for a bot: 48 units behind -AngleVectors(eye angles) from
/// WorldSpaceCenter, stopped short by world geometry.
fn bot_drop_toss(collision: &crate::collision::Collision, center: Vec3, aim: Vec3) -> Vec3 {
    let back = -aim.normalize_or(Vec3::NEG_Z) * 48. * crate::collision::UNIT;
    let trace = collision.trace(center, center + back, Vec3::ZERO);
    center + back * trace.fraction
}
/// Items a survivor bot collects: a medkit or defibrillator when it has
/// neither, pills or adrenaline likewise, ammo when its reserve is short,
/// and a better-ranked primary.
pub(crate) fn bot_wants(state: &Match, model: &str, class: &str, ground: Option<&Gun>, rules: &Rules) -> bool {
    match class {
        "weapon_first_aid_kit" | "weapon_defibrillator" => !state.medkit && !state.defibrillator,
        "weapon_pain_pills" | "weapon_adrenaline" => !state.pills && !state.adrenaline,
        "weapon_ammo" => state.primary.as_ref().is_some_and(|g| {
            rules
                .weapons
                .get(&g.class)
                .is_some_and(|w| g.reserve < w.reserve_capacity())
        }),
        // ChooseItem WEAPON_UPGRADE_ITEM (sb_use_upgrades 1): a primary that
        // lacks this upgrade. Ammo piles are one use per survivor (the claim
        // is checked by the caller).
        "upgrade_laser_sight" => state.primary.as_ref().is_some_and(|g| !g.laser && rules.weapons.get(&g.class).is_some_and(|w| !w.melee())),
        "upgrade_ammo_incendiary" | "upgrade_ammo_explosive" => {
            let kind = if class.ends_with("incendiary") {
                crate::upgrades::Kind::Incendiary
            } else {
                crate::upgrades::Kind::Explosive
            };
            state.primary.as_ref().is_some_and(|g| {
                !(g.ammo_upgrade == Some(kind) && g.upgraded_rounds > 0)
                    && rules.weapons.get(&g.class).is_some_and(|w| !w.melee())
            })
        }
        // ChooseItem: a second pistol while holding one that can be paired;
        // the Magnum unless the bot is Coach or Ellis, or already has one.
        "weapon_pistol" => state.pistol.class == "weapon_pistol",
        "weapon_pistol_magnum" => {
            let m = model.to_ascii_lowercase();
            !m.contains("coach") && !m.contains("mechanic") && state.pistol.class != "weapon_pistol_magnum"
        }
        _ => rules.weapons.get(class).is_some_and(|w| {
            let held = state.primary.as_ref().and_then(|g| rules.weapons.get(&g.class).map(|info| (g, info)));
            let mode = crate::game_modes::current();
            bot_wants_gun(
                Character::of(model),
                held.map(|(g, info)| HeldGun {
                    class: &g.class,
                    tier: info.tier,
                    weapon_type: &info.weapon_type,
                    ammo: g.ammo + g.reserve,
                    max_carry: info.reserve_capacity(),
                }),
                w,
                // GetExtraAmmoCount: a dropped gun's own reserve; a weapon
                // spawn's gun comes with a full one.
                ground.map_or(w.reserve_capacity(), |g| g.reserve),
                mode.player_zombies,
                mode.base == crate::game_modes::Base::Survival,
            )
        }),
    }
}
/// The survivor whose preferences IsFavoriteWeapon applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Character {
    /// Nick, Rochelle, Bill, Louis (the default case).
    Rifleman,
    /// Ellis, Zoey.
    Sniper,
    Coach,
    /// Francis.
    Biker,
}
impl Character {
    pub(crate) fn of(model: &str) -> Self {
        let m = model.to_ascii_lowercase();
        if m.contains("mechanic") || m.contains("teenangst") {
            Self::Sniper
        } else if m.contains("coach") {
            Self::Coach
        } else if m.contains("biker") {
            Self::Biker
        } else {
            Self::Rifleman
        }
    }
}
pub(crate) struct HeldGun<'a> {
    pub class: &'a str,
    pub tier: u8,
    pub weapon_type: &'a str,
    /// Clip1 + reserve.
    pub ammo: u32,
    /// GetAmmoDef()->MaxCarry for its ammo type.
    pub max_carry: u32,
}
fn is_primary(w: &crate::game_state::Weapon) -> bool {
    matches!(w.weapon_type.as_str(), "rifle" | "shotgun" | "sniper_rifle" | "smg")
        || matches!(w.class.as_str(), "weapon_grenade_launcher" | "weapon_rifle_m60")
}
/// ScavengeScan (survivorscavenge.cpp) for a primary-slot gun: EnumList's
/// same-weapon rule, ChooseItem's tier rules with m_bPrimaryWeaponLowOnAmmo
/// (clip + reserve < MaxCarry / 3) and IsFavoriteWeapon, then "don't pick
/// up any primary weapon unless it has ample ammo" (>= MaxCarry / 4 extra)
/// while already holding one. No human spectator is assumed (an idle
/// human's bot keeps its tier-two gun).
pub(crate) fn bot_wants_gun(
    character: Character,
    held: Option<HeldGun>,
    candidate: &crate::game_state::Weapon,
    ground_ammo: u32,
    player_zombies: bool,
    survival: bool,
) -> bool {
    if !is_primary(candidate) {
        return false;
    }
    let low = held.as_ref().is_some_and(|h| h.ammo < h.max_carry / 3);
    if held.as_ref().is_some_and(|h| h.class == candidate.class) && !low {
        return false;
    }
    let has_tier = |tier: u8| held.as_ref().is_some_and(|h| h.tier == tier);
    let has_type = |kind: &str| held.as_ref().is_some_and(|h| h.weapon_type == kind);
    match candidate.tier {
        1 => {
            if (has_tier(1) || has_tier(2)) && !low {
                return false;
            }
        }
        2 => {
            if has_tier(2) && !low && !favorite(character, candidate, &has_tier, &has_type, player_zombies, survival) {
                return false;
            }
        }
        _ => return false,
    }
    held.is_none() || ground_ammo >= candidate.reserve_capacity() / 4
}
fn favorite(
    character: Character,
    candidate: &crate::game_state::Weapon,
    has_tier: &dyn Fn(u8) -> bool,
    has_type: &dyn Fn(&str) -> bool,
    player_zombies: bool,
    survival: bool,
) -> bool {
    let tier_two = candidate.tier == 2;
    let kind = candidate.weapon_type.as_str();
    let wanted = |t: &str| kind == t && (!has_type(t) || !has_tier(2));
    match character {
        Character::Sniper => {
            tier_two
                && if player_zombies || survival {
                    wanted("shotgun")
                } else {
                    kind == "sniper_rifle" && !has_type("sniper_rifle")
                }
        }
        Character::Coach => {
            if tier_two {
                wanted("shotgun")
            } else {
                kind == "shotgun" && !has_type("shotgun") && !has_tier(2)
            }
        }
        Character::Biker => tier_two && wanted("shotgun"),
        Character::Rifleman => tier_two && wanted("rifle"),
    }
}
/// Retail SurvivorCollectObject ("Scavenging something"), from server.dll
/// build a93ec916: the decision FUN_1039d480, candidate gathering
/// FUN_103a4ef0 / FUN_103a4c90, and the SurvivorUseObject base
/// (Update FUN_103b2830, use range FUN_103b25c0, use timer FUN_103b3280).
/// - The bot looks again every RandomFloat(0.5, 1) s, and only once it has
///   not been fighting for 2 s (FUN_10303160 >= 2.0).
/// - Candidates are items within a 420-unit box around the bot, at most
///   250 units above or 750 below it, with no infected within 250 units,
///   that the bot wants and no other bot is collecting. While the human
///   stands in a checkpoint only items in a checkpoint count. The closest
///   one is chosen, then rejected (no scavenging this time) unless the bot
///   stands in a checkpoint or the item's NAV area is at most 250 flow units
///   ahead of / 750 behind the bot's and the item is within
///   sb_max_scavenge_separation (750) of the human (FUN_1039d480).
/// - The bot walks to it, uses it inside 75 units and stands for 1 s.
/// - It gives up when the item is gone or taken, or the bot starts fighting
///   ("Situation changed - giving up").
/// - Before starting and then every RandomFloat(0, 1) s while walking, it
///   checks for a NAV path to the item (FUN_103b2660 -> FUN_1039a450) and
///   gives up when there is none ("giving up, object is UNREACHABLE"); the
///   item's area is the nearest within 200 units.
/// - Stuck on the way (NextBot StuckMonitor: still within 100 units of
///   the same spot after 100 / (0.1 * 220 + 0.1) s of trying to move), the
///   bot collects the item anyway and finishes (OnStuck 103ad4b0: "collected
///   %s because path to it failed!").
/// Not modelled: turning to face the item (dot 0.7) before using it.
pub mod scavenge {
    use super::*;
    use crate::collision::UNIT;
    use l4d2r_game_core::random::UniformRandomStream;

    pub const CHECK_INTERVAL: [f32; 2] = [0.5, 1.];
    pub const CALM: f32 = 2.;
    pub const SEARCH: f32 = 420. * UNIT;
    pub const ABOVE: f32 = 250. * UNIT;
    pub const BELOW: f32 = 750. * UNIT;
    pub const SEPARATION: f32 = 750. * UNIT;
    /// Flow window around the bot's own NAV area (Source units; server
    /// 1060dc0c / 105df604).
    pub const FLOW_AHEAD: f32 = 250.;
    pub const FLOW_BEHIND: f32 = 750.;
    pub const INFECTED_CLEARANCE: f32 = 250. * UNIT;
    pub const USE_RANGE: f32 = 75. * UNIT;
    pub const USE_TIME: f32 = 1.;
    /// NextBot STUCK_RADIUS (Source units) and the escape time at the
    /// survivor run speed: STUCK_RADIUS / (0.1 * 220 + 0.1).
    pub const STUCK_RADIUS: f32 = 100. * UNIT;
    pub const STUCK_TIME: f32 = 100. / (0.1 * 220. + 0.1);

    #[derive(Clone, Copy)]
    struct Bot {
        target: Option<(Entity, Vec3)>,
        check_in: f32,
        /// Seconds since the bot last had a threat in its sights.
        calm: f32,
        /// Standing after a use (the 1 s use timer).
        using: f32,
        /// Seconds to the next reachability check of the target.
        reach_in: f32,
        /// Stuck monitor: anchor position and seconds spent near it.
        anchor: Vec3,
        stuck_for: f32,
        /// Stuck: collect the target where it is (retail OnStuck).
        stuck: bool,
    }
    impl Default for Bot {
        fn default() -> Self {
            Self {
                target: None,
                check_in: 0.,
                calm: CALM,
                using: 0.,
                reach_in: 0.,
                anchor: Vec3::ZERO,
                stuck_for: 0.,
                stuck: false,
            }
        }
    }
    #[derive(Resource)]
    pub struct Scavenge {
        bots: Vec<Bot>,
        rng: UniformRandomStream,
    }
    impl Default for Scavenge {
        fn default() -> Self {
            Self {
                bots: vec![],
                rng: UniformRandomStream::new(0x5ca7),
            }
        }
    }
    impl Scavenge {
        fn bot(&mut self, index: usize) -> &mut Bot {
            if self.bots.len() <= index {
                self.bots.resize(index + 1, Bot::default());
            }
            &mut self.bots[index]
        }
        /// The item bot `index` is collecting.
        pub fn target(&self, index: usize) -> Option<Entity> {
            self.bots.get(index).and_then(|b| b.target).map(|(e, _)| e)
        }
        /// Where the bot is heading to collect, or where it stands while
        /// using an item.
        pub fn goal(&self, index: usize, position: Vec3) -> Option<Vec3> {
            let bot = self.bots.get(index)?;
            if bot.using > 0. {
                return Some(position);
            }
            bot.target.map(|(_, at)| at)
        }
        /// Bot `index` is stuck on the way to its item and collects it
        /// where it is.
        pub fn stuck(&self, index: usize) -> bool {
            self.bots.get(index).is_some_and(|b| b.stuck && b.target.is_some())
        }
        /// Seconds since bot `index` last had a threat in its sights.
        pub fn calm(&self, index: usize) -> f32 {
            self.bots.get(index).map_or(f32::INFINITY, |b| b.calm)
        }
        /// The bot has a threat in its sights this tick.
        pub fn fighting(&mut self, index: usize) {
            let bot = self.bot(index);
            bot.calm = 0.;
            bot.target = None;
        }
        /// The bot picked its item up.
        pub fn used(&mut self, index: usize) {
            let bot = self.bot(index);
            bot.target = None;
            bot.stuck = false;
            bot.using = USE_TIME;
        }
        fn forget(&mut self, index: usize) {
            let bot = self.bot(index);
            bot.target = None;
            bot.using = 0.;
        }
    }

    // The opening roof is at Source Z 2848; the first lower landing is
    // Z 2752. While the human is up top, retail does not send bots to pick
    // up things downstairs. Keep a margin for roof geometry and steps.
    fn hotel_scavenge_floor(map: &std::path::Path, leader: Option<Vec3>) -> Option<f32> {
        const FLOOR: f32 = 2800. * UNIT;
        (map.file_stem().is_some_and(|name| name == "c1m1_hotel")
            && leader.is_some_and(|point| point.y >= FLOOR))
            .then_some(FLOOR)
    }

    #[test]
    fn hotel_scavenge_boundary_releases_when_leader_descends() {
        let map = std::path::Path::new("c1m1_hotel.bsp");
        assert!(hotel_scavenge_floor(map, Some(Vec3::Y * 2848. * UNIT)).is_some());
        assert!(hotel_scavenge_floor(map, Some(Vec3::Y * 2752. * UNIT)).is_none());
        assert!(hotel_scavenge_floor(std::path::Path::new("c1m2_streets.bsp"),
            Some(Vec3::Y * 2848. * UNIT)).is_none());
    }

    pub fn update(
        time: Res<Time<Fixed>>,
        state: Res<Match>,
        body: Single<&crate::game::Body>,
        rules: Res<Rules>,
        squad: Res<Squad>,
        mut scavenge: ResMut<Scavenge>,
        session: Option<Res<crate::campaign_settings::SessionSettings>>,
        collision: Option<Res<crate::collision::Collision>>,
        pickups: Query<(Entity, &Pickup, Option<&PickupMapEntity>), Without<Taken>>,
        stocks: Query<&Stock>,
        enemies: Query<(&Transform, &crate::game::Enemy)>,
        navigation: Option<Res<crate::l4d2r_navigation::Navigation>>,
        logic: Option<Res<crate::l4d2r_cinematic::MapLogic>>,
        director: Option<Res<crate::source_director::Director>>,
        dropped: Query<&Dropped>,
        claims: Query<&crate::upgrades::Claims>,
    ) {
        let _timing = crate::performance::scope("loot::scavenge");
        if state.infected || state.paused || crate::game_state::bots_stopped() {
            return;
        }
        let dt = time.delta_secs();
        let leader = (!state.dead).then_some(body.feet);
        let roof_floor = session.as_ref().and_then(|s| hotel_scavenge_floor(&s.map, leader));
        let roof_route_ok = |from: Vec3, to: Vec3| {
            roof_floor.is_none_or(|floor| {
                from.y >= floor && to.y >= floor
                    && navigation.as_ref().and_then(|n| n.survivor_path_above(from, to, floor)) != Some(false)
            })
        };
        // The table's item origin is not a place the bot can stand. Find
        // clear footing within use range instead, while keeping the entire
        // shortlisted path on the roof. Keep stock handling on the item.
        let pickup_approach = |from: Vec3, item: Vec3| -> Option<Vec3> {
            let Some(floor) = roof_floor else { return Some(item) };
            if from.y < floor || item.y < floor { return None; }
            let (Some(c), Some(nav)) = (collision.as_ref(), navigation.as_ref()) else {
                return roof_route_ok(from, item).then_some(item);
            };
            let height = crate::collision::HEIGHT;
            let directions = [
                Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z,
                Vec3::new(1., 0., 1.), Vec3::new(-1., 0., 1.),
                Vec3::new(1., 0., -1.), Vec3::new(-1., 0., -1.),
            ];
            let above = item.with_y(floor + 60. * UNIT);
            let mut candidates: Vec<_> = std::iter::once(above)
                .chain([32., 48., 58.].into_iter().flat_map(|radius| {
                    directions.into_iter().map(move |d| above + d.normalize() * (radius * UNIT))
                }))
                .map(|p| c.snap_ground(p, height))
                .filter(|p| p.y >= floor && p.distance(item) < USE_RANGE - 4. * UNIT
                    && c.clear_hull(*p, height) && c.grounded(*p, height)
                    && nav.area_index(*p).is_some()
                    && c.trace(*p + Vec3::Y, item + Vec3::Y * 0.2, Vec3::ZERO).fraction > 0.99)
                .collect();
            candidates.sort_by(|a, b| a.distance_squared(from).total_cmp(&b.distance_squared(from)));
            candidates.into_iter().find(|p| roof_route_ok(from, *p))
        };
        let leader_in_checkpoint = leader
            .and_then(|l| navigation.as_ref().and_then(|n| n.checkpoint_at(l)))
            .unwrap_or(false);
        let infected: Vec<Vec3> = enemies
            .iter()
            .filter(|(_, e)| e.health > 0.)
            .map(|(t, _)| t.translation)
            .collect();
        let wanted = |state: &Match, model: &str, who: usize, e: Entity, p: &Pickup, binding: Option<&PickupMapEntity>| {
            claims.get(e).map_or(true, |c| who >= 4 || !c.0[who])
                && pickup_active(binding, logic.as_deref())
                && stocks.get(e).map_or(true, |s| s.remaining != 0)
                && bot_wants(state, model, &p.class, dropped.get(e).ok().and_then(|d| d.0.as_ref()), &rules)
        };
        for (index, member) in squad.0.iter().enumerate() {
            if member.state.dead
                || member.state.incap
                || member.state.pinned
                || member.state.action > 0.
                || leader.is_none()
            {
                scavenge.forget(index);
                continue;
            }
            let bot = scavenge.bot(index);
            bot.calm += dt;
            bot.using = (bot.using - dt).max(0.);
            // Drop a target that is gone, taken or no longer wanted.
            if let Some((e, _)) = bot.target {
                if !pickups
                    .get(e)
                    .is_ok_and(|(e, p, binding)| {
                        wanted(&member.state, &member.model, index + 1, e, p, binding)
                            && roof_floor.is_none_or(|floor| member.position.y >= floor && p.origin.y >= floor)
                    })
                {
                    bot.target = None;
                }
            }
            // NextBot stuck monitor while walking to the item.
            if bot.target.is_some() && bot.using <= 0. && !bot.stuck {
                if member.position.distance(bot.anchor) > STUCK_RADIUS {
                    bot.anchor = member.position;
                    bot.stuck_for = 0.;
                } else {
                    bot.stuck_for += dt;
                    if bot.stuck_for > STUCK_TIME {
                        bot.stuck = true;
                    }
                }
            }
            // Retail rechecks the path every RandomFloat(0, 1) s.
            if let Some((_, at)) = bot.target.filter(|_| !bot.stuck) {
                bot.reach_in -= dt;
                if bot.reach_in <= 0. {
                    let unreachable = navigation
                        .as_ref()
                        .and_then(|n| n.survivor_reachable(member.position, at))
                        == Some(false) || !roof_route_ok(member.position, at);
                    let next = scavenge.rng.random_float(0., 1.);
                    let bot = scavenge.bot(index);
                    bot.reach_in = next;
                    if unreachable {
                        bot.target = None;
                    }
                }
            }
            let bot = scavenge.bot(index);
            if bot.target.is_some() || bot.using > 0. || bot.calm < CALM {
                continue;
            }
            bot.check_in -= dt;
            if bot.check_in > 0. {
                continue;
            }
            let leader = leader.unwrap_or(member.position);
            let taken: Vec<Entity> = (0..squad.0.len())
                .filter(|i| *i != index)
                .filter_map(|i| scavenge.target(i))
                .collect();
            let choice = pickups
                .iter()
                .filter(|(e, p, binding)| {
                    let d = p.origin - member.position;
                    d.x.abs() <= SEARCH
                        && d.z.abs() <= SEARCH
                        && d.y <= ABOVE
                        && d.y >= -BELOW.min(SEARCH)
                        && !taken.contains(e)
                        && wanted(&member.state, &member.model, index + 1, *e, p, *binding)
                        && !infected
                            .iter()
                            .any(|i| i.distance(p.origin) <= INFECTED_CLEARANCE)
                })
                .filter_map(|(e, p, _)| {
                    // The roof supply table straddles the starting checkpoint
                    // boundary. Let the squad collect here when the leader
                    // approaches, without permitting cross-floor scavenging.
                    if roof_floor.is_some()
                        && (p.origin - leader).xz().length_squared() > (128. * UNIT).powi(2)
                    {
                        return None;
                    }
                    let at = pickup_approach(member.position, p.origin)?;
                    if roof_floor.is_none() && leader_in_checkpoint && navigation.as_ref()
                        .is_some_and(|n| n.checkpoint_near(at) != Some(true))
                    {
                        return None;
                    }
                    Some((e, at, p.origin.distance_squared(member.position)))
                })
                .min_by(|a, b| a.2.total_cmp(&b.2))
                .map(|(e, at, _)| (e, at));
            // The new behaviour's first update checks the path at once and
            // gives up on an unreachable item (it is picked again, and given
            // up again, next time: the bot keeps following meanwhile).
            let in_checkpoint = navigation
                .as_ref()
                .and_then(|n| n.checkpoint_at(member.position))
                .unwrap_or(false);
            let choice = choice
                .filter(|(_, at)| {
                    roof_floor.is_some() || in_checkpoint || {
                        let flow = director.as_ref().and_then(|d| {
                            Some((d.flow_at(member.position)?, d.flow_near(*at, 200.)?))
                        });
                        flow.is_none_or(|(bot, item)| {
                            item <= bot + FLOW_AHEAD && item >= bot - FLOW_BEHIND
                        }) && at.distance(leader) <= SEPARATION
                    }
                })
                .filter(|(_, at)| {
                    navigation
                        .as_ref()
                        .and_then(|n| n.survivor_reachable(member.position, *at))
                        != Some(false)
                });
            let interval = scavenge.rng.random_float(CHECK_INTERVAL[0], CHECK_INTERVAL[1]);
            let next_reach = scavenge.rng.random_float(0., 1.);
            let bot = scavenge.bot(index);
            bot.check_in = interval;
            bot.target = choice;
            bot.reach_in = next_reach;
            bot.anchor = member.position;
            bot.stuck_for = 0.;
            bot.stuck = false;
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        fn bot_wants_test(state: &Match, model: &str, class: &str, rules: &Rules) -> bool {
            bot_wants(state, model, class, None, rules)
        }
        fn pistol_state() -> Match {
            Match::new(&crate::game_state::tests_weapon())
        }
        fn gun(class: &str, tier: u8, kind: &str) -> crate::game_state::Weapon {
            let mut w = crate::game_state::tests_weapon();
            w.class = class.into();
            w.tier = tier;
            w.weapon_type = kind.into();
            w
        }
        fn held<'a>(w: &'a crate::game_state::Weapon, ammo: u32) -> HeldGun<'a> {
            HeldGun { class: &w.class, tier: w.tier, weapon_type: &w.weapon_type, ammo, max_carry: w.reserve_capacity() }
        }
        #[test]
        fn bots_choose_guns_like_retail_scavenge_scan() {
            let smg = gun("weapon_smg", 1, "smg");
            let pump = gun("weapon_pumpshotgun", 1, "shotgun");
            let rifle = gun("weapon_rifle", 2, "rifle");
            let ak = gun("weapon_rifle_ak47", 2, "rifle");
            let spas = gun("weapon_shotgun_spas", 2, "shotgun");
            let military = gun("weapon_sniper_military", 2, "sniper_rifle");
            let gl = gun("weapon_grenade_launcher", 0, "grenade_launcher");
            use Character::*;
            let wants = |c, h: Option<HeldGun>, w: &crate::game_state::Weapon| bot_wants_gun(c, h, w, w.reserve_capacity(), false, false);
            // No primary: any tier-one or tier-two gun.
            assert!(wants(Rifleman, None, &smg));
            assert!(wants(Rifleman, None, &rifle));
            // Tier zero (the grenade launcher here) is not wanted.
            assert!(!wants(Rifleman, None, &gl));
            // Tier one held: another tier one only when low on ammo (< 650 / 3).
            assert!(!wants(Rifleman, Some(held(&smg, 400)), &pump));
            assert!(wants(Rifleman, Some(held(&smg, 200)), &pump));
            // Tier one held: tier two always.
            assert!(wants(Rifleman, Some(held(&smg, 600)), &spas));
            // The same gun only when low.
            assert!(!wants(Rifleman, Some(held(&rifle, 300)), &rifle));
            assert!(wants(Rifleman, Some(held(&rifle, 100)), &rifle));
            // Tier two held: only a favourite.
            assert!(!wants(Rifleman, Some(held(&spas, 80)), &military));
            assert!(wants(Rifleman, Some(held(&spas, 80)), &ak));
            assert!(!wants(Rifleman, Some(held(&rifle, 300)), &ak), "already has a tier-two rifle");
            assert!(wants(Biker, Some(held(&rifle, 300)), &spas));
            assert!(wants(Sniper, Some(held(&rifle, 300)), &military));
            assert!(!wants(Sniper, Some(held(&military, 150)), &spas));
            // Versus/Survival: Ellis and Zoey prefer the tier-two shotgun.
            assert!(bot_wants_gun(Sniper, Some(held(&military, 150)), &spas, 90, true, false));
            // Tier one held: never a downgrade to tier one even for Coach.
            assert!(!wants(Coach, Some(held(&rifle, 300)), &pump));
            // A dropped gun with less than MaxCarry / 4 extra is ignored.
            assert!(!bot_wants_gun(Rifleman, Some(held(&smg, 600)), &rifle, 50, false, false));
            assert!(bot_wants_gun(Rifleman, None, &rifle, 0, false, false));
            assert_eq!(Character::of("models/survivors/survivor_teenangst.mdl"), Sniper);
            assert_eq!(Character::of("models/survivors/survivor_biker.mdl"), Biker);
            assert_eq!(Character::of("models/survivors/survivor_gambler.mdl"), Rifleman);
        }
        #[test]
        fn a_bot_waits_two_calm_seconds_and_drops_its_item_to_fight() {
            let mut s = Scavenge::default();
            s.bot(0).target = Some((Entity::PLACEHOLDER, Vec3::X));
            assert_eq!(s.goal(0, Vec3::ZERO), Some(Vec3::X));
            s.fighting(0);
            assert_eq!(s.target(0), None);
            assert_eq!(s.bots[0].calm, 0.);
            s.used(0);
            assert_eq!(s.goal(0, Vec3::Y), Some(Vec3::Y), "stands while using");
        }
        #[test]
        fn bots_want_what_retail_bots_collect() {
            let rules = Rules {
                pistol: crate::game_state::tests_weapon(),
                weapons: Default::default(),
            };
            let mut state = pistol_state();
            assert!(bot_wants_test(&state, "", "weapon_pain_pills", &rules));
            state.pills = true;
            assert!(!bot_wants_test(&state, "", "weapon_pain_pills", &rules));
            assert!(!bot_wants_test(&state, "", "weapon_adrenaline", &rules));
            assert!(bot_wants_test(&state, "", "weapon_first_aid_kit", &rules));
            // Secondaries (ChooseItem pistol / magnum branches).
            assert!(bot_wants_test(&state, "", "weapon_pistol", &rules));
            assert!(bot_wants_test(&state, "survivor_gambler", "weapon_pistol_magnum", &rules));
            assert!(!bot_wants_test(&state, "models/survivors/survivor_coach.mdl", "weapon_pistol_magnum", &rules));
            assert!(!bot_wants_test(&state, "models/survivors/survivor_mechanic.mdl", "weapon_pistol_magnum", &rules));
            state.pistol.class = "weapon_pistol_dual".into();
            assert!(!bot_wants_test(&state, "", "weapon_pistol", &rules));
            state.pistol.class = "weapon_pistol_magnum".into();
            assert!(!bot_wants_test(&state, "", "weapon_pistol", &rules), "a magnum cannot be dual wielded");
            assert!(!bot_wants_test(&state, "", "weapon_pistol_magnum", &rules));
            // A dropped tier-two rifle needs MaxCarry / 4 (90) extra rounds
            // while the bot already holds a primary.
            let mut rifle = crate::game_state::tests_weapon();
            rifle.class = "weapon_rifle".into();
            rifle.tier = 2;
            rifle.weapon_type = "rifle".into();
            let mut smg = rifle.clone();
            smg.class = "weapon_smg".into();
            smg.tier = 1;
            smg.weapon_type = "smg".into();
            let rules = Rules {
                pistol: crate::game_state::tests_weapon(),
                weapons: std::collections::HashMap::from([(rifle.class.clone(), rifle), (smg.class.clone(), smg)]),
            };
            state.primary = Some(Gun { laser: false, ammo_upgrade: None, upgraded_rounds: 0, class: "weapon_smg".into(), ammo: 50, reserve: 600 });
            let ground = |reserve| Gun { laser: false, ammo_upgrade: None, upgraded_rounds: 0, class: "weapon_rifle".into(), ammo: 50, reserve };
            assert!(!bot_wants(&state, "", "weapon_rifle", Some(&ground(80)), &rules));
            assert!(bot_wants(&state, "", "weapon_rifle", Some(&ground(90)), &rules));
            state.primary = None;
            assert!(bot_wants(&state, "", "weapon_rifle", Some(&ground(0)), &rules), "no primary: any ammo");
        }
        #[test]
        fn retail_scavenge_ranges() {
            assert!((SEARCH / UNIT - 420.).abs() < 1e-3);
            assert!((SEPARATION / UNIT - 750.).abs() < 1e-3);
            assert!((USE_RANGE / UNIT - 75.).abs() < 1e-3);
        }
    }
}

#[cfg(test)]
mod placement_tests {
    use super::*;
    #[test]
    fn a_bot_drops_the_gun_it_replaces() {
        let pistol = crate::game_state::tests_weapon();
        let mut rifle = pistol.clone();
        rifle.class = "weapon_rifle".into();
        rifle.tier = 2;
        rifle.weapon_type = "rifle".into();
        let mut smg = pistol.clone();
        smg.class = "weapon_smg".into();
        smg.tier = 1;
        smg.weapon_type = "smg".into();
        let mut member = crate::game_state::Companion {
            state: Match::new(&pistol),
            position: Vec3::ZERO,
            spawn: Vec3::ZERO,
            model: String::new(),
            vertical: 0.,
            cooldown: 0.,
            revive_time: 0.,
            aim: Vec3::NEG_Z,
        };
        member.state.primary = Some(Gun {
            laser: true,
            ammo_upgrade: None,
            upgraded_rounds: 0,
            class: "weapon_smg".into(),
            ammo: 50,
            reserve: 600,
        });
        let mut state = Match::new(&pistol);
        state.paused = false;
        let mut app = App::new();
        app.insert_resource(state)
            .insert_resource(Rules {
                pistol: pistol.clone(),
                weapons: std::collections::HashMap::from([(rifle.class.clone(), rifle), (smg.class.clone(), smg)]),
            })
            .insert_resource(Squad(vec![member]))
            .insert_resource(crate::collision::Collision::default())
            .add_systems(Update, bot_pickups);
        app.world_mut().spawn(Pickup { class: "weapon_rifle".into(), origin: Vec3::ZERO });
        app.update();
        let held = app.world().resource::<Squad>().0[0].state.primary.clone().unwrap();
        assert_eq!(held.class, "weapon_rifle");
        let mut q = app.world_mut().query::<(&Pickup, &Dropped)>();
        let drops: Vec<_> = q.iter(app.world()).map(|(p, d)| (p.class.clone(), d.0.clone())).collect();
        assert_eq!(drops.len(), 1);
        assert_eq!(drops[0].0, "weapon_smg");
        // The dropped gun keeps its own ammo and laser.
        assert!(drops[0].1.as_ref().is_some_and(|g| g.laser && g.ammo == 50 && g.reserve == 600));
        // Behind the bot (it faces -Z).
        let mut q = app.world_mut().query::<(&Pickup, &Transform)>();
        assert!(q.iter(app.world()).any(|(p, t)| p.class == "weapon_smg" && t.translation.z > 0.));
    }
    #[test]
    fn bots_share_finite_weapon_stock_and_refill_without_consuming_ammo_piles() {
        let pistol = crate::game_state::tests_weapon();
        let mut rifle = pistol.clone();
        rifle.class = "weapon_rifle".into();
        rifle.clip = 50;
        // weapon_rifle.txt: "Tier" "2", "WeaponType" "rifle".
        rifle.tier = 2;
        rifle.weapon_type = "rifle".into();
        let mut app = App::new();
        let mut state = Match::new(&pistol);
        state.paused = false;
        let member = || crate::game_state::Companion {
            state: Match::new(&pistol),
            position: Vec3::ZERO,
            spawn: Vec3::ZERO,
            model: String::new(),
            vertical: 0.,
            cooldown: 0.,
            revive_time: 0.,
            aim: Vec3::NEG_Z,
        };
        app.insert_resource(state)
            .insert_resource(Rules {
                pistol: pistol.clone(),
                weapons: std::collections::HashMap::from([(rifle.class.clone(), rifle)]),
            })
            .insert_resource(Squad(vec![member(), member()]))
            .insert_resource(crate::collision::Collision::default())
            .add_systems(Update, bot_pickups);
        let pickup = app
            .world_mut()
            .spawn((
                Pickup {
                    class: "weapon_rifle".into(),
                    origin: Vec3::ZERO,
                },
                Stock {
                    initial: 1,
                    remaining: 1,
                },
            ))
            .id();
        app.update();
        assert_eq!(
            app.world()
                .resource::<Squad>()
                .0
                .iter()
                .filter(|m| m.state.primary.is_some())
                .count(),
            1
        );
        assert_eq!(app.world().get::<Stock>(pickup).unwrap().remaining, 0);
        assert!(app.world().get::<Taken>(pickup).is_some());
        app.world_mut().resource_mut::<Squad>().0[0]
            .state
            .primary
            .as_mut()
            .unwrap()
            .reserve = 0;
        let ammo = app
            .world_mut()
            .spawn((
                Pickup {
                    class: "weapon_ammo".into(),
                    origin: Vec3::ZERO,
                },
                Stock {
                    initial: -1,
                    remaining: -1,
                },
            ))
            .id();
        app.update();
        assert!(
            app.world().resource::<Squad>().0[0]
                .state
                .primary
                .as_ref()
                .unwrap()
                .reserve
                > 0
        );
        assert_eq!(app.world().get::<Stock>(ammo).unwrap().remaining, -1);
        assert!(app.world().get::<Taken>(ammo).is_none());
    }
    #[test]
    fn hotel_rooftop_axes_stay_above_the_authored_roof() {
        let root =
            std::path::Path::new(r"C:\Program Files (x86)\Steam\steamapps\common\Left 4 Dead 2");
        if !root.exists() {
            return;
        }
        let path = root.join("left4dead2/maps/c1m1_hotel.bsp");
        let logic = crate::l4d2r_cinematic::MapLogic::load(root, &path, true).unwrap();
        let mut collision = crate::collision::Collision::load(&path).unwrap();
        collision.enable_l4d2r(root, &logic).unwrap();
        let mut assets = crate::source_assets::SourceAssets::new(root, vec![]).unwrap();
        let model = "models/weapons/melee/w_fireaxe.mdl";
        let mut draws = crate::studio::load(&mut assets, model, 0, 0).unwrap();
        let pose = crate::studio::pose::sample_l4d2r(&mut assets, model, &["idle"], 0.).unwrap();
        crate::studio::pose::apply(&mut assets, model, &mut draws, &pose, false).unwrap();
        let mut checked = 0;
        for e in &logic.world.ents {
            if e.me.classname != "weapon_melee_spawn"
                || e.me.kv("melee_weapon") != Some("fireaxe")
                || e.me.origin.z < 2840.
            {
                continue;
            }
            let transform = crate::l4d2r_cinematic::transform(logic.world.world_matrix(e.me.index));
            let origin = transform.translation;
            let mut lo = Vec3::splat(f32::INFINITY);
            let mut hi = Vec3::splat(f32::NEG_INFINITY);
            for p in draws.iter().flat_map(|d| &d.positions) {
                let p = transform.transform_point(Vec3::from_array(*p)) - origin;
                lo = lo.min(p);
                hi = hi.max(p);
            }
            let placed = spawn_position(&collision, "weapon_melee_fireaxe", origin, lo, hi);
            println!(
                "Roof axe: original={origin:?} bottom={} placed={placed:?} bottom={}",
                origin.y + lo.y,
                placed.y + lo.y
            );
            assert!(
                placed.y + lo.y >= origin.y + lo.y - 0.02,
                "Authored roof axe was buried: {origin:?} -> {placed:?}"
            );
            assert!(
                (placed.y + lo.y - 2848. * crate::collision::UNIT).abs() < 0.02,
                "The complete posed axe must rest on the visible rooftop"
            );
            checked += 1;
        }
        assert_eq!(checked, 2);
    }
    #[test]
    fn positive_and_negative_pivots_settle_the_visible_geometry() {
        let floor = crate::collision::Collision::test_solid_floor();
        for bottom in [-0.3, 0.2] {
            let lo = Vec3::new(-0.1, bottom, -0.1);
            let hi = lo + Vec3::splat(0.2);
            let p = supported_position(&floor, Vec3::Y, lo, hi).unwrap();
            assert!((p.y + bottom - 0.004).abs() < 0.001);
            assert_eq!(p.x, 0.);
            assert_eq!(p.z, 0.);
        }
        assert!(
            supported_position(
                &crate::collision::Collision::default(),
                Vec3::Y,
                Vec3::ZERO,
                Vec3::ONE
            )
            .is_none()
        );
    }
    #[test]
    fn owned_pills_and_throwables_use_their_posed_rotated_bottom() {
        let root =
            std::path::Path::new(r"C:\Program Files (x86)\Steam\steamapps\common\Left 4 Dead 2");
        if !root.exists() {
            return;
        }
        let mut assets = crate::source_assets::SourceAssets::new(root, vec![]).unwrap();
        let floor = crate::collision::Collision::test_solid_floor();
        for class in [
            "weapon_pain_pills",
            "weapon_pipe_bomb",
            "weapon_molotov",
            "weapon_adrenaline",
        ] {
            let script = assets.read(&format!("scripts/{class}.txt")).unwrap();
            let path = crate::scene::pickup_model(&String::from_utf8_lossy(&script)).unwrap();
            let mut draws = crate::studio::load(&mut assets, &path, 0, 0).unwrap();
            let pose =
                crate::studio::pose::sample_l4d2r(&mut assets, &path, &["idle"], 0.).unwrap();
            crate::studio::pose::apply(&mut assets, &path, &mut draws, &pose, false).unwrap();
            for rotation in [Quat::IDENTITY, Quat::from_rotation_z(0.5)] {
                let mut lo = Vec3::splat(f32::INFINITY);
                let mut hi = Vec3::splat(f32::NEG_INFINITY);
                for p in draws.iter().flat_map(|d| &d.positions) {
                    let p = rotation * Vec3::from_array(*p);
                    lo = lo.min(p);
                    hi = hi.max(p);
                }
                let placed = supported_position(&floor, Vec3::Y, lo, hi).unwrap();
                assert!(
                    (placed.y + lo.y - 0.004).abs() < 0.001,
                    "{class} floated above the support"
                );
            }
        }
    }
    #[test]
    fn consuming_an_offset_pickup_hides_all_owner_draws() {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = App::new();
        let pickup = app
            .world_mut()
            .spawn((
                Pickup {
                    class: "weapon_pain_pills".into(),
                    origin: Vec3::Y,
                },
                stock(1),
                Visibility::Inherited,
            ))
            .id();
        let draw = app
            .world_mut()
            .spawn((
                Name::new("weapon_item_spawn"),
                Transform::from_xyz(0., -0.5, 0.),
                PickupOwner(pickup),
                Visibility::Inherited,
            ))
            .id();
        app.world_mut()
            .run_system_once(
                move |mut commands: Commands,
                      mut stocks: Query<&mut Stock>,
                      rendered: Query<
                    (Entity, &Name, &Transform, Option<&PickupOwner>),
                    Without<Pickup>,
                >| {
                    assert!(consume(
                        &mut commands,
                        pickup,
                        "weapon_pain_pills",
                        Vec3::Y,
                        &mut stocks,
                        &rendered
                    ));
                },
            )
            .unwrap();
        assert!(app.world().get::<Taken>(draw).is_some());
        assert_eq!(
            *app.world().get::<Visibility>(draw).unwrap(),
            Visibility::Hidden
        );
    }
}


#[cfg(test)]
mod empty_m60_tests {
    use super::*;
    #[test]
    fn empty_model_holds_then_fades_over_32_retail_ticks() {
        assert_eq!(empty_m60_alpha(0.), 1.);
        assert_eq!(empty_m60_alpha(2.), 1.);
        assert!((empty_m60_alpha(2. + 16. / 30.) - 0.5).abs() < 1e-6);
        assert_eq!(empty_m60_alpha(2. + 32. / 30. + 0.001), 0.);
    }
}
