use std::ptr;

use acacia_script_cs::{StatusCode, hosting::runtime::ScriptingError, types::FfiScriptTypeId};
use acacia_validation::EvidenceDigest;
use serde::Serialize;
use {
    acacia_script_fields::{
        PendingScriptFields, ScriptReferenceFieldRegistry, field_map::FieldMapResource,
    },
    acacia_scripting_core::{
        ManagedLifecycleRegistry, ManagedScriptStore, ScriptQuarantine, ScriptTypeMap,
        script_host::ScriptTypeId,
    },
};

use super::{
    fields::{SWAPPED_FIELD_FINGERPRINT, WRONG_FIELD_FINGERPRINT},
    runtime::{FIELD_SCRIPT_NAME, ManagedRuntimeHarness},
};
use crate::scenario::reviewed_managed::ManagedNegativeControlArtifact;

const CALLBACK_BITS: [u16; 8] = [1, 2, 4, 8, 16, 32, 64, 128];

pub(super) fn run_negative_controls(
    harness: &mut ManagedRuntimeHarness,
    entity: acacia_core::Entity,
    type_id: ScriptTypeId,
) -> Vec<ManagedNegativeControlArtifact> {
    let rows = registration_rows(&harness.app.world);
    let wrong_layout = registration_control(
        harness,
        entity,
        type_id,
        &rows,
        "wrong-layout-fingerprint",
        WRONG_FIELD_FINGERPRINT,
    );
    let swapped = registration_control(
        harness,
        entity,
        type_id,
        &rows,
        "swapped-field-identities",
        SWAPPED_FIELD_FINGERPRINT,
    );
    let missing = missing_export_control(harness, entity, type_id);
    vec![wrong_layout, swapped, missing]
}

/// Commit a mixed-validity registration set: every reviewed script staged as the
/// managed assembly declares it, except the field script, whose layout
/// fingerprint contradicts the paired metadata. The commit must register the
/// healthy remainder and quarantine exactly the mismatched script.
fn registration_control(
    harness: &mut ManagedRuntimeHarness,
    entity: acacia_core::Entity,
    type_id: ScriptTypeId,
    rows: &[RegistrationRow],
    control_id: &str,
    replacement_fingerprint: u64,
) -> ManagedNegativeControlArtifact {
    let before = native_state_digest(harness, entity, type_id, Some(FIELD_SCRIPT_NAME));
    acacia_script_cs::ffi::world_ptr::enter_world(&mut harness.app.world, |_| {
        acacia_script_cs::acacia_clear_error();
        assert_eq!(
            acacia_script_cs::ffi::script::acacia_script_registration_begin(),
            StatusCode::Ok
        );
        for row in rows {
            stage_registration(
                row,
                if row.name == FIELD_SCRIPT_NAME {
                    replacement_fingerprint
                } else {
                    row.layout_fingerprint
                },
            );
        }
        let status = acacia_script_cs::ffi::script::acacia_script_registration_commit();
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            public_last_error_length(),
            1,
            "{control_id} published a host error for a quarantined script"
        );
    })
    .expect("no world is bound");

    let quarantine = harness.app.world.resource::<ScriptQuarantine>();
    assert_eq!(
        quarantine.iter().map(|(name, _)| name).collect::<Vec<_>>(),
        [FIELD_SCRIPT_NAME],
        "{control_id} quarantined a script other than the mismatched one"
    );
    let error_message = quarantine
        .reason(FIELD_SCRIPT_NAME)
        .expect("quarantined script carries the validation text that refused it")
        .to_owned();
    let script_types = harness.app.world.resource::<ScriptTypeMap>();
    assert!(
        script_types.active_info(type_id).is_none(),
        "{control_id} left the mismatched script registered"
    );
    assert!(!script_types.registration_set_active());
    assert!(
        !harness
            .app
            .world
            .resource::<ManagedLifecycleRegistry>()
            .registration_set_active()
    );
    assert_eq!(
        registration_rows(&harness.app.world)
            .into_iter()
            .map(|row| row.name)
            .collect::<Vec<_>>(),
        rows.iter()
            .filter(|row| row.name != FIELD_SCRIPT_NAME)
            .map(|row| row.name.clone())
            .collect::<Vec<_>>(),
        "{control_id} did not keep the healthy subset registered"
    );
    drop(quarantine);
    drop(script_types);

    let after = native_state_digest(harness, entity, type_id, Some(FIELD_SCRIPT_NAME));
    assert_eq!(
        before, after,
        "{control_id} changed managed native state the quarantine must preserve"
    );
    repair_registration_set(harness, rows, type_id);
    negative(
        control_id,
        "registration-commit-quarantined",
        error_message,
        before,
        after,
    )
}

