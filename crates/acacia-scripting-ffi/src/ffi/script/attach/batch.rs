use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::managed_dispatch::DispatchControlBatch;
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_packet::{
    DispatchAttachmentEntry, DispatchLifecycleEntry, ScriptDispatchControl,
};
use acacia_scripting_core::{
    FfiEntity, FfiGCHandle, FfiScriptTypeId, ManagedScriptStore, StatusCode,
};

use crate::lifecycle_graph::{
    abort_lifecycle_dispatch, dispatch_lifecycle_teardown, dispatch_lifecycle_transition,
    ManagedLifecycleEvent, ManagedLifecycleEventWave,
};

use super::{attach_script_storage, validate_attach_context, AttachDispatch, AttachedStorageKind};

#[cfg(test)]
#[path = "../../../tests/ffi/script/attach/batch/mod.rs"]
mod tests;

#[derive(Clone, Copy)]
pub(super) enum AttachPanicCleanup {
    ManagedResponse,
    ReleaseManaged,
}

/// # Safety
///
/// `world` must be null or a valid, exclusively-borrowable pointer to a live
/// `World` for the duration of the call.
pub unsafe fn acacia_script_attach_batch_to_world(
    world: *mut acacia_ecs::World,
    requests: &[(FfiEntity, FfiScriptTypeId, FfiGCHandle)],
) -> Result<(), (usize, StatusCode)> {
    if world.is_null() {
        set_last_error("no world pointer set");
        return Err((0, StatusCode::InternalError));
    }
    attach_script_requests(
        unsafe { &mut *world },
        requests,
        AttachPanicCleanup::ManagedResponse,
    )
}

pub(super) fn attach_script_requests(
    world: &mut acacia_ecs::World,
    requests: &[(FfiEntity, FfiScriptTypeId, FfiGCHandle)],
    panic_cleanup: AttachPanicCleanup,
) -> Result<(), (usize, StatusCode)> {
    if !requests.is_empty() {
        validate_attach_context(world).map_err(|status| (0, status))?;
    }
    let mut staged = Vec::with_capacity(requests.len());
    let mut completed = vec![false; requests.len()];
    while staged.len() < requests.len() {
        let Some(index) = next_ready_request(world, requests, &completed) else {
            let index = completed
                .iter()
                .position(|complete| !complete)
                .expect("unfinished attachment batch has a pending request");
            set_last_error(&unresolved_dependency_error(
                world, requests, &completed, index,
            ));
            rollback_attached_storage(world, &staged);
            return Err((index, StatusCode::MissingRequiredComponent));
        };
        let (entity, type_id, gc_handle) = requests[index];
        match attach_script_storage(world, entity, type_id, gc_handle) {
            Ok(dispatch) => {
                completed[index] = true;
                staged.push(dispatch);
            }
            Err(status) => {
                rollback_attached_storage(world, &staged);
                return Err((index, status));
            }
        }
    }

    finish_staged_attachments(world, staged, panic_cleanup).map_err(|status| (0, status))
}

pub(super) fn finish_staged_attachments(
    world: &mut acacia_ecs::World,
    staged: Vec<AttachDispatch>,
    panic_cleanup: AttachPanicCleanup,
) -> Result<(), StatusCode> {
    let result = catch_unwind(AssertUnwindSafe(|| dispatch_attached_batch(world, &staged)));
    match result {
        Ok(true) => Ok(()),
        Ok(false) => {
            abort_lifecycle_dispatch(world);
            rollback_attached_storage(world, &staged);
            set_last_error("managed script attach lifecycle dispatch was rejected");
            Err(StatusCode::InternalError)
        }
        Err(payload) => {
            abort_lifecycle_dispatch(world);
            if matches!(panic_cleanup, AttachPanicCleanup::ReleaseManaged) {
                let _ = catch_unwind(AssertUnwindSafe(|| {
                    release_managed_attachments(world, &staged)
                }));
                abort_lifecycle_dispatch(world);
            }
            rollback_attached_storage(world, &staged);
            resume_unwind(payload);
        }
    }
}

fn next_ready_request(
    world: &acacia_ecs::World,
    requests: &[(FfiEntity, FfiScriptTypeId, FfiGCHandle)],
    completed: &[bool],
) -> Option<usize> {
    requests.iter().enumerate().find_map(|(index, request)| {
        (!completed[index] && dependencies_ready(world, requests, completed, *request))
            .then_some(index)
    })
}

fn dependencies_ready(
    world: &acacia_ecs::World,
    requests: &[(FfiEntity, FfiScriptTypeId, FfiGCHandle)],
    completed: &[bool],
    request: (FfiEntity, FfiScriptTypeId, FfiGCHandle),
) -> bool {
    let Some(types) = world.get_resource::<acacia_scripting_core::ScriptTypeMap>() else {
        return true;
    };
    let entity = acacia_core::Entity::from(request.0);
    types
        .required_components(ScriptTypeId::from(request.1))
        .iter()
        .all(|required| {
            has_live_script(world, entity, *required)
                || requests.iter().enumerate().any(|(index, candidate)| {
                    completed[index]
                        && candidate.0 == request.0
                        && ScriptTypeId::from(candidate.1) == *required
                })
        })
}

