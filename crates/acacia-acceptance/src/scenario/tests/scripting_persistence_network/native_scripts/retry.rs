use std::sync::{Arc, Mutex};

use acacia_app::App;
use acacia_ecs::{Phase, Resource};
use acacia_script_rs::{
    attach_pending_native_scripts, register_script_components, run_native_update,
    NativeAttachError, NativeAttachReport, NativeScriptRegistry, NativeStageReport, ScriptTypeId,
    NATIVE_SCRIPT_UPDATE_PHASE,
};
use acacia_scripting_core::{field_tlv::encode_fields, PendingScriptFields};

use super::support::{
    NativeScriptProbeLibrary, StandaloneProbeBuild, PROBE_SCRIPT_NAME, TRACE_ATTACH, TRACE_UPDATE_1,
};

#[derive(Default)]
struct RetryScheduleEvidence {
    fixed_frames: usize,
    attach_reports: Vec<NativeAttachReport>,
    update_reports: Vec<NativeStageReport>,
    registered_columns: Vec<usize>,
}

impl Resource for RetryScheduleEvidence {}

#[test]
fn two_fixed_frames_retry_missing_native_storage_then_update_once() {
    let owned_build = StandaloneProbeBuild::new();
    let probe = NativeScriptProbeLibrary::load(owned_build.probe().dylib_path());
    probe.reset();

    let mut native_registry = NativeScriptRegistry::new();
    probe.register_manifest(&mut native_registry);
    let script_id = ScriptTypeId::from_name(PROBE_SCRIPT_NAME);
    assert!(
        native_registry.get(script_id).is_some(),
        "the real fixture manifest registers its script type"
    );
    assert!(
        native_registry
            .get(script_id)
            .unwrap()
            .component_type_id()
            .is_none(),
        "the first fixed frame deliberately begins before storage registration"
    );
    let native_registry = Arc::new(Mutex::new(native_registry));

    let mut app = App::new();
    PendingScriptFields::register(&mut app.world);
    app.world.insert_resource(RetryScheduleEvidence::default());
    let entity = app.world.spawn();
    let authored_payload = encode_fields(&[]);
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields(PROBE_SCRIPT_NAME.to_owned(), authored_payload.clone());
    app.world.add_component(entity, pending);
    install_retry_schedule(&mut app, &native_registry);

    app.run_once();

    let first = app.world.resource::<RetryScheduleEvidence>();
    assert_eq!(first.fixed_frames, 1);
    assert_eq!(first.attach_reports.len(), 1);
    assert_eq!(first.attach_reports[0].attached, 0);
    assert_eq!(first.attach_reports[0].failures.len(), 1);
    assert_eq!(first.attach_reports[0].failures[0].entity, entity);
    assert_eq!(
        first.attach_reports[0].failures[0].script,
        PROBE_SCRIPT_NAME
    );
    assert_eq!(
        first.attach_reports[0].failures[0].error,
        NativeAttachError::ColumnNotRegistered
    );
    assert_eq!(first.update_reports, [NativeStageReport::default()]);
    assert_eq!(
        first.registered_columns,
        [1],
        "storage becomes available in PostRender before the next fixed frame"
    );
    assert!(
        probe.trace().is_empty(),
        "neither attachment nor update callback runs on the rejected frame"
    );
    let still_pending = app
        .world
        .get_component::<PendingScriptFields>(entity)
        .expect("typed missing-column failure remains pending");
    assert_eq!(
        still_pending.scripts.get(PROBE_SCRIPT_NAME),
        Some(&authored_payload)
    );

    app.update();

    let completed = app.world.resource::<RetryScheduleEvidence>();
    assert_eq!(
        completed.fixed_frames, 2,
        "an App without a FixedTimestep executes one FixedUpdate per driven frame"
    );
    assert_eq!(completed.attach_reports.len(), 2);
    assert_eq!(completed.attach_reports[1].attached, 1);
    assert!(completed.attach_reports[1].failures.is_empty());
    assert_eq!(
        completed.registered_columns,
        [1],
        "the deterministic availability adapter registers storage exactly once"
    );
    assert_eq!(
        completed.update_reports,
        [
            NativeStageReport::default(),
            NativeStageReport {
                columns_scanned: 1,
                started: 0,
                invoked: 1,
                panicked: 0,
            },
        ],
        "the instance is absent on frame one and receives one update on frame two"
    );
    assert_eq!(
        probe.trace(),
        [TRACE_ATTACH, TRACE_UPDATE_1],
        "the retry creates exactly one instance and invokes it exactly once"
    );
    assert!(
        app.world
            .get_component::<PendingScriptFields>(entity)
            .is_none(),
        "pending state is consumed only after the successful scheduled retry"
    );
    let component_id = native_registry
        .lock()
        .expect("native registry lock remains usable")
        .get(script_id)
        .unwrap()
        .component_type_id()
        .expect("the second fixed frame sees registered storage");
    assert!(
        app.world.has_component_by_id(entity, component_id),
        "one live native script instance remains attached"
    );

    drop(app);
    drop(native_registry);
    drop(probe);
    owned_build.finish();
}

fn install_retry_schedule(app: &mut App, registry: &Arc<Mutex<NativeScriptRegistry>>) {
    let attach_registry = Arc::clone(registry);
    app.add_exclusive_system(Phase::FixedUpdate, move |world| {
        let report = attach_pending_native_scripts(
            world,
            &attach_registry
                .lock()
                .expect("native registry lock remains usable"),
        );
        let evidence = world.resource_mut::<RetryScheduleEvidence>();
        evidence.fixed_frames += 1;
        evidence.attach_reports.push(report);
    });

    let update_registry = Arc::clone(registry);
    app.add_exclusive_system(NATIVE_SCRIPT_UPDATE_PHASE, move |world| {
        let report = run_native_update(
            world,
            &update_registry
                .lock()
                .expect("native registry lock remains usable"),
        );
        world
            .resource_mut::<RetryScheduleEvidence>()
            .update_reports
            .push(report);
    });

    let availability_registry = Arc::clone(registry);
    app.add_exclusive_system(Phase::PostRender, move |world| {
        let should_register = {
            let evidence = world.resource::<RetryScheduleEvidence>();
            evidence.fixed_frames == 1 && evidence.registered_columns.is_empty()
        };
        if !should_register {
            return;
        }
        let registered = register_script_components(
            world,
            &mut availability_registry
                .lock()
                .expect("native registry lock remains usable"),
        )
        .expect("the controlled native-script storage registration succeeds");
        world
            .resource_mut::<RetryScheduleEvidence>()
            .registered_columns
            .push(registered);
    });
}
