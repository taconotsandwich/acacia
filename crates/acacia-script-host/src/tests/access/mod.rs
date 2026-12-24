//! Declared-access resolution tests.
//!
//! Each test hand-builds script records carrying declared-access name lists (over
//! real `Default + Clone` structs, using the crate's own construct/drop/clone/
//! deserialize thunks), registers them through the host registry, stands up a
//! world with the script columns plus some engine-like named components, and runs
//! [`resolve_script_access`]. Resolution is asserted structurally (the resolved
//! `Access` matches a hand-built one over the same ids) and behaviourally (through
//! `Access::conflicts_with`, the exact predicate the scheduler's conflict graph
//! uses), and every validation error is exercised.
//!
//! The event-read axis and the event allowlist's own behaviour live in
//! [`events`], over the same fixtures, and the call types a declaration folds
//! into its lists in [`calls`].

#[cfg(not(feature = "std"))]
use crate::test_prelude::*;
use core::any::TypeId;
use core::mem::{align_of, size_of};

use acacia_core::__private::collections::HashSet;

use acacia_ecs::{Access, ComponentTypeId, Event, Resource, World, WorldAccess};
use acacia_scripting_core::ScriptTypeId;

use super::*;
use crate::registry::NativeScriptRegistry;
use crate::registry::records::{AccessList, AccessName, ScriptPresentation, ScriptRecord};
use crate::storage::register_script_components;

mod calls;
mod claims;
mod events;

// ---- Test scripts and engine-component / resource markers ------------------

#[derive(Default, Clone)]
struct Alpha;
#[derive(Default, Clone)]
struct Beta;
#[derive(Default, Clone)]
struct Gamma;

// Engine-like components, registered by name into the world's component registry.
#[derive(Clone, acacia_ecs::Component)]
struct Position;
#[derive(Clone, acacia_ecs::Component)]
struct Velocity;
#[derive(Clone, acacia_ecs::Component)]
struct Health;

// Resources exposed to script access by canonical name.
struct TimeRes;
impl Resource for TimeRes {}
struct ScoreRes;
impl Resource for ScoreRes {}
/// Carries a value, so the accessor test can prove a write landed where the
/// following read looks.
struct Tally(u32);
impl Resource for Tally {}

// Events exposed to script access by canonical name.
#[derive(PartialEq, Debug)]
struct Bumped(u32);
impl Event for Bumped {}
struct Scored;
impl Event for Scored {}

/// Own a declared-access list as the `'static` slice a record borrows. The
/// derive emits one `static` array per axis; leaking here is the same shape
/// with the same lifetime.
fn access(names: &[AccessName]) -> AccessList {
    Vec::leak(names.to_vec())
}

/// Build a zero-callback [`ScriptRecord`] for `T` carrying the four
/// component/resource declared-access lists and no declared event reads. Most
/// tests want this shape; [`record_ev`] adds the event axis.
fn record<T: Default + Clone + Send + Sync + 'static>(
    name: &'static str,
    cr: &[AccessName],
    cw: &[AccessName],
    rr: &[AccessName],
    rw: &[AccessName],
) -> ScriptRecord {
    record_ev::<T>(name, cr, cw, rr, rw, &[])
}

/// Build a zero-callback [`ScriptRecord`] for `T` carrying every declared-access
/// list. Uses the crate's real always-present thunks.
fn record_ev<T: Default + Clone + Send + Sync + 'static>(
    name: &'static str,
    cr: &[AccessName],
    cw: &[AccessName],
    rr: &[AccessName],
    rw: &[AccessName],
    er: &[AccessName],
) -> ScriptRecord {
    use crate::{export::construct_thunk, export::deserialize_thunk, export::register_column};
    ScriptRecord {
        name,
        callback_mask: 0,
        execution_order: 0,
        size: size_of::<T>(),
        align: align_of::<T>(),
        construct: construct_thunk::<T>,
        behavior: None,
        register_column: register_column::<T>,
        deserialize: deserialize_thunk::<T>,
        awake: None,
        on_enable: None,
        start: None,
        update: None,
        fixed_update: None,
        late_update: None,
        on_disable: None,
        on_destroy: None,
        on_application_quit: None,
        on_application_focus_gained: None,
        on_application_focus_lost: None,
        on_application_suspended: None,
        on_application_resumed: None,
        on_low_memory: None,
        network_type_id: acacia_scripting_core::ScriptTypeId::from_name(name).value(),
        rpc_methods: &[],
        invoke_rpc: None,
        methods: &[],
        invoke_method: None,
        component_reads: access(cr),
        component_writes: access(cw),
        resource_reads: access(rr),
        resource_writes: access(rw),
        event_reads: access(er),
        fields: &[],
        field_access: None,
        field_defaults: &[],
        layout_claims: &[],
        presentation: ScriptPresentation::NONE,
        requires: &[],
        former_names: &[],
    }
}

