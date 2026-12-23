//! Campaign mode validation over the same BSP/entity initialization as play.
use crate::bsp::MapMode;
use l4d2r_game_core::{
    entities::{EntityWorld, Kind},
    mapents,
};
use std::{io, path::Path, sync::Arc};

pub fn verify(root: &Path) -> io::Result<()> {
    let catalog = crate::campaign_settings::Catalog::load(root)?;
    let mut report =
        String::from("map\tmode\tdormant_models\tdormant_pickups\tactive_nav_blockers\n");
    let mut count = 0;
    for chapter in catalog.campaigns.iter().flat_map(|c| &c.chapters) {
        let bsp = Arc::new(
            l4d2_formats::bsp::Bsp::parse(crate::bsp::load_bytes_for_mode(
                &chapter.map,
                root,
                MapMode::Campaign,
            )?)
            .map_err(|e| io::Error::other(e.to_string()))?,
        );
        let mut world = EntityWorld::new(bsp.clone(), mapents::collect(&bsp), 1);
        world.map_spawn(MapMode::Campaign.output());
        // Include ordinary delayed startup removals without simulating players.
        world.tick(1.);
        let models = world
            .ents
            .iter()
            .filter(|e| !e.alive && e.me.mdl.is_some())
            .count();
        let pickups = world
            .ents
            .iter()
            .filter(|e| !e.alive && e.me.classname.starts_with("weapon_"))
            .count();
        let blockers = world
            .ents
            .iter()
            .filter(|e| e.alive && matches!(e.kind, Kind::NavBlocker { blocked: true }))
            .count();
        report += &format!(
            "{}\tcoop\t{models}\t{pickups}\t{blockers}\n",
            chapter.map.display()
        );
        count += 1;
    }
    std::fs::create_dir_all("local-research")?;
    std::fs::write("local-research/campaign-mode-audit.tsv", report)?;
    println!(
        "Campaign mode initialization audit passed: {count} chapters (coop patches/outputs, template and blocker states recorded)"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(text: &str) -> EntityWorld {
        let mut bytes = vec![0; 1036];
        bytes[..4].copy_from_slice(b"VBSP");
        bytes[4..8].copy_from_slice(&21i32.to_le_bytes());
        let mut bsp = l4d2_formats::bsp::Bsp::parse(bytes).unwrap();
        let tokens = crate::kv::tokens(text);
        let mut current = Vec::new();
        let mut at = 0;
        while at < tokens.len() {
            match tokens[at].as_str() {
                "{" => {
                    current.clear();
                    at += 1;
                }
                "}" => {
                    bsp.entities
                        .push(l4d2_formats::bsp::Entity(std::mem::take(&mut current)));
                    at += 1;
                }
                _ => {
                    current.push((tokens[at].clone(), tokens[at + 1].clone()));
                    at += 2;
                }
            }
        }
        let bsp = Arc::new(bsp);
        EntityWorld::new(bsp.clone(), mapents::collect(&bsp), 1)
    }
    #[test]
    fn sprite_inputs_show_hide_and_recolour() {
        let mut w = fixture(
            r#"{"classname" "env_sprite" "targetname" "off" "spawnflags" "0" "rendercolor" "1 2 3"}
               {"classname" "env_sprite" "spawnflags" "0"}"#,
        );
        assert!(!w.sprite_shown(0), "named without Start on");
        assert!(w.sprite_shown(1), "unnamed");
        w.input(0, "ShowSprite", "", None, None);
        assert!(w.sprite_shown(0));
        w.input(0, "ToggleSprite", "", None, None);
        assert!(!w.sprite_shown(0));
        w.input(0, "Color", "300 5 -3", None, None);
        assert_eq!(w.ents[0].me.kv("rendercolor"), Some("255 5 0"));
        w.input(0, "ColorBlueValue", "77", None, None);
        assert_eq!(w.ents[0].me.kv("rendercolor"), Some("255 5 77"));
        w.input(0, "SetScale", "2.5", None, None);
        assert_eq!(w.ents[0].me.kv_f32("scale"), Some(2.5));
        w.input(0, "Alpha", "60", None, None);
        assert_eq!(w.ents[0].me.kv_f32("renderamt"), Some(60.));
        w.input(1, "Kill", "", None, None);
        assert!(!w.sprite_shown(1));
    }
    const MAP: &str = r#"
    {"classname" "info_gamemode" "OnCoop" "mode_nav,UnblockNav,,0,-1" "OnCoopPostIO" "coop_template,ForceSpawn,,0,-1" "OnSurvivalPostIO" "survival_template,ForceSpawn,,0,-1"}
    {"classname" "point_template" "targetname" "survival_template" "spawnflags" "2" "Template01" "survival_*"}
    {"classname" "point_template" "targetname" "coop_template" "spawnflags" "2" "Template01" "coop_item"}
    {"classname" "prop_dynamic" "targetname" "survival_blocker" "origin" "100 100 100" "model" "models/test.mdl"}
    {"classname" "weapon_first_aid_kit_spawn" "targetname" "survival_kits"}
    {"classname" "logic_auto" "targetname" "survival_auto" "OnMapSpawn" "campaign_door,Kill,,0,-1"}
    {"classname" "weapon_first_aid_kit_spawn" "targetname" "coop_item"}
    {"classname" "func_nav_blocker" "targetname" "mode_nav"}
    {"classname" "prop_dynamic" "targetname" "campaign_door" "origin" "100 100 100" "model" "models/test.mdl"}
    "#;
    #[test]
    fn coop_templates_post_io_and_blockers_do_not_activate_survival_entities() {
        let mut w = fixture(MAP);
        w.map_spawn(MapMode::Campaign.output());
        for name in ["survival_blocker", "survival_kits", "survival_auto"] {
            assert!(!w.ents[w.find(name)[0]].alive, "{name}");
        }
        assert!(
            w.ents[w.find("campaign_door")[0]].alive,
            "Dormant autos must not run"
        );
        assert!(
            w.ents[w.find("coop_item")[0]].alive,
            "CoopPostIO must initialize the campaign template"
        );
        assert!(matches!(
            w.ents[w.find("mode_nav")[0]].kind,
            Kind::NavBlocker { blocked: false }
        ));
        let mut survival = fixture(MAP);
        survival.map_spawn(MapMode::Survival.output());
        assert!(survival.ents[survival.find("survival_blocker")[0]].alive);
        assert!(!survival.ents[survival.find("coop_item")[0]].alive);
    }
    #[test]
    fn template_dont_remove_and_kill_hierarchy_preserve_real_entity_semantics() {
        let mut w = fixture(
            r#"{"classname" "point_template" "spawnflags" "3" "Template01" "shared"} {"classname" "prop_dynamic" "targetname" "shared"} {"classname" "prop_dynamic" "targetname" "child" "parentname" "shared"}"#,
        );
        let parent = w.find("shared")[0];
        assert!(w.ents[parent].alive);
        w.input(parent, "KillHierarchy", "", None, None);
        assert!(!w.ents[w.find("child")[0]].alive);
    }
    #[test]
    fn maker_uses_original_local_pose_and_fresh_internal_outputs_each_time() {
        let mut w = fixture(r#"
            {"classname" "point_template" "targetname" "group" "origin" "10 0 0" "Template01" "sender" "Template02" "receiver" "OnEntitySpawned" "wrong,Add,1,0,-1"}
            {"classname" "env_entity_maker" "targetname" "maker" "EntityTemplate" "group" "origin" "20 30 0" "angles" "0 90 0" "OnEntitySpawned" "right,Add,1,0,-1"}
            {"classname" "logic_relay" "targetname" "sender" "origin" "12 0 0" "OnTrigger" "receiver,Add,1,0,1"}
            {"classname" "math_counter" "targetname" "receiver" "parentname" "sender" "origin" "13 0 0" "max" "10"}
            {"classname" "math_counter" "targetname" "wrong" "max" "10"}
            {"classname" "math_counter" "targetname" "right" "max" "10"}
        "#);
        let maker = w.find("maker")[0];
        let counter = |w: &EntityWorld, name: &str| match w.ents[w.find(name)[0]].kind {
            Kind::Counter { value, .. } => value,
            _ => panic!("missing counter {name}"),
        };
        for n in 1..=2 {
            w.input(maker, "ForceSpawn", "", None, None);
            w.flush_io();
            assert_eq!(counter(&w, "right"), n as f32);
            assert_eq!(counter(&w, "wrong"), 0.);
            let sender = w.find(&format!("sender&{n:04}"))[0];
            let name = format!("receiver&{n:04}");
            let receiver = w.find(&name)[0];
            assert_eq!(w.ents[receiver].parent, Some(sender));
            assert_eq!(w.ents[receiver].me.kv("parentname"), Some(w.ents[sender].me.targetname.as_str()));
            let pos = w.world_matrix(receiver).w_axis.truncate();
            assert!((pos - l4d2r_math::Vec3::new(20., 33., 0.)).length() < 1e-5);
            assert_eq!(counter(&w, &name), 0.);
            w.fire_output_pub(sender, "OnTrigger");
            w.fire_output_pub(sender, "OnTrigger");
            w.flush_io();
            assert_eq!(counter(&w, &name), 1.);
            assert_eq!(counter(&w, "receiver&0001"), 1.);
        }
    }

    #[test]
    fn installed_coaster_and_barns_dispatch_parent_inputs() {
        let root = Path::new(r"C:\Program Files (x86)\Steam\steamapps\common\Left 4 Dead 2");
        let load = |map: &str| {
            let path = root.join("left4dead2/maps").join(map);
            let bytes = crate::bsp::load_bytes_for_mode(&path, root, MapMode::Campaign).unwrap();
            let bsp = Arc::new(l4d2_formats::bsp::Bsp::parse(bytes).unwrap());
            let mut w = EntityWorld::new(bsp.clone(), mapents::collect(&bsp), 1);
            w.map_spawn(MapMode::Campaign.output());
            w.tick(0.1);
            w
        };
        let w = load("c2m3_coaster.bsp");
        for n in 1..=4 {
            let car = w.find(&format!("dynamic_coaster_car_{n:02}"))[0];
            let children = w.find(&format!("coaster_damage_{n}"));
            assert!(!children.is_empty());
            for child in children {
                assert_eq!(w.ents[child].parent, Some(car), "car {n} child {child}");
            }
        }
        drop(w);
        let mut w = load("c2m4_barns.bsp");
        let props = w.find("minifinale_gates_slide_door_props");
        assert!(!props.is_empty());
        let gate = w.find("minifinale_gates_slide_door")[0];
        assert!(props.iter().all(|&id| w.ents[id].parent == Some(gate)));
        let relay = w.find("relay_minifinale_gates_open")[0];
        w.fire_output(relay, "OnTrigger", None);
        w.tick(0.1);
        assert!(props.iter().all(|&id| w.ents[id].parent.is_none()));
    }

    #[test]
    fn parent_inputs_preserve_world_pose_and_independent_child_offsets() {
        use l4d2r_math::Vec3;
        let mut w = fixture(r#"
            {"classname" "info_target" "targetname" "lift" "origin" "10 0 0"}
            {"classname" "prop_dynamic" "targetname" "sibling" "origin" "15 0 0" "parentname" "lift"}
            {"classname" "prop_dynamic" "targetname" "child" "origin" "22 0 0"}
            {"classname" "info_target" "targetname" "tip" "origin" "23 0 0" "parentname" "child"}
            {"classname" "info_target" "targetname" "other" "origin" "90 0 0"}
        "#);
        let at = |w: &EntityWorld, id| w.world_matrix(id).w_axis.truncate();
        w.ents[0].me.origin.x = 20.;
        w.input(2, "SetParent", "lift", None, None);
        assert_eq!(at(&w, 2), Vec3::X * 22.);
        assert_eq!(at(&w, 1), Vec3::X * 25.);
        w.ents[0].me.angles.y = 90.;
        assert!((at(&w, 3) - Vec3::new(20., 3., 0.)).length() < 0.00001);
        let rotated = w.world_matrix(2);
        w.input(2, "SetParent", "missing", None, None);
        w.input(2, "SetParent", "tip", None, None);
        assert_eq!(w.ents[2].parent, Some(0));
        w.input(2, "SetParent", "!activator", Some(4), None);
        assert!(w.world_matrix(2).abs_diff_eq(rotated, 0.00001));
        w.ents[4].me.origin.z = 8.;
        let detached = w.world_matrix(2);
        assert_eq!(detached.w_axis.z, 8.);
        w.input(2, "ClearParent", "", None, None);
        w.ents[4].me.origin.z = 99.;
        assert!(w.world_matrix(2).abs_diff_eq(detached, 0.00001));
        assert_eq!(at(&w, 3).z, 8.);
    }

    #[test]
    fn visibility_inputs_respect_brush_modes_and_dynamic_prop_collision() {
        use l4d2r_game_core::entities::EntEvent;
        let mut w = fixture(r#"
            {"classname" "func_brush" "targetname" "toggle" "solidity" "0" "StartDisabled" "1"}
            {"classname" "func_brush" "targetname" "never" "solidity" "1" "StartDisabled" "1"}
            {"classname" "func_brush" "targetname" "always" "solidity" "2" "StartDisabled" "1"}
            {"classname" "prop_dynamic" "targetname" "prop" "model" "models/test.mdl" "solid" "2" "StartDisabled" "1" "angles" "0 90 0"}
            {"classname" "prop_dynamic_override" "targetname" "override" "model" "models/test.mdl" "solid" "3" "StartDisabled" "1" "angles" "0 90 0"}
            {"classname" "prop_dynamic" "targetname" "decor" "model" "models/test.mdl" "solid" "0"}
        "#);
        let maps = mapents::collect(&w.bsp);
        let boxes = l4d2r_game_core::propcol::build_obbs(&w.bsp, &maps,
            &mut |_| Some((-l4d2r_math::Vec3::ONE, l4d2r_math::Vec3::ONE)), &mut |_| None);
        assert_eq!(boxes.iter().map(|b| b.owner).collect::<Vec<_>>(), [3, 4]);
        assert_eq!(boxes[0].rot.x_axis, l4d2r_math::Vec3::X);
        assert!((boxes[1].rot.x_axis - l4d2r_math::Vec3::Y).length() < 1e-6);
        for (name, hidden, shown) in [("toggle", false, true), ("never", false, false),
            ("always", true, true), ("prop", true, true), ("override", true, true)] {
            let id = w.find(name)[0];
            assert_eq!(w.ents[id].collision_active(), hidden, "{name}");
            w.events.clear();
            for (input, expected) in [("Enable", shown), ("Disable", hidden)] {
                w.input(id, input, "", None, None);
                assert_eq!(w.ents[id].collision_active(), expected, "{name} {input}");
            }
            let solids: Vec<_> = w.events.iter().filter_map(|ev| match ev {
                EntEvent::Solid { solid, .. } => Some(*solid), _ => None,
            }).collect();
            if name == "toggle" { assert_eq!(solids, [true, false]); }
            else { assert!(solids.is_empty(), "{name}"); }
        }
        let decor = w.find("decor")[0];
        w.input(decor, "EnableCollision", "", None, None);
        assert!(!w.ents[decor].collision_active());
    }

    #[test]
    fn retained_template_copies_preserve_original_and_empty_groups_do_not_fire() {
        let mut w = fixture(r#"
            {"classname" "point_template" "targetname" "empty" "Template01" "missing" "OnEntitySpawned" "count,Add,1,0,-1"}
            {"classname" "point_template" "targetname" "copy" "spawnflags" "3" "Template01" "part" "OnEntitySpawned" "count,Add,1,0,-1"}
            {"classname" "prop_dynamic" "targetname" "part" "StartDisabled" "1" "solid" "0" "model" "models/test.mdl"}
            {"classname" "math_counter" "targetname" "count" "max" "10"}
        "#);
        for name in ["empty", "copy", "copy"] {
            let id = w.find(name)[0];
            w.input(id, "ForceSpawn", "", None, None);
            w.flush_io();
        }
        let parts = w.find("part");
        assert_eq!(parts.len(), 3);
        assert_eq!(w.cine.pending_draws, parts[1..]);
        assert!(parts.iter().all(|&i| matches!(w.ents[i].kind, Kind::Brush {enabled:false, solid:false})));
        assert!(matches!(w.ents[w.find("count")[0]].kind, Kind::Counter { value: 2., .. }));
    }
    #[test]
    fn installed_dead_center_campaign_and_holdout_patches_are_distinct() {
        let root = Path::new(r"C:\Program Files (x86)\Steam\steamapps\common\Left 4 Dead 2");
        if !root.exists() {
            return;
        }
        let path = root.join("left4dead2/maps/c1m2_streets.bsp");
        let load = |mode| {
            let b = Arc::new(
                l4d2_formats::bsp::Bsp::parse(
                    crate::bsp::load_bytes_for_mode(&path, root, mode).unwrap(),
                )
                .unwrap(),
            );
            let mut w = EntityWorld::new(b.clone(), mapents::collect(&b), 1);
            w.map_spawn(mode.output());
            w
        };
        let coop = load(MapMode::Campaign);
        let holdout = load(MapMode::Survival);
        assert!(
            coop.find("ptemplate_survival").is_empty(),
            "Holdout-only patch must never be applied in coop"
        );
        assert!(!holdout.find("ptemplate_survival").is_empty());
        let ids = holdout.find("survival_props");
        assert_eq!(ids.len(), 2);
        assert!(
            ids.iter().all(|id| holdout.ents[*id].alive),
            "OnSurvivalPostIO must spawn only the holdout version"
        );
        for name in ["c2m1_highway", "c8m5_rooftop", "c5m1_waterfront"] {
            let path = crate::campaign_settings::find_map(root, name).unwrap();
            let b = Arc::new(
                l4d2_formats::bsp::Bsp::parse(crate::bsp::load_bytes(&path, root).unwrap())
                    .unwrap(),
            );
            let mut w = EntityWorld::new(b.clone(), mapents::collect(&b), 1);
            w.map_spawn("OnCoop");
            w.tick(1.);
            for template in w.find("ptemplate_survival") {
                for i in 1..=16 {
                    if let Some(target) = w.ents[template].me.kv(&format!("Template{i:02}")) {
                        for id in w.find(target) {
                            assert!(
                                !w.ents[id].alive,
                                "{name}: holdout template member {target} active in coop"
                            );
                        }
                    }
                }
            }
        }
    }
}
