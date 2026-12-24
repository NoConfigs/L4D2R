//! Props created at runtime by console commands (`prop_dynamic_create`,
//! `prop_physics_create`, `ent_create` with a model; retail testscripts and
//! the world editor). Their model, materials and textures load on demand,
//! cached per model; collision comes from the model's .phy pieces and its
//! .mdl bounds, as the map loader does for map props.
use bevy::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

pub(crate) type Draws = Vec<(Handle<Mesh>, Handle<crate::viewer::SourceMaterial>)>;

pub(crate) struct ModelGeometry {
    damage: crate::source_breakables::ModelDamage,
    rigid: Option<RigidModel>,
    pub(crate) hull: Option<([f32; 3], [f32; 3])>,
    bounds: Option<(l4d2r_math::Vec3, l4d2r_math::Vec3)>,
    pieces: Option<Arc<Vec<l4d2_formats::phy::Convex>>>,
}

struct RigidModel {
    solid: crate::physics_data::Solid,
    shape: l4d2_formats::phy::PhySolid,
    range: std::ops::Range<usize>,
    hulls: std::sync::OnceLock<Vec<crate::rigid_contact::Hull>>,
}

impl ModelGeometry {
    pub(crate) fn rigid_body(&self) -> Option<(&crate::physics_data::Solid,
        &l4d2_formats::phy::PhySolid, &[crate::rigid_contact::Hull])>
    {
        let rigid = self.rigid.as_ref()?;
        let pieces = self.pieces.as_ref()?.get(rigid.range.clone())?;
        let hulls = rigid.hulls.get_or_init(|| pieces.iter().map(crate::rigid_contact::Hull::native).collect());
        Some((&rigid.solid, &rigid.shape, hulls))
    }

    pub(crate) fn has_collision(&self) -> bool {
        self.pieces.is_some()
    }
    pub(crate) fn load(assets: &mut crate::source_assets::SourceAssets, model: &str,
        bases: &crate::source_breakables::PropBases) -> Self {
        let mut damage = crate::source_breakables::ModelDamage::default();
        let header = assets.read(model).ok().and_then(|bytes| {
            if let Some(node) = crate::source_breakables::model_keyvalues(&bytes) {
                damage = crate::source_breakables::ModelDamage::parse(&node, &bytes, bases);
            }
            l4d2_formats::mdl::read_header_bounds(&bytes)
        });
        // CreatePhysicsProp sweeps the unmodified model hull, including a
        // zero-size hull. View bounds are only a fallback for other users.
        let hull = header.map(|(lo, hi, _, _)| (lo, hi));
        let bounds = header.map(|(lo, hi, vlo, vhi)| {
            let (lo, hi) = if lo == hi { (vlo, vhi) } else { (lo, hi) };
            (l4d2r_math::Vec3::from_array(lo), l4d2r_math::Vec3::from_array(hi))
        });
        let mut rigid = None;
        let pieces = model.strip_suffix(".mdl").and_then(|stem| {
            let bytes = assets.read(&format!("{stem}.phy")).ok()?;
            let shapes = l4d2_formats::phy::parse_phy(&bytes).ok()?;
            // Keep mass properties and the selected solid's convex range.
            // The trace cache owns the vertices, shared by all instances.
            let solid = crate::physics_data::text(&bytes).ok()
                .and_then(|text| crate::physics_data::Profile::parse(text).solids.into_iter().next());
            if let Some(solid) = solid {
                if let Some(shape) = shapes.get(solid.index).filter(|s| !s.convexes.is_empty()) {
                    let first: usize = shapes[..solid.index].iter().map(|s| s.convexes.len()).sum();
                    rigid = Some(RigidModel {
                        solid, range: first..first + shape.convexes.len(),
                        shape: l4d2_formats::phy::PhySolid { mass_properties: shape.mass_properties, ..default() },
                        hulls: default(),
                    });
                }
            }
            let pieces: Vec<_> = shapes.into_iter().flat_map(|solid| solid.convexes).collect();
            (!pieces.is_empty()).then(|| Arc::new(pieces))
        });
        Self { hull, bounds, pieces, rigid, damage }
    }
}

