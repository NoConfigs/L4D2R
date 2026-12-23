//! Point-template membership is fixed when the map is parsed. Later spawns
//! must not pick up newly created entities or reuse consumed connections.
use super::{Ent, EntEvent, EntityWorld, HashMap, HashSet, Kind, Mat4, Vec3, initial_kind};
use crate::mapents::entity_matrix;

#[derive(Default)]
pub(super) struct Templates {
    members: HashMap<usize, Vec<usize>>,
    originals: HashMap<usize, Ent>,
    instance: usize,
}

impl Templates {
    pub(super) fn collect(ents: &mut [Ent], names: &HashMap<String, Vec<usize>>) -> Self {
        let mut result = Self::default();
        for (id, template) in ents.iter().enumerate() {
            if template.me.classname != "point_template" { continue; }
            let mut members = Vec::new();
            for slot in 1..=16 {
                let Some(name) = template.me.kv(&format!("Template{slot:02}")).filter(|s| !s.is_empty()) else { continue };
                let name = name.to_ascii_lowercase();
                if let Some(prefix) = name.strip_suffix('*') {
                    let first = members.len();
                    for (key, indices) in names {
                        if key.starts_with(prefix) { members.extend_from_slice(indices); }
                    }
                    members[first..].sort_unstable();
                } else if let Some(indices) = names.get(&name) {
                    members.extend_from_slice(indices);
                }
            }
            members.retain(|&i| ents[i].me.classname != "point_template");
            for &i in &members {
                result.originals.entry(i).or_insert_with(|| ents[i].clone());
            }
            result.members.insert(id, members);
        }
        for (&id, members) in &result.members {
            if ents[id].me.spawnflags() & 1 != 0 { continue; }
            for &i in members {
                ents[i].alive = false;
                ents[i].templated = true;
            }
        }
        result
    }
}

fn receiver(value: &str) -> &str {
    let separator = if value.contains('\x1b') { '\x1b' } else { ',' };
    value.split_once(separator).map_or(value, |(target, _)| target)
}

fn fix_names(group: &mut [Ent], instance: usize) {
    let names: HashSet<_> = group.iter().map(|e| e.me.targetname.to_ascii_lowercase()).collect();
    let mut referenced = HashSet::new();
    let suffix = format!("&{instance:04}");
    for e in group.iter_mut() {
        for (key, value) in &mut e.me.ent.0 {
            if key.eq_ignore_ascii_case("targetname") { continue; }
            let target = receiver(value);
            let name = target.to_ascii_lowercase();
            if names.contains(&name) {
                referenced.insert(name);
                value.insert_str(target.len(), &suffix);
            }
        }
        for conn in &mut e.conns {
            if names.contains(&conn.target.to_ascii_lowercase()) {
                conn.target.push_str(&suffix);
            }
        }
    }
    for e in group {
        if referenced.contains(&e.me.targetname.to_ascii_lowercase()) {
            e.me.targetname.push_str(&suffix);
            for (key, value) in &mut e.me.ent.0 {
                if key.eq_ignore_ascii_case("targetname") { value.clone_from(&e.me.targetname); }
            }
        }
    }
}

pub(super) fn matrix_angles(m: Mat4) -> Vec3 {
    let (f, l) = (m.x_axis, m.y_axis);
    let xy = (f.x * f.x + f.y * f.y).sqrt();
    let (yaw, roll) = if xy > 0.001 {
        (f.y.atan2(f.x), l.z.atan2(m.z_axis.z))
    } else {
        ((-l.x).atan2(l.y), 0.)
    };
    Vec3::new((-f.z).atan2(xy).to_degrees(), yaw.to_degrees(), roll.to_degrees())
}

impl EntityWorld {
    pub(super) fn spawn_template(&mut self, caller: usize) {
        let template = if self.ents[caller].me.classname == "env_entity_maker" {
            let Some(name) = self.ents[caller].me.kv("EntityTemplate") else { return };
            let Some(id) = self.find(name).into_iter().find(|&i|
                self.ents[i].alive && self.ents[i].me.classname == "point_template") else { return };
            id
        } else { caller };
        let Some(members) = self.templates.members.get(&template).filter(|m| !m.is_empty()) else { return };
        self.templates.instance = (self.templates.instance + 1) % 10000;
        let mut group: Vec<_> = members.iter().map(|id| self.templates.originals[id].clone()).collect();
        if self.ents[template].me.spawnflags() & 2 == 0 {
            fix_names(&mut group, self.templates.instance);
        }
        let destination = self.world_matrix(caller);
        let base = self.parent_bind[template];
        let mut spawned = Vec::with_capacity(group.len());
        let mut remap = HashMap::new();
        for (source, mut e) in members.clone().into_iter().zip(group) {
            if destination != base {
                let local = base.inverse() * entity_matrix(e.me.origin, e.me.angles);
                let placed = destination * local;
                e.me.origin = placed.w_axis.truncate();
                e.me.angles = matrix_angles(placed);
                e.kind = initial_kind(&e.me, &self.bsp);
            }
            // Keep the map draw and collision handles for the first dormant
            // instance. Subsequent copies need distinct runtime handles.
            let id = if self.ents[source].templated {
                if self.ents[source].me.targetname != e.me.targetname {
                    self.set_keyvalue(source, "targetname", &e.me.targetname);
                }
                self.parent_bind[source] = entity_matrix(e.me.origin, e.me.angles);
                self.ents[source] = e;
                self.fog.changed(source, &self.ents[source]);
                source
            } else {
                let id = self.add_runtime_entity(e);
                if self.ents[id].me.mdl.is_some() { self.cine.queue_runtime_model(id); }
                if let Some(graph) = self.cine.prop_transitions.get(&source).map(|s| s.graph.clone()) {
                    self.cine.register_prop_graph(id, graph);
                }
                id
            };
            remap.insert(source, id);
            spawned.push(id);
        }
        for id in spawned {
            let e = &mut self.ents[id];
            if let Some(parent) = e.parent {
                e.parent = Some(remap.get(&parent).copied().unwrap_or(parent));
            }
            let visible = !matches!(e.kind, Kind::Brush { enabled: false, .. });
            let solid = e.collision_active();
            self.spawn_prop_animation(id);
            self.events.push(EntEvent::Spawned { ent: id });
            self.events.push(EntEvent::Visible { ent: id, visible });
            self.events.push(EntEvent::Solid { ent: id, solid });
        }
        self.fire_output(caller, "OnEntitySpawned", Some(caller));
    }
}