/// Commit the reviewed set unchanged, so the quarantined script returns and the
/// next control measures the same world the previous one did.
fn repair_registration_set(
    harness: &mut ManagedRuntimeHarness,
    rows: &[RegistrationRow],
    type_id: ScriptTypeId,
) {
    let status = acacia_script_cs::ffi::world_ptr::enter_world(&mut harness.app.world, |_| {
        assert_eq!(
            acacia_script_cs::ffi::script::acacia_script_registration_begin(),
            StatusCode::Ok
        );
        for row in rows {
            stage_registration(row, row.layout_fingerprint);
        }
        acacia_script_cs::ffi::script::acacia_script_registration_commit()
    })
    .expect("no world is bound");
    assert_eq!(status, StatusCode::Ok, "{}", read_public_last_error());
    assert!(
        harness
            .app
            .world
            .get_resource::<ScriptQuarantine>()
            .is_none_or(|quarantine| quarantine.is_empty()),
        "a repaired registration set must clear the quarantine"
    );
    assert!(
        harness
            .app
            .world
            .resource::<ScriptTypeMap>()
            .active_info(type_id)
            .is_some(),
        "a repaired registration set must register the quarantined script again"
    );
}

fn stage_registration(row: &RegistrationRow, fingerprint: u64) {
    let name_length = i32::try_from(row.name.len()).expect("managed script name length");
    // SAFETY: `row.name` is a live `String`, so `as_ptr()` points to `name_length` initialized
    // UTF-8 bytes for the call, and `name_length` comes from `i32::try_from(row.name.len())`, so it
    // is exact and non-negative as `acacia_script_register_type` requires.
    let status = unsafe {
        acacia_script_cs::ffi::script::acacia_script_register_type(
            FfiScriptTypeId(row.type_id),
            fingerprint,
            row.name.as_ptr(),
            name_length,
            row.callback_mask,
        )
    };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(
        acacia_script_cs::ffi::script::acacia_script_set_execution_order(
            FfiScriptTypeId(row.type_id),
            row.execution_order,
        ),
        StatusCode::Ok
    );
    let required_pointer = if row.required_components.is_empty() {
        ptr::null()
    } else {
        row.required_components.as_ptr()
    };
    assert_eq!(
        // SAFETY: `required_pointer` is null exactly when `row.required_components` is empty (count
        // 0); otherwise it points into that live `Vec<u64>`, whose `len()` is the count passed, as
        // `acacia_script_set_required_components` requires.
        unsafe {
            acacia_script_cs::ffi::script::acacia_script_set_required_components(
                FfiScriptTypeId(row.type_id),
                required_pointer,
                i32::try_from(row.required_components.len()).expect("required script count"),
            )
        },
        StatusCode::Ok
    );
    for descriptor in &row.lifecycle {
        let reads = flatten_keys(&descriptor.reads);
        let writes = flatten_keys(&descriptor.writes);
        assert_eq!(
            // SAFETY: `reads` and `writes` are flattened copies of `descriptor.reads` and
            // `descriptor.writes`, so each holds two `u64` values per pair counted
            // (`descriptor.reads.len()`, `descriptor.writes.len()`); `pointer_or_null` yields null
            // exactly when that count is zero, and both vectors outlive the call, as
            // `acacia_script_set_lifecycle_descriptor` requires.
            unsafe {
                acacia_script_cs::ffi::script::acacia_script_set_lifecycle_descriptor(
                    FfiScriptTypeId(row.type_id),
                    descriptor.callback_bit,
                    descriptor.access_mode,
                    pointer_or_null(&reads),
                    i32::try_from(descriptor.reads.len()).expect("lifecycle read count"),
                    pointer_or_null(&writes),
                    i32::try_from(descriptor.writes.len()).expect("lifecycle write count"),
                )
            },
            StatusCode::Ok
        );
    }
}