impl crate::l4d2r_cinematic::MapLogic {
    /// Install collision once per spawn batch, even when no renderer runs.
    pub(crate) fn prepare_runtime_geometry(&mut self) -> bool {
        if self.world.cine.pending_geometry.is_empty() { return false; }
        let mut assets = None;
        let mut changed = false;
        for &id in &self.world.cine.pending_geometry {
            let Some(model) = self.world.ents.get(id).filter(|e| e.alive)
                .and_then(|e| e.me.mdl.as_ref()) else { continue };
            let path = model.replace('\\', "/").to_ascii_lowercase();
            let data = match self.runtime_geometry.entry(path) {
                std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::hash_map::Entry::Vacant(entry) => {
                    if assets.is_none() {
                        let Ok(source) = crate::source_assets::SourceAssets::new(&self.asset_root, vec![])
                            else { return changed };
                        assets = Some(source);
                    }
                    let geometry = ModelGeometry::load(assets.as_mut().unwrap(), entry.key(), &self.prop_bases);
                    entry.insert(geometry)
                }
            };
            if data.damage.no_force {
                self.world.no_damage_force_models.insert(model.clone());
            }
            if data.damage.immune {
                self.world.melee_immune_models.insert(model.clone());
            }
            let entity = &mut self.world.ents[id];
            if matches!(entity.me.classname.as_str(), "prop_physics" | "prop_physics_override"
                | "prop_physics_multiplayer" | "prop_dynamic" | "prop_dynamic_override")
                && entity.me.kv_i32("unbreakable") != Some(1)
                && !self.world.durability.contains_key(&id) {
                if let Some(d) = data.damage.durability(entity, None) {
                    entity.kind = l4d2r_game_core::entities::Kind::Breakable { health: d.health };
                    self.world.durability.insert(id, d);
                }
            }
            if let Some(bounds) = data.bounds {
                self.prop_bounds.insert(id, bounds);
                changed = true;
            }
            if let Some(pieces) = &data.pieces {
                if self.world.ents[id].me.classname.starts_with("prop_physics") {
                    let lo = pieces.iter().fold(l4d2r_math::Vec3::splat(f32::MAX), |v, p| v.min(p.mins));
                    let hi = pieces.iter().fold(l4d2r_math::Vec3::splat(f32::MIN), |v, p| v.max(p.maxs));
                    self.prop_bounds.insert(id, (lo, hi));
                    self.physics.register_runtime(&self.world, id, data);
                }
                self.prop_shapes.insert(id, pieces.clone());
                changed = true;
            }
        }
        self.world.cine.pending_geometry.clear();
        changed
    }
}

#[derive(Resource, Default)]
pub struct RuntimeModels {
    generation: Option<u64>,
    models: HashMap<String, Option<Draws>>,
    /// Entities waiting for their draws, and those already drawn.
    pending: Vec<usize>,
    drawn: HashMap<usize, Vec<Entity>>,
    /// rendercolor applied to each drawn prop.
    tints: HashMap<usize, [u8; 3]>,
}

pub fn install(app: &mut App) {
    app.init_resource::<RuntimeModels>()
        .add_systems(Update, (present, tint).chain().after(crate::game_menu::update));
}

fn texture(assets: &mut crate::source_assets::SourceAssets, images: &mut Assets<Image>, path: &str, srgb: bool) -> Option<Handle<Image>> {
    let t = crate::vtf::decode(&assets.read(path).ok()?, 2048).ok()?;
    Some(images.add(Image::new(
        bevy::render::render_resource::Extent3d { width: t.width, height: t.height, depth_or_array_layers: 1 },
        bevy::render::render_resource::TextureDimension::D2,
        t.rgba,
        if srgb {
            bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb
        } else {
            bevy::render::render_resource::TextureFormat::Rgba8Unorm
        },
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    )))
}

