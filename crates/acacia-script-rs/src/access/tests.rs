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

use std::any::TypeId;
use std::collections::HashSet;
use std::mem::{align_of, size_of};

use acacia_ecs::{Access, ComponentTypeId, Resource, World};
use acacia_scripting_core::ScriptTypeId;

use super::*;
use crate::abi::{AccessList, AccessName, ScriptManifest, ScriptRecord, SCRIPT_ABI_VERSION};
use crate::registry::NativeScriptRegistry;
use crate::storage::register_script_components;

// ---- Test scripts and engine-component / resource markers ------------------

#[derive(Default, Clone)]
struct Alpha;
#[derive(Default, Clone)]
struct Beta;
#[derive(Default, Clone)]
struct Gamma;

// Engine-like components, registered by name into the world's component registry.
struct Position;
struct Velocity;
struct Health;

// Resources exposed to script access by canonical name.
struct TimeRes;
impl Resource for TimeRes {}
struct ScoreRes;
impl Resource for ScoreRes {}

/// Wrap a `'static` name as an [`AccessName`] (the same encoding the derive emits).
fn an(s: &'static str) -> AccessName {
    AccessName {
        ptr: s.as_ptr(),
        len: s.len(),
    }
}

/// Build a zero-callback [`ScriptRecord`] for `T` carrying the four given
/// declared-access lists. Uses the crate's real always-present thunks; the name
/// and access-name slices must outlive the `register_manifest` call.
fn record<T: Default + Clone>(
    name: &'static str,
    cr: &[AccessName],
    cw: &[AccessName],
    rr: &[AccessName],
    rw: &[AccessName],
) -> ScriptRecord {
    use crate::__private::{clone_thunk, construct_thunk, deserialize_thunk, drop_thunk};
    ScriptRecord {
        name_ptr: name.as_ptr(),
        name_len: name.len(),
        callback_mask: 0,
        size: size_of::<T>(),
        align: align_of::<T>(),
        construct: construct_thunk::<T>,
        drop_in_place: drop_thunk::<T>,
        clone: clone_thunk::<T>,
        deserialize: deserialize_thunk::<T>,
        awake: None,
        on_enable: None,
        start: None,
        update: None,
        fixed_update: None,
        late_update: None,
        on_disable: None,
        on_destroy: None,
        component_reads: AccessList {
            names: cr.as_ptr(),
            count: cr.len(),
        },
        component_writes: AccessList {
            names: cw.as_ptr(),
            count: cw.len(),
        },
        resource_reads: AccessList {
            names: rr.as_ptr(),
            count: rr.len(),
        },
        resource_writes: AccessList {
            names: rw.as_ptr(),
            count: rw.len(),
        },
        fields: std::ptr::null(),
        field_count: 0,
        default_fields_ptr: std::ptr::null(),
        default_fields_len: 0,
    }
}