/// Register `records` into a fresh registry (no cross-language seam).
fn registry_of(records: &[ScriptRecord]) -> NativeScriptRegistry {
    let mut registry = NativeScriptRegistry::new();
    registry.register_records(records, None).expect("records register");
    registry
}

/// A world with the three engine-like components registered by name, plus every
/// script column in `registry`.
fn world_with(registry: &mut NativeScriptRegistry) -> World {
    let mut world = World::new();
    world.register_component::<Position>("Position");
    world.register_component::<Velocity>("Velocity");
    world.register_component::<Health>("Health");
    register_script_components(&mut world, registry).expect("script columns register");
    world
}

/// The engine-like component id the world registered `name` under.
fn cid(world: &World, name: &str) -> ComponentTypeId {
    world
        .component_registry()
        .iter()
        .find(|info| info.name == name)
        .map(|info| info.type_id)
        .unwrap_or_else(|| panic!("component `{name}` not registered"))
}

/// The host-issued column id for the named script.
fn script_cid(registry: &NativeScriptRegistry, name: &str) -> ComponentTypeId {
    registry
        .get(ScriptTypeId::from_name(name))
        .expect("script registered")
        .component_type_id()
        .expect("column registered")
}

/// A resource allowlist exposing `TimeRes` and `ScoreRes`.
fn resources() -> ResourceAccessRegistry {
    let mut r = ResourceAccessRegistry::new();
    r.register::<TimeRes>();
    r.register::<ScoreRes>();
    r
}

/// An event allowlist exposing `Bumped` and `Scored`.
fn events() -> EventAccessRegistry {
    let mut e = EventAccessRegistry::new();
    e.register::<Bumped>();
    e.register::<Scored>();
    e
}

/// Installs both allowlists on the registry the way boot wiring does, then
/// resolves declared access against them.
fn resolve_access(world: &World, registry: &mut NativeScriptRegistry) -> Result<(), AccessResolveError> {
    registry.set_resource_access(resources());
    registry.set_event_access(events());
    resolve_script_access(world, registry)
}

fn resolved<'r>(registry: &'r NativeScriptRegistry, name: &str) -> &'r Access {
    registry
        .get(ScriptTypeId::from_name(name))
        .expect("registered")
        .resolved_access()
        .expect("resolved (non-exclusive)")
}

// ---- Resolution correctness ------------------------------------------------

#[test]
fn resolves_all_four_axes_to_the_right_ids() {
    let cr = ["Position", "Velocity"];
    let cw = ["Health"];
    let rr = ["TimeRes"];
    let rw = ["ScoreRes"];
    let records = [record::<Alpha>("test_game::Alpha", &cr, &cw, &rr, &rw)];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    resolve_access(&world, &mut registry).expect("resolves");

    let access = resolved(&registry, "test_game::Alpha");
    let self_id = script_cid(&registry, "test_game::Alpha");

    // Hand-build the expected Access over the same ids: the implicit self write,
    // the declared component read/write, and the declared resource read/write.
    let mut expected = Access::new();
    expected.add_component_write(self_id);
    expected.add_component_write(cid(&world, "Health"));
    expected.add_component_read(cid(&world, "Position"));
    expected.add_component_read(cid(&world, "Velocity"));
    expected.add_resource_write(TypeId::of::<ScoreRes>());
    expected.add_resource_read(TypeId::of::<TimeRes>());

    assert_eq!(access.component_reads(), expected.component_reads());
    assert_eq!(access.component_writes(), expected.component_writes());
    assert_eq!(access.resource_reads(), expected.resource_reads());
    assert_eq!(access.resource_writes(), expected.resource_writes());
}

#[test]
fn self_write_is_auto_added_even_with_only_reads_declared() {
    let cr = ["Position"];
    let records = [record::<Alpha>("test_game::Alpha", &cr, &[], &[], &[])];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    resolve_access(&world, &mut registry).expect("resolves");

    let access = resolved(&registry, "test_game::Alpha");
    let self_id = script_cid(&registry, "test_game::Alpha");
    assert!(
        access.component_writes().contains(&self_id),
        "the implicit &mut self write must always be present"
    );
    assert!(access.component_reads().contains(&cid(&world, "Position")));
}