/// The model's draws (meshes + materials), loaded once.
#[allow(clippy::too_many_arguments)]
fn load_model(
    assets: &mut crate::source_assets::SourceAssets,
    path: &str,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<crate::viewer::SourceMaterial>,
    images: &mut Assets<Image>,
    lighting: &crate::viewer::LightingTable,
) -> Option<Draws> {
    let parts = crate::studio::load(assets, path, 0, 0).ok()?;
    let assets = RefCell::new(assets);
    let images = RefCell::new(images);
    let mut cache: HashMap<String, Handle<crate::viewer::SourceMaterial>> = HashMap::new();
    let mut out = vec![];
    for part in parts {
        let material = match cache.get(&part.material) {
            Some(h) => h.clone(),
            None => {
                let m = crate::material::load(&mut assets.borrow_mut(), &part.material).ok()?;
                let textures: RefCell<HashMap<(String, bool), Option<Handle<Image>>>> = RefCell::new(HashMap::new());
                let lookup = |p: &str, srgb: bool| {
                    textures.borrow_mut().entry((p.to_string(), srgb)).or_insert_with(|| {
                        texture(&mut assets.borrow_mut(), &mut images.borrow_mut(), p, srgb)
                    }).clone()
                };
                let handle = materials.add(crate::viewer::source_material(
                    &part.material,
                    &m,
                    &|p| lookup(p, true),
                    &|p| lookup(p, false),
                    (None, Vec4::ZERO, Vec4::ZERO),
                    &HashMap::new(),
                    lighting.buffer_handle(),
                ));
                cache.insert(part.material.clone(), handle.clone());
                let mesh = crate::viewer::mesh(part.positions.clone(), Some(part.normals.clone()), part.uv.clone(), m.uv);
                out.push((meshes.add(mesh), handle));
                continue;
            }
        };
        let uv = crate::material::load(&mut assets.borrow_mut(), &part.material).map_or([1., 1., 0., 0., 0., 1., 1.], |m| m.uv);
        out.push((meshes.add(crate::viewer::mesh(part.positions, Some(part.normals), part.uv, uv)), material));
    }
    Some(out)
}

/// A model's draws, loaded once and cached with the runtime props' (the
/// EDIT WORLD ghost and browser preview use them).
#[allow(clippy::too_many_arguments)]
pub(crate) fn draws_for(
    state: &mut RuntimeModels,
    assets: &mut crate::source_assets::SourceAssets,
    path: &str,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<crate::viewer::SourceMaterial>,
    images: &mut Assets<Image>,
    lighting: &crate::viewer::LightingTable,
) -> Option<Draws> {
    if !state.models.contains_key(path) {
        let draws = load_model(assets, path, meshes, materials, images, lighting);
        state.models.insert(path.to_string(), draws);
    }
    state.models.get(path).cloned().flatten()
}

#[allow(clippy::too_many_arguments)]
fn present(
    mut commands: Commands,
    mut state: ResMut<RuntimeModels>,
    logic: Option<ResMut<crate::l4d2r_cinematic::MapLogic>>,
    collision: Option<Res<crate::collision::Collision>>,
    source: Option<Res<crate::game_ui::HudSource>>,
    lighting: Res<crate::viewer::LightingTable>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<crate::viewer::SourceMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut library: Option<ResMut<crate::l4d2r_animation::AnimationLibrary>>,
) {
    let Some(mut logic) = logic else { return };
    if logic.prepare_runtime_geometry() {
        if let Some(collision) = collision { collision.sync_entities(&logic); }
    }
    if state.generation != Some(logic.generation) {
        for (_, draws) in state.drawn.drain() {
            for entity in draws { commands.entity(entity).try_despawn(); }
        }
        state.pending.clear();
        state.tints.clear();
        state.generation = Some(logic.generation);
    }
    if !logic.world.cine.pending_draws.is_empty() {
        state.pending.append(&mut logic.world.cine.pending_draws);
    }
    // Killed entities lose their draws.
    let dead: Vec<usize> = state.drawn.keys().copied().filter(|id| !logic.world.ents.get(*id).is_some_and(|e| e.alive)).collect();
    for id in dead {
        state.tints.remove(&id);
        for e in state.drawn.remove(&id).unwrap_or_default() {
            commands.entity(e).try_despawn();
        }
    }
    if state.pending.is_empty() {
        return;
    }
    let Some(source) = source else { return };
    let Ok(mut assets) = crate::source_assets::SourceAssets::new(&source.0, vec![]) else { return };
    for id in std::mem::take(&mut state.pending) {
        let Some(model) = logic.world.ents.get(id).filter(|e| e.alive).and_then(|e| e.me.mdl.clone()) else { continue };
        if !state.models.contains_key(&model) {
            let draws = load_model(&mut assets, &model, &mut meshes, &mut materials, &mut images, &lighting);
            println!("Runtime prop model {model}: {}", draws.as_ref().map_or("failed to load".to_string(), |d| format!("{} draws", d.len())));
            state.models.insert(model.clone(), draws);
        }
        let Some(Some(draws)) = state.models.get(&model).cloned() else { continue };
        let transform = crate::l4d2r_cinematic::transform(logic.world.world_matrix(id));
        // Dynamic props animate on SetAnimation like map props do.
        let animated = logic.world.ents[id].me.classname.starts_with("prop_dynamic");
        if animated {
            if let Some(library) = library.as_mut() {
                library.ensure_model(&mut assets, &model);
            }
        }
        let spawned = draws
            .iter()
            .enumerate()
            .map(|(draw, (mesh, material))| {
                let mut e = commands.spawn((
                    crate::l4d2r_cinematic::MapEntity(id),
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    Visibility::Inherited,
                    transform,
                    crate::viewer::DynamicModelLighting::default(),
                ));
                if animated {
                    e.insert(crate::l4d2r_cinematic::ScriptedDraw { model: model.clone(), draw, ent: id });
                }
                e.id()
            })
            .collect();
        println!("Runtime prop {id} {model} at {:?}", logic.world.ents[id].me.origin);
        state.drawn.insert(id, spawned);
    }
}