/// Register `records` into a fresh registry (no cross-language seam).
fn registry_of(records: &[ScriptRecord]) -> NativeScriptRegistry {
    let manifest = ScriptManifest {
        abi_version: SCRIPT_ABI_VERSION,
        record_count: records.len(),
        records: records.as_ptr(),
    };
    let mut registry = NativeScriptRegistry::new();
    // SAFETY: `records` and every name/access pointer it holds outlive the call.
    unsafe { registry.register_manifest(&manifest, None) }.expect("manifest registers");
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

/// A resource allowlist exposing `Time` and `Score`.
fn resources() -> ResourceAccessRegistry {
    let mut r = ResourceAccessRegistry::new();
    r.register::<TimeRes>("Time");
    r.register::<ScoreRes>("Score");
    r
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
    let cr = [an("Position"), an("Velocity")];
    let cw = [an("Health")];
    let rr = [an("Time")];
    let rw = [an("Score")];
    let records = [record::<Alpha>("test_game::Alpha", &cr, &cw, &rr, &rw)];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    resolve_script_access(&world, &mut registry, &resources()).expect("resolves");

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
    let cr = [an("Position")];
    let records = [record::<Alpha>("test_game::Alpha", &cr, &[], &[], &[])];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    resolve_script_access(&world, &mut registry, &resources()).expect("resolves");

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
    let cw = [an("test_game::Alpha")];
    let records = [
        record::<Alpha>("test_game::Alpha", &[], &[], &[], &[]),
        record::<Gamma>("test_game::Gamma", &[], &cw, &[], &[]),
    ];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    resolve_script_access(&world, &mut registry, &resources()).expect("resolves");

    let alpha_id = script_cid(&registry, "test_game::Alpha");
    let gamma = resolved(&registry, "test_game::Gamma");
    assert!(
        gamma.component_writes().contains(&alpha_id),
        "a script-struct name must resolve to its host column id"
    );
    // Alpha declares nothing, so it stays exclusive (run alone) and carries no
    // Access - not even the implicit self write is materialized for it.
    let alpha_entry = registry
        .get(ScriptTypeId::from_name("test_game::Alpha"))
        .unwrap();
    assert!(alpha_entry.is_exclusive());
    assert!(alpha_entry.resolved_access().is_none());
}

#[test]
fn repeated_names_on_one_axis_dedupe_silently() {
    let cr = [an("Velocity"), an("Velocity"), an("Position")];
    let records = [record::<Alpha>("test_game::Alpha", &cr, &[], &[], &[])];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    resolve_script_access(&world, &mut registry, &resources()).expect("dedupes, no error");

    let access = resolved(&registry, "test_game::Alpha");
    assert_eq!(
        access.component_reads().len(),
        2,
        "duplicate read collapses"
    );
}

#[test]
fn resolution_is_idempotent() {
    let cw = [an("Health")];
    let records = [record::<Alpha>("test_game::Alpha", &[], &cw, &[], &[])];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    resolve_script_access(&world, &mut registry, &resources()).expect("first pass");
    // A second pass is a clean no-op (the entry already carries an Access).
    resolve_script_access(&world, &mut registry, &resources()).expect("second pass no-ops");
    let access = resolved(&registry, "test_game::Alpha");
    assert_eq!(access.component_writes().len(), 2, "self + Health, once");
}

// ---- Conflict-detection equivalence (through the scheduler's own predicate) --

#[test]
fn overlapping_writes_conflict_disjoint_do_not() {
    // Alpha writes Health; Beta reads Health -> conflict. Gamma reads Position ->
    // disjoint from Alpha, so no conflict.
    let a_cw = [an("Health")];
    let b_cr = [an("Health")];
    let g_cr = [an("Position")];
    let records = [
        record::<Alpha>("test_game::Alpha", &[], &a_cw, &[], &[]),
        record::<Beta>("test_game::Beta", &b_cr, &[], &[], &[]),
        record::<Gamma>("test_game::Gamma", &g_cr, &[], &[], &[]),
    ];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    resolve_script_access(&world, &mut registry, &resources()).expect("resolves");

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
    let g_cw = [an("test_game::Alpha")];
    // Give Alpha a declared read so it is non-exclusive and carries an Access.
    let a_cr = [an("Position")];
    let records = [
        record::<Alpha>("test_game::Alpha", &a_cr, &[], &[], &[]),
        record::<Gamma>("test_game::Gamma", &[], &g_cw, &[], &[]),
    ];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    resolve_script_access(&world, &mut registry, &resources()).expect("resolves");

    let alpha = resolved(&registry, "test_game::Alpha");
    let gamma = resolved(&registry, "test_game::Gamma");
    assert!(
        gamma.conflicts_with(alpha),
        "cross-script write must conflict with the target's implicit self write"
    );
}

#[test]
fn overlapping_resource_writes_conflict() {
    let a_rw = [an("Score")];
    let b_rr = [an("Score")];
    let records = [
        record::<Alpha>("test_game::Alpha", &[], &[], &[], &a_rw),
        record::<Beta>("test_game::Beta", &[], &[], &b_rr, &[]),
    ];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    resolve_script_access(&world, &mut registry, &resources()).expect("resolves");
    assert!(resolved(&registry, "test_game::Alpha")
        .conflicts_with(resolved(&registry, "test_game::Beta")));
}

// ---- No-declaration (exclusive) scripts ------------------------------------

#[test]
fn a_script_with_no_declarations_stays_exclusive_and_unresolved() {
    let records = [record::<Alpha>("test_game::Alpha", &[], &[], &[], &[])];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    resolve_script_access(&world, &mut registry, &resources()).expect("no-op for exclusive");

    let entry = registry
        .get(ScriptTypeId::from_name("test_game::Alpha"))
        .unwrap();
    assert!(entry.is_exclusive(), "no declarations => exclusive");
    assert!(
        entry.resolved_access().is_none(),
        "exclusive scripts carry no Access; the runner runs them alone"
    );
}

// ---- Validation: hard, actionable errors -----------------------------------

#[test]
fn unknown_component_names_script_list_and_name() {
    let cr = [an("Nonexistent")];
    let records = [record::<Alpha>("test_game::Alpha", &cr, &[], &[], &[])];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    let err = resolve_script_access(&world, &mut registry, &resources()).unwrap_err();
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
    assert!(registry
        .get(ScriptTypeId::from_name("test_game::Alpha"))
        .unwrap()
        .resolved_access()
        .is_none());
}

#[test]
fn unknown_resource_names_script_list_and_name() {
    let rw = [an("Mystery")];
    let records = [record::<Alpha>("test_game::Alpha", &[], &[], &[], &rw)];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    let err = resolve_script_access(&world, &mut registry, &resources()).unwrap_err();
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
    let cw = [an("test_game::Alpha")];
    let records = [record::<Alpha>("test_game::Alpha", &[], &cw, &[], &[])];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    let err = resolve_script_access(&world, &mut registry, &resources()).unwrap_err();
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
    let cr = [an("Health")];
    let cw = [an("Health")];
    let records = [record::<Alpha>("test_game::Alpha", &cr, &cw, &[], &[])];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    let err = resolve_script_access(&world, &mut registry, &resources()).unwrap_err();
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
    let rr = [an("Score")];
    let rw = [an("Score")];
    let records = [record::<Alpha>("test_game::Alpha", &[], &[], &rr, &rw)];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    let err = resolve_script_access(&world, &mut registry, &resources()).unwrap_err();
    assert_eq!(
        err,
        AccessResolveError::ResourceReadWriteConflict {
            script: "test_game::Alpha".to_owned(),
            name: "Score".to_owned(),
        }
    );
}

#[test]
fn a_bad_declaration_leaves_the_whole_pass_unresolved() {
    // A good script and a bad one in the same registry: the pass fails and the
    // good script is *not* left half-resolved (all-or-nothing).
    let good_cw = [an("Health")];
    let bad_cr = [an("Nonexistent")];
    let records = [
        record::<Alpha>("test_game::Alpha", &[], &good_cw, &[], &[]),
        record::<Beta>("test_game::Beta", &bad_cr, &[], &[], &[]),
    ];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    assert!(resolve_script_access(&world, &mut registry, &resources()).is_err());
    assert!(registry
        .get(ScriptTypeId::from_name("test_game::Alpha"))
        .unwrap()
        .resolved_access()
        .is_none());
    assert!(registry
        .get(ScriptTypeId::from_name("test_game::Beta"))
        .unwrap()
        .resolved_access()
        .is_none());
}

// ---- ResourceAccessRegistry unit behaviour ---------------------------------

#[test]
fn resource_registry_maps_names_to_real_type_ids() {
    let mut r = ResourceAccessRegistry::new();
    assert!(r.is_empty());
    r.register::<TimeRes>("Time");
    r.register::<ScoreRes>("Score");
    assert_eq!(r.len(), 2);
    assert_eq!(r.resolve("Time"), Some(TypeId::of::<TimeRes>()));
    assert_eq!(r.resolve("Score"), Some(TypeId::of::<ScoreRes>()));
    assert_eq!(r.resolve("Absent"), None);
    // Distinct resources map to distinct ids.
    let ids: HashSet<TypeId> = ["Time", "Score"]
        .iter()
        .filter_map(|n| r.resolve(n))
        .collect();
    assert_eq!(ids.len(), 2);
}