fn missing_export_control(
    harness: &mut ManagedRuntimeHarness,
    entity: acacia_core::Entity,
    type_id: ScriptTypeId,
) -> ManagedNegativeControlArtifact {
    let before = native_state_digest(harness, entity, type_id, None);
    let host = acacia_runtime::shared_coreclr_host(
        &harness.fixture.runtime_config(),
        acacia_script_cs::hosting::abi::ManagedHostKind::Editor,
    )
    .expect("reuse production CoreCLR host for missing-export control");
    let error = acacia_script_cs::ffi::world_ptr::enter_world(&mut harness.app.world, |_| {
        host.initialize_project_assembly(&harness.fixture.missing_export_assembly())
            .expect_err("missing required managed bootstrap export must reject")
    })
    .expect("no world is bound");
    let (error_class, error_message) = match error {
        ScriptingError::FunctionNotFound {
            type_name,
            method_name,
        } => ("function-not-found", format!("{type_name}::{method_name}")),
        other => panic!("missing required managed export returned {other:?}"),
    };
    let after = native_state_digest(harness, entity, type_id, None);
    assert_eq!(
        before, after,
        "missing required export changed managed native state"
    );
    negative(
        "missing-required-export",
        error_class,
        error_message,
        before,
        after,
    )
}

fn registration_rows(world: &acacia_ecs::World) -> Vec<RegistrationRow> {
    let script_types = world.resource::<ScriptTypeMap>();
    let lifecycle = world.resource::<ManagedLifecycleRegistry>();
    script_types
        .iter_script_types()
        .map(|type_id| {
            let info = script_types
                .active_info(*type_id)
                .expect("registration-order type must be active");
            RegistrationRow {
                type_id: type_id.0,
                name: info.name.clone(),
                layout_fingerprint: info.layout_fingerprint,
                callback_mask: info.callback_mask.0,
                execution_order: info.execution_order,
                required_components: info
                    .required_components
                    .iter()
                    .map(|required| required.0)
                    .collect(),
                lifecycle: CALLBACK_BITS
                    .into_iter()
                    .filter_map(|callback_bit| {
                        lifecycle
                            .descriptor(*type_id, callback_bit)
                            .map(|descriptor| LifecycleRow {
                                callback_bit,
                                access_mode: descriptor.access_mode() as u8,
                                reads: descriptor
                                    .reads()
                                    .iter()
                                    .map(|key| [key.domain(), key.value()])
                                    .collect(),
                                writes: descriptor
                                    .writes()
                                    .iter()
                                    .map(|key| [key.domain(), key.value()])
                                    .collect(),
                            })
                    })
                    .collect(),
            }
        })
        .collect()
}