fn unresolved_dependency_error(
    world: &acacia_ecs::World,
    requests: &[(FfiEntity, FfiScriptTypeId, FfiGCHandle)],
    completed: &[bool],
    index: usize,
) -> String {
    let request = requests[index];
    let entity = acacia_core::Entity::from(request.0);
    let missing = world
        .get_resource::<acacia_scripting_core::ScriptTypeMap>()
        .into_iter()
        .flat_map(|types| {
            types
                .required_components(ScriptTypeId::from(request.1))
                .to_vec()
        })
        .any(|required| {
            !has_live_script(world, entity, required)
                && !requests
                    .iter()
                    .enumerate()
                    .any(|(candidate_index, candidate)| {
                        !completed[candidate_index]
                            && candidate.0 == request.0
                            && ScriptTypeId::from(candidate.1) == required
                    })
        });
    if missing {
        "a required component is missing from both the entity and attach batch".to_owned()
    } else {
        "managed script attach batch contains a required-component cycle".to_owned()
    }
}

fn has_live_script(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    type_id: ScriptTypeId,
) -> bool {
    world
        .get_resource::<ManagedScriptStore>()
        .is_some_and(|store| {
            store
                .get(entity, type_id)
                .is_some_and(|entry| entry.slot().gc_handle != 0)
        })
}

fn dispatch_attached_batch(world: &mut acacia_ecs::World, staged: &[AttachDispatch]) -> bool {
    if staged.is_empty() {
        return true;
    }
    let attachments = staged
        .iter()
        .map(|dispatch| DispatchAttachmentEntry {
            gc_handle: dispatch.gc,
            entity_bits: dispatch.bits,
            script_type_id: dispatch.script_type_id,
            attachment_identity: dispatch.attachment_identity,
            enabled: u8::from(dispatch.enabled),
        })
        .collect();
    let mut leading_controls = vec![DispatchControlBatch::Attachments {
        entries: attachments,
    }];
    let immediate_enable = staged
        .iter()
        .filter(|dispatch| dispatch.call_enable && !dispatch.graph_enable)
        .map(lifecycle_entry)
        .collect::<Vec<_>>();
    if !immediate_enable.is_empty() {
        leading_controls.push(DispatchControlBatch::Lifecycle {
            control: ScriptDispatchControl::Enable,
            entries: immediate_enable,
        });
    }
    let awake = lifecycle_wave(staged, ScriptDispatchControl::Awake, |item| item.call_awake);
    let enable = lifecycle_wave(staged, ScriptDispatchControl::Enable, |item| {
        item.graph_enable
    });
    dispatch_lifecycle_transition(world, leading_controls, &[awake, enable])
}

fn lifecycle_wave(
    staged: &[AttachDispatch],
    control: ScriptDispatchControl,
    include: impl Fn(&AttachDispatch) -> bool,
) -> ManagedLifecycleEventWave {
    ManagedLifecycleEventWave::new(
        staged
            .iter()
            .filter(|dispatch| include(dispatch))
            .map(|dispatch| ManagedLifecycleEvent::new(control, lifecycle_entry(dispatch)))
            .collect(),
    )
}

fn release_managed_attachments(world: &mut acacia_ecs::World, staged: &[AttachDispatch]) {
    let destroy = staged.iter().map(lifecycle_entry).collect();
    dispatch_lifecycle_teardown(world, Vec::new(), destroy);
}

fn lifecycle_entry(dispatch: &AttachDispatch) -> DispatchLifecycleEntry {
    DispatchLifecycleEntry {
        gc_handle: dispatch.gc,
        entity_bits: dispatch.bits,
        script_type_id: dispatch.script_type_id,
    }
}

fn rollback_attached_storage(world: &mut acacia_ecs::World, staged: &[AttachDispatch]) {
    for dispatch in staged.iter().rev() {
        let native_result = catch_unwind(AssertUnwindSafe(|| {
            let Some(revisions_before) = world
                .get_resource::<ManagedScriptStore>()
                .map(|store| store.revisions())
            else {
                return;
            };
            match dispatch.storage_kind {
                AttachedStorageKind::Inserted => {
                    world
                        .resource_mut::<ManagedScriptStore>()
                        .remove(dispatch.entity, dispatch.type_id);
                    acacia_scripting_core::managed_component::remove(
                        world,
                        dispatch.entity,
                        dispatch.type_id,
                    );
                }
                AttachedStorageKind::AdoptedNeutralized => {
                    world
                        .resource_mut::<ManagedScriptStore>()
                        .neutralize(dispatch.entity, dispatch.type_id);
                }
            }
            crate::systems::remove_indexed_script(
                world,
                dispatch.entity,
                dispatch.type_id,
                revisions_before,
            );
        }));
        if native_result.is_err() {
            tracing::error!(
                "failed to roll back native script attachment for entity {:#x} type {:#x}",
                dispatch.bits,
                dispatch.script_type_id
            );
        }
        match catch_unwind(AssertUnwindSafe(|| {
            super::super::packet::script_owner_removed(
                world,
                dispatch.bits,
                dispatch.script_type_id,
                dispatch.attachment_identity,
            )
        })) {
            Ok(Ok(_)) => {}
            Ok(Err(error)) => {
                tracing::error!(%error, "script storage epoch exhausted during attach rollback")
            }
            Err(_) => tracing::error!("script packet owner rollback panicked"),
        }
    }
}