#[test]
fn a_script_can_declare_access_to_another_script_type() {
    // Gamma declares write access to Alpha's script struct (a component too).
    let cw = ["test_game::Alpha"];
    let records = [
        record::<Alpha>("test_game::Alpha", &[], &[], &[], &[]),
        record::<Gamma>("test_game::Gamma", &[], &cw, &[], &[]),
    ];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    resolve_access(&world, &mut registry).expect("resolves");

    let alpha_id = script_cid(&registry, "test_game::Alpha");
    let gamma = resolved(&registry, "test_game::Gamma");
    assert!(
        gamma.component_writes().contains(&alpha_id),
        "a script-struct name must resolve to its host column id"
    );
    // Alpha declares nothing, so it stays exclusive (run alone) and carries no
    // Access - not even the implicit self write is materialized for it.
    let alpha_entry = registry.get(ScriptTypeId::from_name("test_game::Alpha")).unwrap();
    assert!(alpha_entry.is_exclusive());
    assert!(alpha_entry.resolved_access().is_none());
}

#[test]
fn repeated_names_on_one_axis_dedupe_silently() {
    let cr = ["Velocity", "Velocity", "Position"];
    let records = [record::<Alpha>("test_game::Alpha", &cr, &[], &[], &[])];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    resolve_access(&world, &mut registry).expect("dedupes, no error");

    let access = resolved(&registry, "test_game::Alpha");
    assert_eq!(access.component_reads().len(), 2, "duplicate read collapses");
}

#[test]
fn resolution_is_idempotent() {
    let cw = ["Health"];
    let records = [record::<Alpha>("test_game::Alpha", &[], &cw, &[], &[])];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    resolve_access(&world, &mut registry).expect("first pass");
    // A second pass is a clean no-op (the entry already carries an Access).
    resolve_access(&world, &mut registry).expect("second pass no-ops");
    let access = resolved(&registry, "test_game::Alpha");
    assert_eq!(access.component_writes().len(), 2, "self + Health, once");
}

// ---- Conflict-detection equivalence (through the scheduler's own predicate) --

#[test]
fn overlapping_writes_conflict_disjoint_do_not() {
    // Alpha writes Health; Beta reads Health -> conflict. Gamma reads Position ->
    // disjoint from Alpha, so no conflict.
    let a_cw = ["Health"];
    let b_cr = ["Health"];
    let g_cr = ["Position"];
    let records = [
        record::<Alpha>("test_game::Alpha", &[], &a_cw, &[], &[]),
        record::<Beta>("test_game::Beta", &b_cr, &[], &[], &[]),
        record::<Gamma>("test_game::Gamma", &g_cr, &[], &[], &[]),
    ];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    resolve_access(&world, &mut registry).expect("resolves");

    let alpha = resolved(&registry, "test_game::Alpha");
    let beta = resolved(&registry, "test_game::Beta");
    let gamma = resolved(&registry, "test_game::Gamma");

    // write(Health) vs read(Health) -> the scheduler serializes them.
    assert!(alpha.conflicts_with(beta));
    assert!(beta.conflicts_with(alpha));
    // Disjoint component sets (and distinct self ids) -> parallelizable.
    assert!(!alpha.conflicts_with(gamma));
    assert!(!gamma.conflicts_with(alpha));
    // Two reads of the same or different components never conflict.
    assert!(!beta.conflicts_with(gamma));
}

#[test]
fn cross_script_write_conflicts_with_the_targets_self_write() {
    // Gamma writes Alpha's struct; Alpha's implicit self write is over that same
    // column, so the two must be serialized (soundness of &mut aliasing).
    let g_cw = ["test_game::Alpha"];
    // Give Alpha a declared read so it is non-exclusive and carries an Access.
    let a_cr = ["Position"];
    let records = [
        record::<Alpha>("test_game::Alpha", &a_cr, &[], &[], &[]),
        record::<Gamma>("test_game::Gamma", &[], &g_cw, &[], &[]),
    ];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    resolve_access(&world, &mut registry).expect("resolves");

    let alpha = resolved(&registry, "test_game::Alpha");
    let gamma = resolved(&registry, "test_game::Gamma");
    assert!(
        gamma.conflicts_with(alpha),
        "cross-script write must conflict with the target's implicit self write"
    );
}