/// Digest the managed native state one control ran against.
///
/// `refused` names the script a quarantine dropped: its registration row and the
/// registry revisions the accepted commit moved are left out, so the digest
/// carries exactly the facts a quarantine has to preserve. `None` digests every
/// projected fact, for a control that must leave the world byte-identical.
fn native_state_digest(
    harness: &ManagedRuntimeHarness,
    entity: acacia_core::Entity,
    target_type: ScriptTypeId,
    refused: Option<&str>,
) -> EvidenceDigest {
    let world = &harness.app.world;
    let pending = world
        .get_component::<PendingScriptFields>(entity)
        .map(|pending| PendingProjection {
            fields: sorted_pending_fields(&pending),
        });
    let store = world.resource::<ManagedScriptStore>();
    let store_revisions = store.revisions();
    let mut store_entries = store
        .iter()
        .map(|(entry_entity, script_type, entry)| {
            let mut dynamic = store
                .dynamic_fields(entry_entity)
                .into_iter()
                .flat_map(|fields| fields.iter_script(script_type.0))
                .map(|(name, value)| DynamicValueProjection {
                    name: name.to_owned(),
                    encoding: value.encoding as u8,
                    bytes: value.bytes.clone(),
                    version: value.version,
                })
                .collect::<Vec<_>>();
            dynamic.sort_by(|left, right| left.name.cmp(&right.name));
            StoreEntryProjection {
                entity_index: entry_entity.index(),
                entity_generation: entry_entity.generation(),
                script_type_id: script_type.0,
                gc_handle: entry.slot().gc_handle,
                callback_mask: entry.slot().callback_mask,
                enabled: u8::from(acacia_scripting_core::managed_component::is_enabled(
                    world,
                    entry_entity,
                    script_type,
                )),
                started: entry.slot().started,
                lifecycle_active: entry.is_lifecycle_active(),
                attachment_identity: entry.attachment_identity(),
                insertion_sequence: entry.insertion_sequence(),
                fixed_fields: entry.fixed_fields().to_vec(),
                dynamic,
            }
        })
        .collect::<Vec<_>>();
    store_entries.sort_by_key(|entry| {
        (
            entry.entity_index,
            entry.entity_generation,
            entry.script_type_id,
        )
    });

    let mut script_rows = registration_rows(world);
    script_rows.retain(|row| Some(row.name.as_str()) != refused);
    script_rows.sort_by_key(|row| row.type_id);
    let script_types = world.resource::<ScriptTypeMap>();
    let lifecycle = world.resource::<ManagedLifecycleRegistry>();
    let field_map = world.resource::<FieldMapResource>();
    let mut field_map_rows = field_map
        .named_script_types()
        .map(|(name, entry)| (name.to_owned(), entry.type_id, entry.layout_fingerprint))
        .collect::<Vec<_>>();
    field_map_rows.sort();
    let target = field_map
        .get_by_id(target_type.0)
        .expect("field-boundary metadata");
    let mut reference_names = world
        .resource::<ScriptReferenceFieldRegistry>()
        .script_names()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    reference_names.sort();
    let component_count = world
        .resource::<acacia_node::NodeComponentRegistry>()
        .descriptors()
        .count();
    let projection = NativeStateProjection {
        managed_play_loaded: acacia_runtime::managed_play_is_loaded(world),
        entity_alive: world.is_alive(entity),
        pending,
        store_instance: store_revisions.instance(),
        store_topology_revision: store_revisions.topology(),
        store_dispatch_revision: store_revisions.dispatch_state(),
        store_entries,
        registry_revisions: refused.is_none().then(|| RegistryRevisionProjection {
            script_active: script_types.active_revision(),
            script_dispatch: script_types.dispatch_revision(),
            lifecycle: lifecycle.revision(),
        }),
        script_registration_staged: script_types.registration_set_active(),
        script_rows,
        lifecycle_registration_staged: lifecycle.registration_set_active(),
        field_map_instance: field_map.instance_id(),
        field_map_rows,
        target_field_map: TargetFieldMapProjection {
            type_id: target.type_id,
            layout_fingerprint: target.layout_fingerprint,
            blob_size: target.blob_size,
            blob_alignment: target.blob_alignment,
            fixed: target
                .fields
                .iter()
                .map(|field| {
                    (
                        field.name.clone(),
                        field.type_tag,
                        field.ecs_offset,
                        field.replication.wire_bits(),
                    )
                })
                .collect(),
            dynamic: target
                .dynamic_fields
                .iter()
                .map(|field| {
                    (
                        field.name.clone(),
                        field.kind as u8,
                        field.element_tag,
                        field.key_tag,
                        field.value_tag,
                        field.replication.wire_bits(),
                    )
                })
                .collect(),
        },
        component_count,
        reference_names,
    };
    EvidenceDigest::from_bytes(
        &serde_json::to_vec(&projection).expect("serialize managed native state projection"),
    )
}

fn sorted_pending_fields(pending: &PendingScriptFields) -> Vec<PendingFieldProjection> {
    let mut fields = pending
        .scripts
        .iter()
        .map(|(name, bytes)| PendingFieldProjection {
            name: name.clone(),
            bytes: bytes.clone(),
            enabled: pending
                .is_enabled(name)
                .expect("pending field has enabled state"),
        })
        .collect::<Vec<_>>();
    fields.sort_by(|left, right| left.name.cmp(&right.name));
    fields
}

