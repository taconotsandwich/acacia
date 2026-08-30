use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use acacia_app::App;
use acacia_ecs::{Entity, Phase, Resource};
use acacia_script_rs::{
    attach_pending_native_scripts, register_script_components, run_native_update,
    NativeAttachError, NativeAttachReport, NativeScriptRegistry, NativeStageReport, ScriptTypeId,
    NATIVE_SCRIPT_UPDATE_PHASE,
};
use acacia_scripting_core::{field_tlv::encode_fields, PendingScriptFields};

use super::fixture::{NativeScriptProbeLibrary, PROBE_SCRIPT_NAME, TRACE_ATTACH, TRACE_UPDATE_1};
use crate::RuntimePlayAdapter;

const REVIEWED_TRANSITION: &str =
    "present after first failure, consumed only after second-attempt success";

#[derive(Debug, Default)]
struct RetryScheduleEvidence {
    fixed_frames: usize,
    attach_reports: Vec<NativeAttachReport>,
    update_reports: Vec<NativeStageReport>,
    registered_columns: Vec<usize>,
    registration_failures: Vec<String>,
    pending_after_first_failure: Option<bool>,
}

impl Resource for RetryScheduleEvidence {}

struct RetrySetup {
    entity: Entity,
    authored_payload: Vec<u8>,
    registry: Arc<Mutex<NativeScriptRegistry>>,
    probe: &'static NativeScriptProbeLibrary,
}

#[derive(Debug)]
pub(in crate::scenario) struct AttachmentRetryObservation {
    failure_count: u64,
    failure_kind: String,
    attached_count: u64,
    update_count: u64,
    pending_after_first_failure: Option<bool>,
    pending_after_second_attempt: bool,
    registered_columns: Vec<usize>,
    registration_failures: Vec<String>,
}

impl AttachmentRetryObservation {
    pub(in crate::scenario) const fn failure_count(&self) -> u64 {
        self.failure_count
    }

    pub(in crate::scenario) fn failure_kind(&self) -> String {
        self.failure_kind.clone()
    }

    pub(in crate::scenario) const fn attached_count(&self) -> u64 {
        self.attached_count
    }

    pub(in crate::scenario) const fn update_count(&self) -> u64 {
        self.update_count
    }

    pub(in crate::scenario) fn pending_transition(&self) -> String {
        if self.pending_after_first_failure == Some(true)
            && !self.pending_after_second_attempt
            && self.registered_columns == [1]
            && self.registration_failures.is_empty()
        {
            REVIEWED_TRANSITION.to_owned()
        } else {
            format!(
                "after-first={:?}; after-second={}; registered={:?}; registration-failures={:?}",
                self.pending_after_first_failure,
                self.pending_after_second_attempt,
                self.registered_columns,
                self.registration_failures
            )
        }
    }
}

pub(in crate::scenario) fn exercise_attachment_retry(
    adapter: &mut RuntimePlayAdapter,
    probe_path: &Path,
) -> Result<AttachmentRetryObservation, String> {
    let probe = NativeScriptProbeLibrary::load(probe_path)?;
    probe.reset()?;
    adapter.run_constructed(2, move |app| configure_retry(app, probe), project_retry)
}

fn configure_retry(
    app: &mut App,
    probe: &'static NativeScriptProbeLibrary,
) -> Result<RetrySetup, String> {
    let mut registry = NativeScriptRegistry::new();
    probe.register_manifest(&mut registry)?;
    let script_id = ScriptTypeId::from_name(PROBE_SCRIPT_NAME);
    let entry = registry.get(script_id).ok_or_else(|| {
        format!("native-script probe manifest did not register `{PROBE_SCRIPT_NAME}`")
    })?;
    if entry.component_type_id().is_some() {
        return Err(
            "attachment-retry first frame requires native storage to begin unregistered".to_owned(),
        );
    }
    let registry = Arc::new(Mutex::new(registry));

    PendingScriptFields::register(&mut app.world);
    app.world.insert_resource(RetryScheduleEvidence::default());
    let entity = app.world.spawn();
    let authored_payload = encode_fields(&[]);
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields(PROBE_SCRIPT_NAME.to_owned(), authored_payload.clone());
    app.world.add_component(entity, pending);
    install_retry_schedule(app, &registry, entity);

    Ok(RetrySetup {
        entity,
        authored_payload,
        registry,
        probe,
    })
}

fn install_retry_schedule(
    app: &mut App,
    registry: &Arc<Mutex<NativeScriptRegistry>>,
    entity: Entity,
) {
    let attach_registry = Arc::clone(registry);
    app.add_exclusive_system(Phase::FixedUpdate, move |world| {
        let report = attach_pending_native_scripts(
            world,
            &attach_registry
                .lock()
                .expect("native registry lock must remain usable"),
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
                .expect("native registry lock must remain usable"),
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
        let pending = world.get_component::<PendingScriptFields>(entity).is_some();
        world
            .resource_mut::<RetryScheduleEvidence>()
            .pending_after_first_failure = Some(pending);
        let registration = register_script_components(
            world,
            &mut availability_registry
                .lock()
                .expect("native registry lock must remain usable"),
        );
        let evidence = world.resource_mut::<RetryScheduleEvidence>();
        match registration {
            Ok(registered) => evidence.registered_columns.push(registered),
            Err(error) => evidence.registration_failures.push(error.to_string()),
        }
    });
}

fn project_retry(app: &App, setup: RetrySetup) -> Result<AttachmentRetryObservation, String> {
    let evidence = app
        .world
        .get_resource::<RetryScheduleEvidence>()
        .ok_or_else(|| "attachment-retry schedule evidence was removed".to_owned())?;
    let failures = evidence
        .attach_reports
        .iter()
        .flat_map(|report| report.failures.iter())
        .collect::<Vec<_>>();
    let failure_kind = match failures.as_slice() {
        [failure] if failure.error == NativeAttachError::ColumnNotRegistered => {
            "ColumnNotRegistered".to_owned()
        }
        other => format!("{other:?}"),
    };
    let attached_count = evidence
        .attach_reports
        .get(1)
        .map_or(0, |report| report.attached as u64);
    let trace = setup.probe.trace()?;
    let update_count = trace
        .iter()
        .filter(|event| **event == TRACE_UPDATE_1)
        .count() as u64;
    let expected_prefix = trace.starts_with(&[TRACE_ATTACH, TRACE_UPDATE_1]);
    let pending_after_second_attempt = app
        .world
        .get_component::<PendingScriptFields>(setup.entity)
        .is_some_and(|pending| {
            pending.scripts.get(PROBE_SCRIPT_NAME) == Some(&setup.authored_payload)
        });
    let registry = setup
        .registry
        .lock()
        .map_err(|_| "attachment-retry registry lock was poisoned".to_owned())?;
    let component_id = registry
        .get(ScriptTypeId::from_name(PROBE_SCRIPT_NAME))
        .and_then(|entry| entry.component_type_id());
    let instance_is_live =
        component_id.is_some_and(|id| app.world.has_component_by_id(setup.entity, id));
    drop(registry);

    Ok(AttachmentRetryObservation {
        failure_count: failures.len() as u64,
        failure_kind,
        attached_count: if instance_is_live { attached_count } else { 0 },
        update_count: if expected_prefix { update_count } else { 0 },
        pending_after_first_failure: evidence.pending_after_first_failure,
        pending_after_second_attempt,
        registered_columns: evidence.registered_columns.clone(),
        registration_failures: evidence.registration_failures.clone(),
    })
}