#[test]
fn overlapping_resource_writes_conflict() {
    let a_rw = ["ScoreRes"];
    let b_rr = ["ScoreRes"];
    let records = [
        record::<Alpha>("test_game::Alpha", &[], &[], &[], &a_rw),
        record::<Beta>("test_game::Beta", &[], &[], &b_rr, &[]),
    ];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    resolve_access(&world, &mut registry).expect("resolves");
    assert!(resolved(&registry, "test_game::Alpha").conflicts_with(resolved(&registry, "test_game::Beta")));
}

// ---- No-declaration (exclusive) scripts ------------------------------------

#[test]
fn a_script_with_no_declarations_stays_exclusive_and_unresolved() {
    let records = [record::<Alpha>("test_game::Alpha", &[], &[], &[], &[])];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    resolve_access(&world, &mut registry).expect("no-op for exclusive");

    let entry = registry.get(ScriptTypeId::from_name("test_game::Alpha")).unwrap();
    assert!(entry.is_exclusive(), "no declarations => exclusive");
    assert!(
        entry.resolved_access().is_none(),
        "exclusive scripts carry no Access; the runner runs them alone"
    );
}

// ---- Validation: hard, actionable errors -----------------------------------

#[test]
fn unknown_component_names_script_list_and_name() {
    let cr = ["Nonexistent"];
    let records = [record::<Alpha>("test_game::Alpha", &cr, &[], &[], &[])];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    let err = resolve_access(&world, &mut registry).unwrap_err();
    assert_eq!(
        err,
        AccessResolveError::UnknownComponent {
            script: "test_game::Alpha".to_owned(),
            axis: AccessAxis::ComponentRead,
            name: "Nonexistent".to_owned(),
        }
    );
    let msg = err.to_string();
    assert!(
        msg.contains("test_game::Alpha") && msg.contains("read") && msg.contains("Nonexistent"),
        "{msg}"
    );
    // All-or-nothing: nothing was stored.
    assert!(
        registry
            .get(ScriptTypeId::from_name("test_game::Alpha"))
            .unwrap()
            .resolved_access()
            .is_none()
    );
}

#[test]
fn unknown_resource_names_script_list_and_name() {
    let rw = ["Mystery"];
    let records = [record::<Alpha>("test_game::Alpha", &[], &[], &[], &rw)];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    let err = resolve_access(&world, &mut registry).unwrap_err();
    assert_eq!(
        err,
        AccessResolveError::UnknownResource {
            script: "test_game::Alpha".to_owned(),
            axis: AccessAxis::ResourceWrite,
            name: "Mystery".to_owned(),
        }
    );
    assert!(err.to_string().contains("resource_write"));
}

#[test]
fn declaring_access_to_own_type_is_a_hard_error() {
    // Alpha names its own struct in its write list.
    let cw = ["test_game::Alpha"];
    let records = [record::<Alpha>("test_game::Alpha", &[], &cw, &[], &[])];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    let err = resolve_access(&world, &mut registry).unwrap_err();
    assert_eq!(
        err,
        AccessResolveError::SelfAccess {
            script: "test_game::Alpha".to_owned(),
            axis: AccessAxis::ComponentWrite,
            name: "test_game::Alpha".to_owned(),
        }
    );
    assert!(err.to_string().contains("implicit"));
}

#[test]
fn component_in_both_read_and_write_is_a_conflict() {
    let cr = ["Health"];
    let cw = ["Health"];
    let records = [record::<Alpha>("test_game::Alpha", &cr, &cw, &[], &[])];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    let err = resolve_access(&world, &mut registry).unwrap_err();
    assert_eq!(
        err,
        AccessResolveError::ComponentReadWriteConflict {
            script: "test_game::Alpha".to_owned(),
            name: "Health".to_owned(),
        }
    );
}

#[test]
fn resource_in_both_read_and_write_is_a_conflict() {
    let rr = ["ScoreRes"];
    let rw = ["ScoreRes"];
    let records = [record::<Alpha>("test_game::Alpha", &[], &[], &rr, &rw)];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    let err = resolve_access(&world, &mut registry).unwrap_err();
    assert_eq!(
        err,
        AccessResolveError::ResourceReadWriteConflict {
            script: "test_game::Alpha".to_owned(),
            name: "ScoreRes".to_owned(),
        }
    );
}