/// Byte length the public error buffer reports, including its terminator: an
/// empty buffer reports 1.
fn public_last_error_length() -> i32 {
    // SAFETY: A null `buf` is the documented size-only case of `acacia_get_last_error`: it writes
    // nothing and returns the required length.
    unsafe { acacia_script_cs::acacia_get_last_error(ptr::null_mut(), 0) }
}

fn read_public_last_error() -> String {
    let required = public_last_error_length();
    assert!(
        required > 1,
        "failed registration must publish one diagnostic"
    );
    let mut bytes = vec![0_u8; required as usize];
    // SAFETY: `bytes` is a live, writable `Vec<u8>` of `required` bytes and its exact length is
    // passed as `buf_len`, so `acacia_get_last_error` writes the message and terminator inside it.
    let written = unsafe {
        acacia_script_cs::acacia_get_last_error(
            bytes.as_mut_ptr(),
            i32::try_from(bytes.len()).expect("managed error buffer length"),
        )
    };
    assert_eq!(written, required);
    assert_eq!(bytes.pop(), Some(0));
    String::from_utf8(bytes).expect("managed registration error must be UTF-8")
}

fn flatten_keys(keys: &[[u64; 2]]) -> Vec<u64> {
    keys.iter().flatten().copied().collect()
}

fn pointer_or_null(values: &[u64]) -> *const u64 {
    if values.is_empty() {
        ptr::null()
    } else {
        values.as_ptr()
    }
}

fn negative(
    control_id: &str,
    error_class: &str,
    error_message: String,
    state_before: EvidenceDigest,
    state_after: EvidenceDigest,
) -> ManagedNegativeControlArtifact {
    ManagedNegativeControlArtifact {
        control_id: control_id.to_owned(),
        error_class: error_class.to_owned(),
        error_message,
        state_before,
        state_after,
    }
}

#[derive(Clone, Serialize)]
struct RegistrationRow {
    type_id: u64,
    name: String,
    layout_fingerprint: u64,
    callback_mask: u16,
    execution_order: i32,
    required_components: Vec<u64>,
    lifecycle: Vec<LifecycleRow>,
}

#[derive(Clone, Serialize)]
struct LifecycleRow {
    callback_bit: u16,
    access_mode: u8,
    reads: Vec<[u64; 2]>,
    writes: Vec<[u64; 2]>,
}

#[derive(Serialize)]
struct NativeStateProjection {
    managed_play_loaded: bool,
    entity_alive: bool,
    pending: Option<PendingProjection>,
    store_instance: u64,
    store_topology_revision: u64,
    store_dispatch_revision: u64,
    store_entries: Vec<StoreEntryProjection>,
    registry_revisions: Option<RegistryRevisionProjection>,
    script_registration_staged: bool,
    script_rows: Vec<RegistrationRow>,
    lifecycle_registration_staged: bool,
    field_map_instance: u64,
    field_map_rows: Vec<(String, u64, u64)>,
    target_field_map: TargetFieldMapProjection,
    component_count: usize,
    reference_names: Vec<String>,
}

#[derive(Serialize)]
struct RegistryRevisionProjection {
    script_active: u64,
    script_dispatch: u64,
    lifecycle: u64,
}

#[derive(Serialize)]
struct PendingProjection {
    fields: Vec<PendingFieldProjection>,
}

#[derive(Serialize)]
struct PendingFieldProjection {
    name: String,
    bytes: Vec<u8>,
    enabled: bool,
}

#[derive(Serialize)]
struct StoreEntryProjection {
    entity_index: u32,
    entity_generation: u32,
    script_type_id: u64,
    gc_handle: u64,
    callback_mask: u16,
    enabled: u8,
    started: u8,
    lifecycle_active: bool,
    attachment_identity: u64,
    insertion_sequence: u64,
    fixed_fields: Vec<u8>,
    dynamic: Vec<DynamicValueProjection>,
}

#[derive(Serialize)]
struct DynamicValueProjection {
    name: String,
    encoding: u8,
    bytes: Vec<u8>,
    version: u64,
}

#[derive(Serialize)]
struct TargetFieldMapProjection {
    type_id: u64,
    layout_fingerprint: u64,
    blob_size: u32,
    blob_alignment: u32,
    fixed: Vec<(String, u8, u16, u8)>,
    dynamic: Vec<(String, u8, u8, u8, u8, u8)>,
}
