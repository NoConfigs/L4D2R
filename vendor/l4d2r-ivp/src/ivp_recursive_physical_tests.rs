//! Continue captured recursive physical handoffs through the canonical solver.
//! Objects are constructed from shape/input parameters, not captured output banks.
use super::*;
use bevy::prelude::Vec3;
use l4d2_formats::phy::PhySolid;
use crate::{ivp_registered_contacts::ContactWorld,ivp_poly_constructor::{Parameters,Surface}};

fn assert_bank(actual:&[Physical],expected:&Value,case:&Value,phase:&str){
 for (i,b) in actual.iter().enumerate(){let a=snapshot(*b);for (field,value) in a.as_object().unwrap(){assert_eq!(value,&expected[i][field],"case{case} {phase} core{i} {field}");}}
}

pub(super) fn assert_suffix(c:&Value,entry:&Entry<'_>,solids:[&PhySolid;2]){
 let n=c["id"].as_u64().unwrap() as usize%729;
 let dt=f(&c["dt"]);let gravity=vec(&c["gravity"]);
 let mut world=ContactWorld::empty_native(dt,123,gravity,Vec3::ZERO).unwrap();
 let mut registry=crate::ivp_surface_registry::Registry::default();
 registry.parse_file("recursive_control","\"recursive_control\" { \"friction\" \"0.8\" }").unwrap();
 world.set_feature_materials(&registry,&crate::ivp_material_backend::Manager{map:[0;128]}).unwrap();
 for i in 0..2{
  let mass=solids[i].mass_properties.unwrap();let bounds=solids[i].bounds.unwrap();
  world.create_poly(i as u64+1,Parameters{surface:Surface{center:Vec3::from_array(mass.center_ivp.to_array()),unit_inertia:Vec3::from_array(mass.unit_inertia_ivp.to_array()),radius:bounds.radius,factor:bounds.deviation_factor},margin:0.,center:None,position:[if i==1{(n/9%3*100) as f32}else{0.},0.,128.],angles:[0.;3],mass:10.,inertia_scale:1.,damping:0.,angular_damping:0.,rotational_limit:0.1,fixed:false,collisions:false},0.8).unwrap();
  world.set_object_material(i as u64+1,registry.index("recursive_control").unwrap() as i32).unwrap();
  if n%243>=81&&(i==0||n%243>=162){
   let scale=if n/243==0{1.}else if n/243==1{25.}else{10.};
   let linear=Vec3::new(if i==1{-85.}else{120.},if i==1{25.}else{-40.},30.)*scale;
   let angular=if n/243==2{Vec3::new(150.,-200.,90.)}else{Vec3::ZERO};
   world.set_velocity(i,Some(linear),Some(angular)).unwrap();
  }
 }
 if n%243>=81{world.advance(0.001).unwrap();}
 assert_eq!(world.clock().now.to_bits(),c["now"].as_u64().unwrap());assert_eq!(world.clock().deadline.to_bits(),c["deadline"].as_u64().unwrap());
 assert_bank(world.bodies(),&c["before"],&c["id"],"constructed prefix");
 let clock=Clock{time:world.clock().now,frame:w(&c["timed_before"]["frame"])};
 let frames=[world.object_binding(1).unwrap().1,world.object_binding(2).unwrap().1];
 let mut cache=WorldCache::new(8).unwrap();
 let mut parent=entry.snapshot_with_counters(&mut CounterSnapshot::default());parent.key.slots=[1,2];
 let r=parent.recursive.as_mut().unwrap();assert!(r.descendants.entries().is_empty());r.descendants=Contacts::new([1,2],solids).unwrap();r.descendants.listeners.push(r.count.clone());
 let mut contact=crate::ivp_minimizer::owner::Contact::new([1,2],entry.contact.flags,entry.contact.margin()).unwrap();contact.query=entry.contact.query.clone();parent.contact=contact;
 let convexes=std::array::from_fn::<_,2,_>(|i|solids[i].compact_ledge(parent.key.ledges[i]).unwrap());let keys=parent.key.ledges.map(|x|x as u32);
 let mut compact=ownership::Ownership::new(3,8,8,world.clock().queue.epoch).unwrap();let id=compact.graph.register([1,2]).unwrap();compact.graph.activate(id,[false;2]).unwrap();compact.graph.set_flags(id,parent.contact.flags).unwrap();compact.bind_objects([1,2],[0,1]).unwrap();
 world.with_candidate_context(|context,_,_,_|{
  // Explicit preparation commands used by the native harness. No post-solve
  // values are consumed: mode1 aligns x; mode2 translates the second core by10m.
  let bodies=context.bodies_mut()?;
  match c["timed_mode"].as_u64().unwrap()%3{1=>{bodies[1].current.position.x=bodies[0].current.position.x;bodies[1].prediction.start.x=bodies[0].prediction.start.x;},2=>{bodies[1].current.position.x+=10.;bodies[1].prediction.start.x+=10.;},_=>{}}
  assert_bank(bodies,&c["timed_before"]["physical"],&c["id"],"prepared input");
  for b in bodies.iter(){cache.register_core(b.prediction);}
  cache.register_object(0,bodies[0].object_flags,frames[0])?;
  for i in 0..2{cache.register_object(i,bodies[i].object_flags,frames[i])?;}
  for core in 0..2{
   if context.bodies()?[core].object_flags&255!=8{continue;}
   context.wake_impact_unit_with_admission(core,&mut compact,|context,_,waking|{
    let other=waking^1;
    if context.core_has_contact_system(other)||parent.contact.query.geometry.unwrap().distance>=f32::from_bits(1021967909){return Ok(false);}
    for i in 0..2{let b=context.bodies()?[i];cache.update_core(i,b.prediction)?;cache.set_flags(i+1,b.object_flags)?;}
    parent.admit_dispatched_wake_neighbour(context,keys,convexes,&mut cache,clock,waking,other)
   },|_,_,_,_|Ok(()))?;
  }
  for i in 0..2{let b=context.bodies()?[i];cache.update_core(i,b.prediction)?;cache.set_flags(i+1,b.object_flags)?;}
  let admitted=parent.admit_impact(context,keys,convexes,&mut cache,clock)?;
  assert!(context.has_impact_elasticities(admitted.key)?);
  context.primary_impact(admitted.key)?;
  let mut wave=crate::ivp_impact_wave::Wave::new_cached(context,admitted,&mut cache,clock)?;
  while wave.step_cached(context,&mut cache,clock)?.is_some(){wave.continue_iteration()?;}
  wave.rebuild(context)?;
  assert_bank(context.bodies()?,&c["physical_suffix_expected"],&c["id"],"complete impulse/prediction suffix");
  Ok(())
 }).unwrap_or_else(|e|panic!("case{} recursive physical suffix: {e}",c["id"]));
 assert!(cache.metadata().0.iter().all(|s|s.references==0));
}
