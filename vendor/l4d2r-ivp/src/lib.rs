//! IVP physics port (retail vphysics parity), split out of the game crate so
//! physics tests build without the game: `cargo test -p l4d2r-ivp`.
//! Modules keep their names; the game re-exports them (src/main.rs).
#![allow(dead_code, clippy::all)]
/// Keep the large owned-native control corpus out of compiler object files.
/// Test inputs stay mandatory and byte-identical to their retained JSON files.
#[cfg(test)]
pub(crate) fn native_fixture(name:&str)->String{
 let path=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/fixtures").join(name);
 std::fs::read_to_string(&path).unwrap_or_else(|error|panic!("required native fixture {}: {error}",path.display()))
}
pub mod ivp_joint_callback;
pub mod ivp_joint_mixed;
pub mod ivp_joint_tail;
pub mod ivp_joint_apply;
pub mod ivp_impulse_wake;
pub mod ivp_constraint_order;
pub mod ivp_group_members;
pub mod ivp_registered_groups;
pub mod ivp_registered_schedule;
pub mod ivp_group_effects;
pub mod ivp_group_complete;
pub mod ivp_joint_linear;
pub mod ivp_joint_frame;
pub mod ivp_hinge_constructor;
pub mod ivp_ragdoll_constructor;
pub mod ivp_sphere_constructor;
pub mod ivp_poly_constructor;
pub mod ivp_public_velocity;
pub mod ivp_public_force;
pub mod ivp_joint_angular;
pub mod ivp_joint_group;
pub mod ivp_hinge_rows;
pub mod ivp_hinge_prepare;
pub mod ivp_hinge_motor;
pub mod ivp_hinge_angle;
pub mod ivp_hinge_callback;
pub mod ivp_fixed_callback;
pub mod ivp_impact;
pub mod ivp_impact_state;
pub mod ivp_impact_wave;
pub mod ivp_contact;
pub mod ivp_energy;
pub mod ivp_history;
pub mod ivp_single;
pub mod ivp_contact_pipeline;
pub mod ivp_dissipation;
pub mod ivp_unit;
pub mod ivp_unit_prepare;
pub mod ivp_joint_angle;
pub mod ivp_registered_physical;
pub mod ivp_registered_contacts;
pub mod ivp_runtime_scene;
pub mod ivp_unit_registry;
pub mod ivp_contact_notifications;
#[cfg(test)]
pub mod ivp_contact_notifications_tests;
pub mod ivp_contact_system;
#[cfg(test)]
pub mod ivp_contact_split_pipeline_tests;
#[cfg(test)]
pub mod ivp_contact_system_split_tests;
#[cfg(test)]
pub mod ivp_contact_unit_graph_tests;
#[cfg(test)]
pub mod ivp_contact_graph_pipeline_tests;
#[cfg(test)]
pub mod ivp_staged_dispatch_tests;
#[cfg(test)]
pub mod ivp_physical_contact_bank_tests;
pub mod ivp_managed_contacts;
pub mod ivp_managed_response;
pub mod ivp_batch_normal;
#[cfg(test)]
pub mod ivp_batch_pipeline_tests;
#[cfg(test)]
pub mod ivp_batch_normal_tests;
#[cfg(test)]
pub mod ivp_managed_response_tests;
#[cfg(test)]
pub mod ivp_managed_contacts_tests;
#[cfg(test)]
pub mod ivp_contact_system_tests;
#[cfg(test)]
pub mod ivp_contact_registry_tests;
#[cfg(test)]
pub mod ivp_registered_reset;
pub mod ivp_movement;
pub mod ivp_lifetime;
pub mod ivp_friction;
pub mod ivp_slip;
pub mod ivp_redistribute;
pub mod ivp_create;
pub mod ivp_refresh;
pub mod ivp_active;
pub mod ivp_motion;
pub mod ivp_bounds;
pub mod ivp_hull_budget;
pub mod ivp_hull_policy;
pub mod ivp_hull_manager;
pub mod ivp_event_queue;
pub mod ivp_event_world;
pub mod ivp_broadphase;
pub mod ivp_spatial_tree;
pub mod ivp_trial_bounds;
pub mod ivp_minimizer;
pub mod ivp_compact_tree;
pub mod ivp_surface_admission;
pub mod ivp_distance_schedule;
pub mod ivp_sphere_schedule;
pub mod ivp_sphere_owner;
pub mod ivp_mindist_graph;
pub mod ivp_far_distance;
pub mod ivp_feature_handler;
pub mod ivp_cache_pool;
pub mod ivp_world_cache;
#[cfg(test)]
pub mod ivp_world_cache_tests;
#[cfg(test)]
pub mod ivp_cache_lifecycle_tests;
pub mod ivp_material;
pub mod ivp_mass_bound;
pub mod ivp_material_backend;
pub mod ivp_surface_registry;
pub mod ivp_time;
pub mod ivp_damping;
pub mod ivp_base_controller;