/// `rendercolor` on runtime props (testscripts set it with ent_keyvalue after
/// the prop is made: bmap.txt's red/green buttons). The tinted copy becomes
/// the base the model lighting builds its variants from.
fn tint(
    mut state: ResMut<RuntimeModels>,
    logic: Option<Res<crate::l4d2r_cinematic::MapLogic>>,
    mut materials: ResMut<Assets<crate::viewer::SourceMaterial>>,
    mut draws: Query<(&mut MeshMaterial3d<crate::viewer::SourceMaterial>, &mut crate::viewer::DynamicModelLighting)>,
) {
    let Some(logic) = logic else { return };
    let ids: Vec<usize> = state.drawn.keys().copied().collect();
    for id in ids {
        let Some(e) = logic.world.ents.get(id).filter(|e| e.alive) else { continue };
        let want = e.me.kv("rendercolor").map_or([255; 3], |v| {
            let n: Vec<f32> = v.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            if n.len() >= 3 { [n[0], n[1], n[2]].map(|c| c.clamp(0., 255.) as u8) } else { [255; 3] }
        });
        let applied = state.tints.get(&id).copied().unwrap_or([255; 3]);
        if applied == want {
            continue;
        }
        let Some(model) = e.me.mdl.clone() else { continue };
        let Some(Some(originals)) = state.models.get(&model).cloned() else { continue };
        let entities = state.drawn.get(&id).cloned().unwrap_or_default();
        for (i, entity) in entities.iter().enumerate() {
            let Some((_, base)) = originals.get(i) else { continue };
            let handle = if want == [255; 3] {
                base.clone()
            } else {
                let Some(mut m) = materials.get(base).cloned() else { continue };
                let c = m.base.base_color.to_linear();
                m.base.base_color = Color::linear_rgba(
                    c.red * want[0] as f32 / 255.,
                    c.green * want[1] as f32 / 255.,
                    c.blue * want[2] as f32 / 255.,
                    c.alpha,
                );
                materials.add(m)
            };
            if let Ok((mut material, mut lighting)) = draws.get_mut(*entity) {
                material.0 = handle.clone();
                lighting.set_base(handle);
            }
        }
        state.tints.insert(id, want);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::l4d2r_cinematic::{MapLogic, ScriptedDraw};
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn runtime_geometry_blocks_before_draw_and_reuses_convexes_until_restart() {
        use l4d2r_game_core::trace::MASK_SOLID;
        use l4d2r_math::Vec3;
        let root = std::path::Path::new(r"C:\Program Files (x86)\Steam\steamapps\common\Left 4 Dead 2");
        let mut logic = MapLogic::load(root, &crate::test_lab::path(), false).unwrap();
        let mut collision = crate::collision::Collision::default();
        collision.enable_l4d2r(root, &logic).unwrap();
        let origin = Vec3::new(10000., 10000., 300.);
        let path = "models/props_junk/wood_crate001a.mdl";
        let ids = [path.to_owned(), path.to_ascii_uppercase()].map(|model| {
            let pos = if model == path { origin } else { origin + Vec3::Y * 256. };
            logic.world.create_entity("prop_dynamic_override", &[("solid".into(), "6".into())],
                pos, Vec3::ZERO, Some(model))
        });
        assert!(logic.prepare_runtime_geometry());
        assert!(!logic.prepare_runtime_geometry());
        assert_eq!(logic.world.cine.pending_draws, ids);
        assert!(Arc::ptr_eq(&logic.prop_shapes[&ids[0]], &logic.prop_shapes[&ids[1]]));
        let (lo, hi) = logic.prop_bounds[&ids[0]];
        let center = origin + (lo + hi) * 0.5;
        let ray = || collision.source_ray((center - Vec3::X * 128.).to_array(),
            (center + Vec3::X * 128.).to_array(), MASK_SOLID, true).unwrap().0;
        assert_eq!(ray(), 1.);
        collision.sync_entities(&logic);
        assert!(ray() < 1.);
        logic.restart();
        assert!(!logic.prop_shapes.contains_key(&ids[0]));
        assert!(!logic.prop_bounds.contains_key(&ids[0]));
        collision.sync_entities(&logic);
        assert_eq!(ray(), 1.);
    }

    #[test]
    fn scripted_spawn_creates_draws_once_and_restart_discards_old_handles() {
        let root = std::path::Path::new("C:/Program Files (x86)/Steam/steamapps/common/Left 4 Dead 2");
        let logic = MapLogic::load(root, &root.join("left4dead2/maps/c3m1_plankcountry.bsp"), false)
            .expect("missing Swamp Fever map fixture");
        let mut world = World::new();
        world.insert_resource(logic);
        world.insert_resource(crate::game_ui::HudSource(root.to_path_buf()));
        world.init_resource::<RuntimeModels>();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<Image>>();
        world.init_resource::<Assets<crate::viewer::SourceMaterial>>();
        world.init_resource::<Assets<bevy::render::storage::ShaderBuffer>>();
        world.init_resource::<crate::viewer::LightingTable>();
        world.init_resource::<crate::l4d2r_animation::AnimationLibrary>();
        let path = "models/props_swamp/winch.mdl";
        let spawn = |world: &mut World| world.resource_mut::<MapLogic>().world.spawn_from_keyvalues(
            "prop_dynamic", vec![("model".into(), path.into()), ("DefaultAnim".into(), "run".into())],
        );
        let id = spawn(&mut world);
        world.run_system_once(present).unwrap();
        let first = world.resource::<RuntimeModels>().drawn[&id].clone();
        assert!(!first.is_empty());
        for &entity in &first {
            assert_eq!(world.get::<ScriptedDraw>(entity).unwrap().ent, id);
        }
        assert!(world.resource::<crate::l4d2r_animation::AnimationLibrary>().skeleton(path).is_some());
        world.run_system_once(present).unwrap();
        assert_eq!(world.resource::<RuntimeModels>().drawn[&id], first);
        assert!(world.resource::<MapLogic>().prop_bounds.contains_key(&id));
        spawn(&mut world);
        world.resource_mut::<MapLogic>().restart();
        let logic = world.resource::<MapLogic>();
        assert!(!logic.prop_bounds.contains_key(&id));
        assert!(!logic.prop_shapes.contains_key(&id));
        assert!(!logic.prop_collision_pose.contains_key(&id));
        let next = spawn(&mut world);
        world.run_system_once(present).unwrap();
        let state = world.resource::<RuntimeModels>();
        assert_eq!(state.drawn.len(), 1);
        assert_eq!(state.drawn[&next].len(), first.len());
        assert!(first.iter().all(|&entity| world.get_entity(entity).is_err()));
    }
}
