#[cfg(not(feature = "std"))]
use crate::test_prelude::*;

use super::*;
use crate::registry::records::ScriptRecord;
use crate::test_support::{cid_of, record, registry_of, script, stage, world_with_columns};
use crate::{attach::attach_pending_native_scripts, registry::NativeScriptRegistry};
use crate::{
    export::AuthoredFieldError, export::AuthoredScriptFields, export::DeserializeFields, export::MethodSlot,
    export::Probe,
};
use acacia_ecs::{Entity, World};
use acacia_scripting_core::ScriptTypeId;
use acacia_scripting_core::script_commands::{DeferredWorldScope, flush_core_commands};

const NAME: &str = "test_game::Lever";

#[derive(Clone, Default)]
struct Lever {
    pulls: usize,
    prototype: Option<Entity>,
}

impl DeserializeFields for Lever {
    fn acacia_deserialize_fields(&mut self, _: &AuthoredScriptFields) -> Result<(), AuthoredFieldError> {
        Ok(())
    }
}

impl ScriptMethods for Lever {
    const METHODS: &'static [&'static str] = &["break", "destroy", "pull", "spawn"];

    fn invoke_method(&mut self, ctx: &mut ScriptCtx<'_>, method: &str) -> bool {
        match method {
            "pull" => self.pulls += 1,
            "destroy" => ctx.destroy(ctx.entity()),
            "spawn" => {
                ctx.instantiate(self.prototype.unwrap()).unwrap();
            }
            "break" => {
                ctx.destroy(ctx.entity());
                panic!("method fixture failure");
            }
            _ => return false,
        }
        true
    }
}

fn lever_record() -> ScriptRecord {
    let mut record = record!(Lever, NAME);
    (record.methods, record.invoke_method) = Probe::<Lever>(core::marker::PhantomData).method_slot();
    record
}

fn fixture() -> (World, NativeScriptRegistry, Entity) {
    let mut registry = registry_of(&[lever_record()]);
    let mut world = world_with_columns(&mut registry);
    let prototype = world.spawn();
    let entity = world.spawn();
    stage(&mut world, entity, &[(NAME, b"", true)]);
    assert_eq!(attach_pending_native_scripts(&mut world, &registry).attached, 1);
    let access = acacia_ecs::WorldAccess::from_shared(&world);
    let mut row = access
        .component_row_mut_by_id_unasserted(entity, cid_of(&registry, NAME))
        .unwrap();
    let lever = row.any_mut().and_then(|value| value.downcast_mut::<Lever>());
    lever.unwrap().prototype = Some(prototype);
    drop(row);
    (world, registry, entity)
}

fn invoke(
    world: &mut World,
    registry: &NativeScriptRegistry,
    entity: Entity,
    method: &str,
) -> Result<(), NativeMethodFailure> {
    invoke_native_method(world, registry, entity, ScriptTypeId::from_name(NAME), method)
}

#[test]
fn method_dispatch_runs_on_the_live_instance_and_reports_each_failure() {
    let (mut world, registry, entity) = fixture();
    invoke(&mut world, &registry, entity, "pull").unwrap();
    assert_eq!(script::<Lever>(&world, entity, cid_of(&registry, NAME)).pulls, 1);
    assert_eq!(
        invoke(&mut world, &registry, entity, "push"),
        Err(NativeMethodFailure::UnknownMethod)
    );
    let bare = world.spawn();
    assert_eq!(
        invoke(&mut world, &registry, bare, "pull"),
        Err(NativeMethodFailure::MissingScript)
    );
    assert_eq!(
        invoke_native_method(
            &mut world,
            &registry,
            entity,
            ScriptTypeId::from_raw_unchecked(1),
            "pull"
        ),
        Err(NativeMethodFailure::UnknownScript)
    );
    invoke(&mut world, &registry, entity, "destroy").unwrap();
    assert!(!world.is_alive(entity));
    assert_eq!(
        invoke(&mut world, &registry, entity, "pull"),
        Err(NativeMethodFailure::MissingScript)
    );
}

#[test]
fn method_fault_discards_its_commands_and_the_next_call_runs() {
    let (mut world, registry, entity) = fixture();
    assert_eq!(
        invoke(&mut world, &registry, entity, "break"),
        Err(NativeMethodFailure::Faulted)
    );
    assert!(world.is_alive(entity));
    assert!(!acacia_scripting_core::script_commands::is_deferred());
    invoke(&mut world, &registry, entity, "pull").unwrap();
    assert_eq!(script::<Lever>(&world, entity, cid_of(&registry, NAME)).pulls, 1);
}

#[test]
fn method_spawn_and_despawn_land_at_once_outside_a_scope() {
    let (mut world, registry, entity) = fixture();
    let alive = world.alive_count();
    invoke(&mut world, &registry, entity, "spawn").unwrap();
    assert_eq!(world.alive_count(), alive + 1);
    invoke(&mut world, &registry, entity, "destroy").unwrap();
    assert!(!world.is_alive(entity));
}

#[test]
fn nested_method_commands_wait_for_the_outer_scope_flush() {
    let (mut world, registry, entity) = fixture();
    let alive = world.alive_count();
    let mut outer = DeferredWorldScope::enter(&mut world);
    assert_eq!(
        invoke(outer.world(), &registry, entity, "break"),
        Err(NativeMethodFailure::Faulted)
    );
    invoke(outer.world(), &registry, entity, "spawn").unwrap();
    invoke(outer.world(), &registry, entity, "destroy").unwrap();
    // `instantiate` reserves the clone's id at once; the despawn waits.
    assert!(outer.world().is_alive(entity));
    assert_eq!(outer.world().alive_count(), alive + 1);
    outer.commit();
    flush_core_commands(&mut world);
    assert!(!world.is_alive(entity));
    assert_eq!(world.alive_count(), alive);
}

#[test]
fn registry_rejects_malformed_method_tables() {
    let tables: [&'static [&'static str]; 4] = [&["pull", "break"], &["pull", "pull"], &["pull-lever"], &[]];
    for methods in tables {
        let mut record = lever_record();
        record.methods = methods;
        assert!(NativeScriptRegistry::new().register_records(&[record], None).is_err());
    }
    let mut record = lever_record();
    record.invoke_method = None;
    assert!(NativeScriptRegistry::new().register_records(&[record], None).is_err());
}

#[test]
fn registry_accepts_the_method_limit_and_rejects_one_more() {
    let methods: Vec<&'static str> = (0..4097)
        .map(|index| &*Box::leak(format!("method{index:04}").into_boxed_str()))
        .collect();
    let methods: &'static [&'static str] = Box::leak(methods.into_boxed_slice());
    for (count, accepted) in [(4096, true), (4097, false)] {
        let mut record = lever_record();
        record.methods = &methods[..count];
        let result = NativeScriptRegistry::new().register_records(&[record], None);
        assert_eq!(result.is_ok(), accepted, "{count} methods: {result:?}");
    }
}