#[test]
fn a_bad_declaration_leaves_the_whole_pass_unresolved() {
    // A good script and a bad one in the same registry: the pass fails and the
    // good script is *not* left half-resolved (all-or-nothing).
    let good_cw = ["Health"];
    let bad_cr = ["Nonexistent"];
    let records = [
        record::<Alpha>("test_game::Alpha", &[], &good_cw, &[], &[]),
        record::<Beta>("test_game::Beta", &bad_cr, &[], &[], &[]),
    ];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    assert!(resolve_access(&world, &mut registry).is_err());
    assert!(
        registry
            .get(ScriptTypeId::from_name("test_game::Alpha"))
            .unwrap()
            .resolved_access()
            .is_none()
    );
    assert!(
        registry
            .get(ScriptTypeId::from_name("test_game::Beta"))
            .unwrap()
            .resolved_access()
            .is_none()
    );
}

// ---- ResourceAccessRegistry unit behaviour ---------------------------------

#[test]
fn resource_registry_maps_names_to_real_type_ids() {
    let mut r = ResourceAccessRegistry::new();
    assert!(r.is_empty());
    r.register::<TimeRes>();
    r.register::<ScoreRes>();
    assert_eq!(r.len(), 2);
    assert_eq!(r.resolve("TimeRes").map(|a| a.type_id()), Some(TypeId::of::<TimeRes>()));
    assert_eq!(
        r.resolve("ScoreRes").map(|a| a.type_id()),
        Some(TypeId::of::<ScoreRes>())
    );
    assert!(r.resolve("Absent").is_none());
    // Distinct resources map to distinct ids.
    let ids: HashSet<TypeId> = ["TimeRes", "ScoreRes"]
        .iter()
        .filter_map(|n| r.resolve(n))
        .map(|a| a.type_id())
        .collect();
    assert_eq!(ids.len(), 2);
}

/// The name a resource is registered under is derived, never spelled - so the
/// host's key and a script's lookup cannot drift apart.
#[test]
fn resource_registry_keys_on_the_derived_canonical_name() {
    let mut r = ResourceAccessRegistry::new();
    r.register::<TimeRes>();
    assert_eq!(resource_name::<TimeRes>(), "TimeRes");
    assert!(r.resolve(resource_name::<TimeRes>()).is_some());
    // Not the fully-qualified path: the plugin's module path differs from ours.
    assert!(core::any::type_name::<TimeRes>().contains("::"));
    assert!(r.resolve(core::any::type_name::<TimeRes>()).is_none());
}

/// The registry mints host [`TypeId`]s where `register` is called - host side -
/// and the typed accessors borrow the world under exactly those ids, whoever
/// calls them. Read and write are both covered, in both directions: the shared
/// read sees what the exclusive write left behind.
#[test]
fn resource_accessors_reach_the_live_world() {
    let mut world = World::new();
    world.insert_resource(Tally(3));
    let mut r = ResourceAccessRegistry::new();
    r.register::<TimeRes>();
    r.register::<Tally>();
    assert_eq!(
        r.resolve("Tally").map(|a| a.type_id()),
        Some(TypeId::of::<Tally>()),
        "the allowlist answers with the host id the world is keyed by"
    );

    let view = WorldAccess::from_shared(&world);
    assert_eq!(read_resource::<Tally>(view).expect("inserted above").0, 3);
    {
        let mut exclusive = write_resource::<Tally>(view).expect("inserted above");
        exclusive.0 = 9;
    }
    assert_eq!(
        read_resource::<Tally>(view).expect("inserted above").0,
        9,
        "the shared read reaches the slot the exclusive guard wrote"
    );

    // Exposed but never inserted: the accessor runs and reports absence.
    assert!(read_resource::<TimeRes>(view).is_none());
    assert!(write_resource::<TimeRes>(view).is_none());
}

/// The guard *is* the access: while a shared read is outstanding an overlapping
/// exclusive borrow of the same slot raises the borrow cell's designed
/// diagnostic instead of minting a second projection on top of it.
#[test]
#[should_panic(expected = "already borrowed")]
fn a_live_read_guard_refuses_an_overlapping_write() {
    let mut world = World::new();
    world.insert_resource(Tally(1));
    let view = WorldAccess::from_shared(&world);

    let outstanding = read_resource::<Tally>(view).expect("inserted above");
    let _overlapping = write_resource::<Tally>(view);
    drop(outstanding);
}
