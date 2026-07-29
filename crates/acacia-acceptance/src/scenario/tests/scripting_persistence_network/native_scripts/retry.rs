use acacia_ecs::World;
use acacia_script_rs::{
    attach_pending_native_scripts, register_script_components, run_native_update,
    NativeAttachError, NativeScriptRegistry, NativeStageReport, ScriptTypeId,
};
use acacia_scripting_core::{field_tlv::encode_fields, PendingScriptFields};

use super::support::{
    NativeScriptProbeLibrary, StandaloneProbeBuild, PROBE_SCRIPT_NAME, TRACE_ATTACH, TRACE_UPDATE_1,
};

#[test]
fn public_native_host_retries_typed_missing_column_and_consumes_pending_only_on_success() {
    let owned_build = StandaloneProbeBuild::new();
    let probe = NativeScriptProbeLibrary::load(owned_build.probe().dylib_path());
    probe.reset();

    let mut registry = NativeScriptRegistry::new();
    probe.register_manifest(&mut registry);
    let script_id = ScriptTypeId::from_name(PROBE_SCRIPT_NAME);
    assert!(
        registry.get(script_id).is_some(),
        "the real fixture manifest must register its script type"
    );
    assert!(
        registry
            .get(script_id)
            .unwrap()
            .component_type_id()
            .is_none(),
        "the controlled first pass deliberately begins before storage registration"
    );

    let mut world = World::new();
    PendingScriptFields::register(&mut world);
    let entity = world.spawn();
    let authored_payload = encode_fields(&[]);
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields(PROBE_SCRIPT_NAME.to_owned(), authored_payload.clone());
    world.add_component(entity, pending);

    let first = attach_pending_native_scripts(&mut world, &registry);
    assert_eq!(first.attached, 0);
    assert_eq!(first.failed(), 1);
    assert_eq!(first.failures[0].entity, entity);
    assert_eq!(first.failures[0].script, PROBE_SCRIPT_NAME);
    assert_eq!(
        first.failures[0].error,
        NativeAttachError::ColumnNotRegistered
    );
    assert!(
        probe.trace().is_empty(),
        "the failed pass must not invoke the fixture's Awake callback"
    );
    let still_pending = world
        .get_component::<PendingScriptFields>(entity)
        .expect("a typed missing-column failure must remain retryable");
    assert_eq!(
        still_pending.scripts.get(PROBE_SCRIPT_NAME),
        Some(&authored_payload)
    );

    assert_eq!(
        register_script_components(&mut world, &mut registry).unwrap(),
        1,
        "exactly the fixture script column becomes available before the retry"
    );
    let component_id = registry
        .get(script_id)
        .unwrap()
        .component_type_id()
        .expect("the retry must see registered script storage");

    let second = attach_pending_native_scripts(&mut world, &registry);
    assert_eq!(second.attached, 1);
    assert!(second.failures.is_empty(), "{:?}", second.failures);
    assert_eq!(
        probe.trace(),
        [TRACE_ATTACH],
        "the successful retry invokes Awake exactly once"
    );
    assert!(
        world.get_component::<PendingScriptFields>(entity).is_none(),
        "the last pending name is consumed only after successful attachment"
    );
    assert!(
        world.has_component_by_id(entity, component_id),
        "one live script instance must be present after the retry"
    );

    let update = run_native_update(&mut world, &registry);
    assert_eq!(
        update,
        NativeStageReport {
            columns_scanned: 1,
            started: 0,
            invoked: 1,
            panicked: 0,
        },
        "the newly attached instance receives exactly one successful update pass"
    );
    assert_eq!(probe.trace(), [TRACE_ATTACH, TRACE_UPDATE_1]);

    drop(world);
    drop(registry);
    drop(probe);
    owned_build.finish();
}
