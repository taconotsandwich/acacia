use std::collections::{BTreeMap, BTreeSet};
use std::panic::{catch_unwind, AssertUnwindSafe};

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::world::World;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world;
use acacia_scripting_core::field_map::{
    element_fixed_size, DynamicReferenceRole, FieldMapResource, ReferenceFieldRole,
    SerializedTypeOwnerKind,
};
use acacia_scripting_core::{
    AdoptedReference, DetachedReferenceNode, DynamicFieldValue, DynamicScriptFields, FfiEntity,
    FfiScriptReferenceAdoptField, FfiScriptReferenceAdoptNode, FfiScriptReferenceAdopted,
    FfiScriptReferenceBlobView, FfiScriptReferenceCollected, FfiScriptReferenceMutationPatch,
    FfiScriptReferenceMutationToken, FfiScriptReferenceView, GCHandle, PendingScriptFields,
    ReferenceEntry, ReferenceId, ReferenceMutationPatch, ReferenceMutationRollback,
    ReferenceMutationSource, ReferenceOwnerId, ReferencePayload, ReferencePayloadFingerprint,
    ReferenceTableError, ScriptReferenceTable, ScriptTypeId, ScriptTypeMap, StatusCode,
};

const OWNER_KIND_SCRIPT: u8 = 0;
const OWNER_KIND_REFERENCE: u8 = 1;
const ROLE_FIXED: u8 = 0;
const ROLE_DYNAMIC_ELEMENT: u8 = 1;
const ROLE_DYNAMIC_VALUE: u8 = 2;
const MUTATION_FLAG_CREATED_TABLE: u32 = 1;
const MUTATION_FLAG_NO_TABLE: u32 = 2;

#[derive(Debug)]
struct FfiFailure {
    status: StatusCode,
    message: String,
}

impl FfiFailure {
    fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }
}

fn fail(status: StatusCode, message: impl Into<String>) -> FfiFailure {
    FfiFailure::new(status, message)
}

fn finish(result: Result<(), FfiFailure>) -> StatusCode {
    match result {
        Ok(()) => StatusCode::Ok,
        Err(error) => {
            set_last_error(&error.message);
            error.status
        }
    }
}

fn guarded(call: impl FnOnce() -> StatusCode) -> StatusCode {
    match catch_unwind(AssertUnwindSafe(call)) {
        Ok(status) => status,
        Err(_) => {
            set_last_error("native script-reference bridge panicked");
            StatusCode::InternalError
        }
    }
}

fn empty_reference_view() -> FfiScriptReferenceView {
    FfiScriptReferenceView {
        table_owner_id: 0,
        reference_id: 0,
        concrete_type_id: 0,
        layout_id: 0,
        gc_handle: 0,
        canonical_type_name_ptr: std::ptr::null(),
        canonical_type_name_len: 0,
    }
}

fn empty_blob_view() -> FfiScriptReferenceBlobView {
    FfiScriptReferenceBlobView {
        base: std::ptr::null_mut(),
        len: 0,
        revision: 0,
    }
}

fn empty_adopted() -> FfiScriptReferenceAdopted {
    FfiScriptReferenceAdopted {
        table_owner_id: 0,
        reference_id: 0,
        concrete_type_id: 0,
        layout_id: 0,
    }
}

fn empty_collected() -> FfiScriptReferenceCollected {
    FfiScriptReferenceCollected {
        table_owner_id: 0,
        reference_id: 0,
        concrete_type_id: 0,
        layout_id: 0,
        gc_handle: 0,
    }
}

fn empty_mutation_token() -> FfiScriptReferenceMutationToken {
    FfiScriptReferenceMutationToken {
        table_owner_id: 0,
        post_revision: 0,
        source_owner_type_id: 0,
        source_reference_id: 0,
        pre_payload_fingerprint_low: 0,
        pre_payload_fingerprint_high: 0,
        post_payload_fingerprint_low: 0,
        post_payload_fingerprint_high: 0,
        first_reference_id: 0,
        node_count: 0,
        source_owner_kind: 0,
        flags: 0,
        reserved: 0,
    }
}

unsafe fn bytes_from_ptr<'a>(
    ptr: *const u8,
    len: i32,
    label: &str,
) -> Result<&'a [u8], FfiFailure> {
    if ptr.is_null() && len == 0 {
        return Ok(&[]);
    }
    if ptr.is_null() || len <= 0 {
        return Err(fail(
            StatusCode::InvalidArgument,
            format!("{label} must use either (null, 0) or a non-null pointer with positive length"),
        ));
    }
    Ok(unsafe { std::slice::from_raw_parts(ptr, len as usize) })
}

unsafe fn required_utf8<'a>(ptr: *const u8, len: i32, label: &str) -> Result<&'a str, FfiFailure> {
    if ptr.is_null() || len <= 0 {
        return Err(fail(
            StatusCode::InvalidArgument,
            format!("{label} pointer must be non-null with a positive length"),
        ));
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
    std::str::from_utf8(bytes).map_err(|_| {
        fail(
            StatusCode::InvalidArgument,
            format!("{label} is not valid UTF-8"),
        )
    })
}

unsafe fn optional_utf8<'a>(
    ptr: *const u8,
    len: i32,
    label: &str,
) -> Result<Option<&'a str>, FfiFailure> {
    if ptr.is_null() && len == 0 {
        return Ok(None);
    }
    if ptr.is_null() || len <= 0 {
        return Err(fail(
            StatusCode::InvalidArgument,
            format!("{label} must use either (null, 0) or a non-null pointer with positive length"),
        ));
    }
    unsafe { required_utf8(ptr, len, label) }.map(Some)
}

fn parse_owner_kind(raw: u8) -> Result<SerializedTypeOwnerKind, FfiFailure> {
    match raw {
        OWNER_KIND_SCRIPT => Ok(SerializedTypeOwnerKind::Script),
        OWNER_KIND_REFERENCE => Ok(SerializedTypeOwnerKind::Reference),
        _ => Err(fail(
            StatusCode::InvalidArgument,
            format!("unknown script-reference source owner kind {raw}"),
        )),
    }
}

fn parse_role(raw: u8, aggregate_path: Option<&str>) -> Result<ReferenceFieldRole, FfiFailure> {
    match raw {
        ROLE_FIXED if aggregate_path.is_none() => Ok(ReferenceFieldRole::Fixed),
        ROLE_FIXED => Err(fail(
            StatusCode::InvalidArgument,
            "a fixed reference role cannot have an aggregate path",
        )),
        ROLE_DYNAMIC_ELEMENT => Ok(ReferenceFieldRole::Dynamic {
            role: DynamicReferenceRole::Element,
            aggregate_path: aggregate_path.map(str::to_owned),
        }),
        ROLE_DYNAMIC_VALUE => Ok(ReferenceFieldRole::Dynamic {
            role: DynamicReferenceRole::Value,
            aggregate_path: aggregate_path.map(str::to_owned),
        }),
        _ => Err(fail(
            StatusCode::InvalidArgument,
            format!("unknown script-reference field role {raw}"),
        )),
    }
}

fn parse_reference_id(raw: u64, allow_null: bool) -> Result<ReferenceId, FfiFailure> {
    let id = ReferenceId::new(raw).map_err(map_table_error)?;
    if !allow_null && id.is_null() {
        return Err(fail(
            StatusCode::ReferenceNotFound,
            "reference ID zero is null",
        ));
    }
    Ok(id)
}

unsafe fn parse_detached_nodes(
    nodes_ptr: *const FfiScriptReferenceAdoptNode,
    node_count: i32,
    fields_ptr: *const FfiScriptReferenceAdoptField,
    field_count: i32,
) -> Result<Vec<DetachedReferenceNode>, FfiFailure> {
    if node_count < 0 || (node_count > 0 && nodes_ptr.is_null()) {
        return Err(fail(
            StatusCode::InvalidArgument,
            "adoption nodes require a non-null pointer for a positive count",
        ));
    }
    if node_count == 0 && !nodes_ptr.is_null() {
        return Err(fail(
            StatusCode::InvalidArgument,
            "zero adoption nodes require a null pointer",
        ));
    }
    if field_count < 0 || (field_count > 0 && fields_ptr.is_null()) {
        return Err(fail(
            StatusCode::InvalidArgument,
            "adoption fields require a non-null pointer for a positive count",
        ));
    }
    if field_count == 0 && !fields_ptr.is_null() {
        return Err(fail(
            StatusCode::InvalidArgument,
            "zero adoption fields require a null pointer",
        ));
    }
    let nodes = if node_count == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(nodes_ptr, node_count as usize) }
    };
    let fields = if field_count == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(fields_ptr, field_count as usize) }
    };
    let mut used_fields = vec![false; fields.len()];
    let mut result = Vec::with_capacity(nodes.len());

    for (node_index, node) in nodes.iter().enumerate() {
        if node.concrete_type_id == 0 {
            return Err(fail(
                StatusCode::ReferenceTypeMismatch,
                format!("adoption node {node_index} has concrete type ID zero"),
            ));
        }
        let fixed =
            unsafe { bytes_from_ptr(node.fixed_ptr, node.fixed_len, "adoption fixed payload")? }
                .to_vec();
        let start = usize::try_from(node.dynamic_field_start).map_err(|_| {
            fail(
                StatusCode::InvalidArgument,
                format!("adoption node {node_index} dynamic range start is not addressable"),
            )
        })?;
        let count = usize::try_from(node.dynamic_field_count).map_err(|_| {
            fail(
                StatusCode::InvalidArgument,
                format!("adoption node {node_index} dynamic range count is not addressable"),
            )
        })?;
        let end = start.checked_add(count).ok_or_else(|| {
            fail(
                StatusCode::InvalidArgument,
                format!("adoption node {node_index} dynamic range overflows"),
            )
        })?;
        if end > fields.len() {
            return Err(fail(
                StatusCode::InvalidArgument,
                format!(
                    "adoption node {node_index} dynamic range {start}..{end} exceeds {field_count} fields"
                ),
            ));
        }
        let mut dynamic = BTreeMap::new();
        for field_index in start..end {
            if std::mem::replace(&mut used_fields[field_index], true) {
                return Err(fail(
                    StatusCode::InvalidArgument,
                    format!("adoption dynamic field index {field_index} belongs to multiple nodes"),
                ));
            }
            let field = &fields[field_index];
            let name = unsafe {
                required_utf8(
                    field.name_ptr,
                    field.name_len,
                    "adoption dynamic field name",
                )?
            };
            let data = unsafe {
                bytes_from_ptr(
                    field.data_ptr,
                    field.data_len,
                    "adoption dynamic field payload",
                )?
            }
            .to_vec();
            if dynamic.insert(name.to_owned(), data).is_some() {
                return Err(fail(
                    StatusCode::InvalidArgument,
                    format!("adoption node {node_index} repeats dynamic field {name:?}"),
                ));
            }
        }
        result.push(DetachedReferenceNode::new(
            node.concrete_type_id,
            ReferencePayload::new(fixed, dynamic),
        ));
    }
    if let Some(unused) = used_fields.iter().position(|used| !used) {
        return Err(fail(
            StatusCode::InvalidArgument,
            format!("adoption dynamic field index {unused} belongs to no node"),
        ));
    }
    Ok(result)
}

unsafe fn parse_mutation_patches(
    patches_ptr: *const FfiScriptReferenceMutationPatch,
    patch_count: i32,
) -> Result<Vec<ReferenceMutationPatch>, FfiFailure> {
    if patch_count <= 0 || patches_ptr.is_null() {
        return Err(fail(
            StatusCode::InvalidArgument,
            "reference mutation patches require a non-null pointer and positive count",
        ));
    }
    let patches = unsafe { std::slice::from_raw_parts(patches_ptr, patch_count as usize) };
    let mut result = Vec::with_capacity(patches.len());
    for (index, patch) in patches.iter().enumerate() {
        let name = unsafe {
            required_utf8(
                patch.name_ptr,
                patch.name_len,
                "reference mutation field name",
            )?
        };
        let expected = unsafe {
            bytes_from_ptr(
                patch.expected_ptr,
                patch.expected_len,
                "reference mutation expected bytes",
            )?
        }
        .to_vec();
        let replacement = unsafe {
            bytes_from_ptr(
                patch.replacement_ptr,
                patch.replacement_len,
                "reference mutation replacement bytes",
            )?
        }
        .to_vec();
        if name.is_empty() {
            return Err(fail(
                StatusCode::InvalidArgument,
                format!("reference mutation patch {index} has an empty field name"),
            ));
        }
        result.push(ReferenceMutationPatch::new(
            name.to_owned(),
            expected,
            replacement,
        ));
    }
    Ok(result)
}

fn mutation_source(
    owner_kind: SerializedTypeOwnerKind,
    owner_type_id: u64,
    source_reference_id: ReferenceId,
) -> ReferenceMutationSource {
    match owner_kind {
        SerializedTypeOwnerKind::Script => ReferenceMutationSource::script(owner_type_id),
        SerializedTypeOwnerKind::Reference => {
            ReferenceMutationSource::reference(owner_type_id, source_reference_id)
        }
    }
}

fn map_table_error(error: ReferenceTableError) -> FfiFailure {
    let status = match error {
        ReferenceTableError::MissingReference(_)
        | ReferenceTableError::MissingReferenceTarget { .. }
        | ReferenceTableError::MissingExternalReference(_)
        | ReferenceTableError::NullReferenceId => StatusCode::ReferenceNotFound,
        ReferenceTableError::CrossOwner { .. } | ReferenceTableError::EntityAlreadyBound { .. } => {
            StatusCode::ReferenceOwnerMismatch
        }
        ReferenceTableError::ContractMismatch { .. } => StatusCode::ReferenceContractMismatch,
        ReferenceTableError::UnknownConcreteType(_)
        | ReferenceTableError::UnknownSerializedType { .. }
        | ReferenceTableError::MutationSourceTypeMismatch { .. } => {
            StatusCode::ReferenceTypeMismatch
        }
        ReferenceTableError::MutationSourceLayoutMismatch { .. } => {
            StatusCode::ReferenceLayoutMismatch
        }
        ReferenceTableError::InvalidSchema(_) => StatusCode::ReferenceContractMismatch,
        ReferenceTableError::ReferenceIdOutOfRange(_)
        | ReferenceTableError::NullReferenceOwnerId
        | ReferenceTableError::ReferenceIdExhausted
        | ReferenceTableError::DuplicateReference(_)
        | ReferenceTableError::StaleMark { .. }
        | ReferenceTableError::NullGcHandle
        | ReferenceTableError::RevisionExhausted
        | ReferenceTableError::ReferenceTypeNotFactoryEligible { .. }
        | ReferenceTableError::FixedPayloadSize { .. }
        | ReferenceTableError::UnexpectedDynamicField { .. }
        | ReferenceTableError::DynamicFieldAliasConflict { .. }
        | ReferenceTableError::MissingDynamicField { .. }
        | ReferenceTableError::InvalidDynamicPayload { .. }
        | ReferenceTableError::MalformedReferencePayload
        | ReferenceTableError::EmptyDetachedGraph
        | ReferenceTableError::DetachedGraphTooLarge(_)
        | ReferenceTableError::DetachedReferenceOutOfRange { .. }
        | ReferenceTableError::MissingExternalReferenceOwner
        | ReferenceTableError::NullExternalReferenceId
        | ReferenceTableError::AdoptionIdentityChanged { .. }
        | ReferenceTableError::EmptyMutationPatches
        | ReferenceTableError::DuplicateMutationField(_)
        | ReferenceTableError::MutationPatchesOutOfOrder { .. }
        | ReferenceTableError::UnknownMutationField { .. }
        | ReferenceTableError::MutationPatchSize { .. }
        | ReferenceTableError::MutationPatchStale { .. }
        | ReferenceTableError::MutationPatchChanged { .. }
        | ReferenceTableError::InvalidMutationSource(_)
        | ReferenceTableError::MutationRollbackSourceMismatch
        | ReferenceTableError::StaleMutationRollback { .. }
        | ReferenceTableError::MutationPayloadChanged
        | ReferenceTableError::MutationRollbackPatchMismatch
        | ReferenceTableError::ReferenceMutationRequired { .. } => StatusCode::InvalidArgument,
    };
    fail(status, error.to_string())
}

fn require_table_mut(
    world: &mut World,
    entity: Entity,
) -> Result<&mut ScriptReferenceTable, FfiFailure> {
    if !world.is_alive(entity) {
        return Err(fail(StatusCode::EntityDead, "entity is not alive"));
    }
    let table = world
        .get_component_mut::<ScriptReferenceTable>(entity)
        .ok_or_else(|| {
            fail(
                StatusCode::ReferenceNotFound,
                "entity has no script reference table",
            )
        })?;
    table.bind_entity(entity).map_err(map_table_error)?;
    Ok(table)
}

fn validate_script_source_attached(
    world: &World,
    entity: Entity,
    source_owner_type_id: u64,
) -> Result<(), FfiFailure> {
    let canonical_type_id = world
        .get_resource::<FieldMapResource>()
        .and_then(|field_map| field_map.get_by_id(source_owner_type_id))
        .map(|entry| entry.type_id)
        .unwrap_or(source_owner_type_id);
    let type_map = world.get_resource::<ScriptTypeMap>().ok_or_else(|| {
        fail(
            StatusCode::ScriptNotFound,
            "script type map is not installed",
        )
    })?;
    let component_id = type_map
        .component_id(ScriptTypeId(canonical_type_id))
        .or_else(|| type_map.component_id(ScriptTypeId(source_owner_type_id)))
        .ok_or_else(|| {
            fail(
                StatusCode::ScriptNotFound,
                format!("source script type {source_owner_type_id:#018x} is not registered"),
            )
        })?;
    if !world.has_component_by_id(entity, component_id) {
        return Err(fail(
            StatusCode::ScriptNotFound,
            format!(
                "source script type {source_owner_type_id:#018x} is not attached to the destination entity"
            ),
        ));
    }
    Ok(())
}

fn script_payload_snapshot(
    world: &World,
    entity: Entity,
    source_owner_type_id: u64,
) -> Result<(Option<ComponentTypeId>, u64, ReferencePayload), FfiFailure> {
    let layout = world
        .get_resource::<FieldMapResource>()
        .and_then(|field_map| field_map.get_by_id(source_owner_type_id))
        .cloned()
        .ok_or_else(|| {
            fail(
                StatusCode::ReferenceTypeMismatch,
                format!(
                    "source script type {source_owner_type_id:#018x} is absent from the field map"
                ),
            )
        })?;
    let type_map = world.get_resource::<ScriptTypeMap>().ok_or_else(|| {
        fail(
            StatusCode::ScriptNotFound,
            "script type map is not installed",
        )
    })?;
    let canonical_type_id = ScriptTypeId(layout.type_id);
    let authored_type_id = ScriptTypeId(source_owner_type_id);
    let blob_component_id = type_map
        .field_blob_component_id(canonical_type_id)
        .or_else(|| type_map.field_blob_component_id(authored_type_id));
    let mut fixed = vec![0; layout.blob_size as usize];
    if !fixed.is_empty() {
        let component_id = blob_component_id.ok_or_else(|| {
            fail(
                StatusCode::ComponentNotFound,
                "source script has no fixed field blob component",
            )
        })?;
        let copied = unsafe {
            world.get_component_bytes_by_id(entity, component_id, fixed.as_mut_ptr(), fixed.len())
        };
        if copied != Some(fixed.len()) {
            return Err(fail(
                StatusCode::ComponentNotFound,
                "source script fixed field blob is not attached to the entity",
            ));
        }
    }

    let fields = world.get_component::<DynamicScriptFields>(entity);
    let mut dynamic = BTreeMap::new();
    for field in &layout.dynamic_fields {
        let current = fields
            .and_then(|fields| fields.get(layout.type_id, &field.name))
            .or_else(|| fields.and_then(|fields| fields.get(source_owner_type_id, &field.name)));
        let bytes = if let Some(current) = current {
            current.bytes.clone()
        } else {
            layout
                .dynamic_defaults
                .iter()
                .find(|default| default.name == field.name)
                .map(|default| default.bytes.clone())
                .ok_or_else(|| {
                    fail(
                        StatusCode::ComponentNotFound,
                        format!(
                            "source script dynamic field {:?} is missing and has no default",
                            field.name
                        ),
                    )
                })?
        };
        dynamic.insert(field.name.clone(), bytes);
    }
    Ok((
        blob_component_id,
        layout.type_id,
        ReferencePayload::new(fixed, dynamic),
    ))
}

fn write_script_payload(
    world: &mut World,
    entity: Entity,
    blob_component_id: Option<ComponentTypeId>,
    canonical_type_id: u64,
    previous: &ReferencePayload,
    next: &ReferencePayload,
) -> Result<(), FfiFailure> {
    if previous.fixed() != next.fixed() {
        let component_id = blob_component_id.ok_or_else(|| {
            fail(
                StatusCode::ComponentNotFound,
                "source script fixed field blob disappeared before commit",
            )
        })?;
        write_script_fixed(world, entity, component_id, next.fixed())?;
    }
    let changed = next
        .dynamic()
        .iter()
        .filter(|(name, bytes)| previous.dynamic().get(*name) != Some(*bytes))
        .map(|(name, bytes)| (name.clone(), bytes.clone()))
        .collect::<Vec<_>>();
    if changed.is_empty() {
        return Ok(());
    }
    super::fields::ensure_dynamic_script_fields(world, entity);
    let fields = world
        .get_component_mut::<DynamicScriptFields>(entity)
        .ok_or_else(|| {
            fail(
                StatusCode::InternalError,
                "dynamic script field storage could not be created",
            )
        })?;
    for (name, bytes) in changed {
        fields.set(canonical_type_id, name, DynamicFieldValue::binary(bytes));
    }
    Ok(())
}

fn write_script_fixed(
    world: &mut World,
    entity: Entity,
    component_id: ComponentTypeId,
    fixed: &[u8],
) -> Result<(), FfiFailure> {
    let target =
        unsafe { world.get_component_ptr_mut_by_id(entity, component_id) }.ok_or_else(|| {
            fail(
                StatusCode::ComponentNotFound,
                "source script fixed field blob disappeared before commit",
            )
        })?;
    if !fixed.is_empty() {
        unsafe { std::ptr::copy_nonoverlapping(fixed.as_ptr(), target, fixed.len()) };
    }
    Ok(())
}

fn collect_script_roots(
    world: &World,
    entity: Entity,
    table: &ScriptReferenceTable,
) -> Result<Vec<acacia_scripting_core::ReferenceRoot>, FfiFailure> {
    let script_types = world.get_resource::<ScriptTypeMap>().ok_or_else(|| {
        fail(
            StatusCode::ScriptNotFound,
            "script type map is not installed",
        )
    })?;
    let attached = script_types
        .iter_script_components()
        .filter_map(|(component_id, script_type_id)| {
            world.has_component_by_id(entity, *component_id).then_some((
                *script_type_id,
                script_types.field_blob_component_id(*script_type_id),
            ))
        })
        .collect::<Vec<_>>();
    let field_map = world
        .get_resource::<FieldMapResource>()
        .ok_or_else(|| fail(StatusCode::InternalError, "field map is not installed"))?;
    let dynamic_fields = world.get_component::<DynamicScriptFields>(entity);
    let mut roots = BTreeSet::new();

    for (script_type_id, blob_component_id) in attached {
        let layout = field_map.get_by_id(script_type_id.0).ok_or_else(|| {
            fail(
                StatusCode::InternalError,
                format!(
                    "attached script type {:#018x} is missing from the authoritative field map",
                    script_type_id.0
                ),
            )
        })?;
        let mut fixed = vec![0; layout.blob_size as usize];
        if !fixed.is_empty() {
            let component_id = blob_component_id.ok_or_else(|| {
                fail(
                    StatusCode::ComponentNotFound,
                    format!(
                        "attached script type {:#018x} has no fixed field blob component",
                        script_type_id.0
                    ),
                )
            })?;
            let copied = unsafe {
                world.get_component_bytes_by_id(
                    entity,
                    component_id,
                    fixed.as_mut_ptr(),
                    fixed.len(),
                )
            };
            if copied != Some(fixed.len()) {
                return Err(fail(
                    StatusCode::ComponentNotFound,
                    format!(
                        "attached script type {:#018x} fixed field blob is missing",
                        script_type_id.0
                    ),
                ));
            }
        }

        let mut dynamic = BTreeMap::new();
        for field in &layout.dynamic_fields {
            let value = dynamic_fields
                .and_then(|fields| fields.get(layout.type_id, &field.name))
                .or_else(|| {
                    dynamic_fields.and_then(|fields| fields.get(script_type_id.0, &field.name))
                });
            let bytes = if let Some(value) = value {
                value.bytes.clone()
            } else {
                layout
                    .dynamic_defaults
                    .iter()
                    .find(|default| default.name == field.name)
                    .map(|default| default.bytes.clone())
                    .ok_or_else(|| {
                        fail(
                            StatusCode::ComponentNotFound,
                            format!(
                                "attached script type {:#018x} dynamic field {:?} is missing",
                                script_type_id.0, field.name
                            ),
                        )
                    })?
            };
            dynamic.insert(field.name.clone(), bytes);
        }
        let payload = ReferencePayload::new(fixed, dynamic);
        for root in table
            .roots_from_script_payload(script_type_id.0, &payload)
            .map_err(map_table_error)?
        {
            roots.insert(root.id());
        }
    }

    roots
        .into_iter()
        .map(|id| table.root(id).map_err(map_table_error))
        .collect()
}

fn exact_entry<'a>(
    table: &'a ScriptReferenceTable,
    table_owner_id: u64,
    reference_id: ReferenceId,
    concrete_type_id: u64,
    layout_id: u64,
) -> Result<&'a ReferenceEntry, FfiFailure> {
    if table.owner().get() != table_owner_id {
        return Err(fail(
            StatusCode::ReferenceOwnerMismatch,
            format!(
                "reference table owner mismatch: expected {}, actual {}",
                table_owner_id,
                table.owner().get()
            ),
        ));
    }
    let entry = table.get(reference_id).ok_or_else(|| {
        fail(
            StatusCode::ReferenceNotFound,
            format!("reference ID {} does not exist", reference_id.get()),
        )
    })?;
    if entry.concrete_type_id() != concrete_type_id {
        return Err(fail(
            StatusCode::ReferenceTypeMismatch,
            format!(
                "reference type mismatch: expected {concrete_type_id:#018x}, actual {:#018x}",
                entry.concrete_type_id()
            ),
        ));
    }
    if entry.layout_id().get() != layout_id {
        return Err(fail(
            StatusCode::ReferenceLayoutMismatch,
            format!(
                "reference layout mismatch: expected {layout_id:#018x}, actual {:#018x}",
                entry.layout_id().get()
            ),
        ));
    }
    Ok(entry)
}

fn adopted_to_ffi(table_owner_id: u64, adopted: &AdoptedReference) -> FfiScriptReferenceAdopted {
    FfiScriptReferenceAdopted {
        table_owner_id,
        reference_id: adopted.id().get(),
        concrete_type_id: adopted.concrete_type_id(),
        layout_id: adopted.layout_id().get(),
    }
}

fn collected_to_ffi(
    table_owner_id: u64,
    collected: &acacia_scripting_core::CollectedReference,
) -> FfiScriptReferenceCollected {
    FfiScriptReferenceCollected {
        table_owner_id,
        reference_id: collected.id().get(),
        concrete_type_id: collected.entry().concrete_type_id(),
        layout_id: collected.entry().layout_id().get(),
        gc_handle: collected.entry().gc_handle().0,
    }
}

pub fn collect_deferred_script_references_from_world(
    world: &mut World,
    entity: Entity,
) -> Result<usize, String> {
    if !world.is_alive(entity) {
        return Err("entity is not alive during deferred reference collection".to_owned());
    }
    if world
        .get_component::<PendingScriptFields>(entity)
        .is_some_and(|pending| !pending.is_empty())
    {
        return Ok(0);
    }
    let Some(table) = world.get_component::<ScriptReferenceTable>(entity) else {
        return Ok(0);
    };
    let owner = table.owner().get();
    let roots = collect_script_roots(world, entity, table)
        .map_err(|error| format!("{:?}: {}", error.status, error.message))?;
    let mark = table
        .mark(&roots)
        .map_err(|error| format!("deferred reference collection failed: {error}"))?;
    let required = table
        .iter()
        .filter(|(id, _)| !mark.is_reachable(*id))
        .count();
    if required == 0 {
        return Ok(0);
    }
    let callback = world
        .get_resource::<acacia_scripting_core::dispatch::ScriptDispatcher>()
        .and_then(|dispatcher| dispatcher.on_references_collected)
        .ok_or_else(|| {
            "deferred reference collection has no managed collection callback".to_owned()
        })?;
    let count = i32::try_from(required)
        .map_err(|_| "deferred reference collection exceeds the C ABI range".to_owned())?;
    let collected = world
        .get_component_mut::<ScriptReferenceTable>(entity)
        .expect("reference table was present before deferred collection")
        .sweep(mark)
        .map_err(|error| format!("deferred reference collection failed: {error}"))?;
    let records = collected
        .iter()
        .map(|entry| collected_to_ffi(owner, entry))
        .collect::<Vec<_>>();
    debug_assert_eq!(records.len(), required);
    let status = unsafe { callback(FfiEntity::from(entity), records.as_ptr(), count) };
    if let Some(fatal) = acacia_scripting_core::script_fatal::take() {
        return Err(format!(
            "engine-access violation during deferred reference collection callback: {}",
            fatal.message
        ));
    }
    if status != StatusCode::Ok {
        return Err(format!(
            "managed deferred reference collection callback failed with {status:?}"
        ));
    }
    Ok(records.len())
}

fn validate_reference_source(
    table: &ScriptReferenceTable,
    source_owner_type_id: u64,
    source_table_owner_id: u64,
    source_reference_id: ReferenceId,
) -> Result<(), FfiFailure> {
    if source_table_owner_id != table.owner().get() {
        return Err(fail(
            StatusCode::ReferenceOwnerMismatch,
            format!(
                "source table owner mismatch: expected {}, actual {}",
                source_table_owner_id,
                table.owner().get()
            ),
        ));
    }
    let source = table.get(source_reference_id).ok_or_else(|| {
        fail(
            StatusCode::ReferenceNotFound,
            format!(
                "source reference ID {} does not exist",
                source_reference_id.get()
            ),
        )
    })?;
    let expected_name = table
        .canonical_reference_type_name(source_owner_type_id)
        .ok_or_else(|| {
            fail(
                StatusCode::ReferenceTypeMismatch,
                format!("unknown source reference type {source_owner_type_id:#018x}"),
            )
        })?;
    let actual_name = table
        .canonical_reference_type_name(source.concrete_type_id())
        .ok_or_else(|| {
            fail(
                StatusCode::ReferenceTypeMismatch,
                format!(
                    "source reference has unknown concrete type {:#018x}",
                    source.concrete_type_id()
                ),
            )
        })?;
    if expected_name != actual_name {
        return Err(fail(
            StatusCode::ReferenceTypeMismatch,
            format!(
                "source reference type mismatch: expected {expected_name:?}, actual {actual_name:?}"
            ),
        ));
    }
    let expected_layout = table
        .schema()
        .reference_layout_id(source_owner_type_id)
        .ok_or_else(|| {
            fail(
                StatusCode::ReferenceTypeMismatch,
                format!("unknown source reference type {source_owner_type_id:#018x}"),
            )
        })?;
    if source.layout_id() != expected_layout {
        return Err(fail(
            StatusCode::ReferenceLayoutMismatch,
            format!(
                "source reference layout mismatch: expected {:#018x}, actual {:#018x}",
                expected_layout.get(),
                source.layout_id().get()
            ),
        ));
    }
    Ok(())
}

/// Resolve a table-local RID through the exact source field-role contract.
///
/// A successful nonnull view borrows its canonical type-name bytes from the
/// table schema. The caller must copy them immediately; the pointer is valid
/// only while `entity` retains the exact returned table owner.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_reference_resolve(
    entity: FfiEntity,
    source_owner_kind: u8,
    source_owner_type_id: u64,
    source_table_owner_id: u64,
    source_reference_id: u64,
    field_name_ptr: *const u8,
    field_name_len: i32,
    role: u8,
    aggregate_path_ptr: *const u8,
    aggregate_path_len: i32,
    target_reference_id: u64,
    out_view: *mut FfiScriptReferenceView,
) -> StatusCode {
    guarded(|| {
        if out_view.is_null() {
            return finish(Err(fail(
                StatusCode::InvalidArgument,
                "out_view pointer is null",
            )));
        }
        unsafe { out_view.write(empty_reference_view()) };

        let result = (|| {
            if source_owner_type_id == 0 {
                return Err(fail(
                    StatusCode::ReferenceTypeMismatch,
                    "source owner type ID is zero",
                ));
            }
            let owner_kind = parse_owner_kind(source_owner_kind)?;
            let field_name =
                unsafe { required_utf8(field_name_ptr, field_name_len, "field name") }?;
            let aggregate_path =
                unsafe { optional_utf8(aggregate_path_ptr, aggregate_path_len, "aggregate path") }?;
            let role = parse_role(role, aggregate_path)?;
            let target_reference_id = parse_reference_id(target_reference_id, true)?;
            let source_reference_id = parse_reference_id(source_reference_id, true)?;

            match owner_kind {
                SerializedTypeOwnerKind::Script
                    if source_table_owner_id != 0 || !source_reference_id.is_null() =>
                {
                    return Err(fail(
                        StatusCode::ReferenceOwnerMismatch,
                        "script reference sources require table owner ID 0 and source RID 0",
                    ));
                }
                SerializedTypeOwnerKind::Reference
                    if source_table_owner_id == 0 || source_reference_id.is_null() =>
                {
                    return Err(fail(
                        StatusCode::ReferenceOwnerMismatch,
                        "reference-object sources require nonzero table owner and source RID values",
                    ));
                }
                _ => {}
            }

            if target_reference_id.is_null() {
                return Ok(());
            }

            let resolved = write_world(|world| {
                if owner_kind == SerializedTypeOwnerKind::Script {
                    validate_script_source_attached(
                        world,
                        Entity::from(entity),
                        source_owner_type_id,
                    )?;
                }
                let table = require_table_mut(world, Entity::from(entity))?;
                if owner_kind == SerializedTypeOwnerKind::Reference {
                    validate_reference_source(
                        table,
                        source_owner_type_id,
                        source_table_owner_id,
                        source_reference_id,
                    )?;
                }
                let target = table
                    .resolve_target(
                        owner_kind,
                        source_owner_type_id,
                        field_name,
                        role,
                        target_reference_id,
                    )
                    .map_err(map_table_error)?
                    .ok_or_else(|| {
                        fail(
                            StatusCode::ReferenceNotFound,
                            "nonnull reference resolve returned no entry",
                        )
                    })?;
                let type_name = table
                    .canonical_reference_type_name(target.concrete_type_id())
                    .ok_or_else(|| {
                        fail(
                            StatusCode::ReferenceTypeMismatch,
                            format!(
                                "resolved reference has unknown concrete type {:#018x}",
                                target.concrete_type_id()
                            ),
                        )
                    })?;
                let name_len = u32::try_from(type_name.len()).map_err(|_| {
                    fail(
                        StatusCode::InternalError,
                        "canonical reference type name exceeds the C ABI length range",
                    )
                })?;
                Ok(FfiScriptReferenceView {
                    table_owner_id: table.owner().get(),
                    reference_id: target_reference_id.get(),
                    concrete_type_id: target.concrete_type_id(),
                    layout_id: target.layout_id().get(),
                    gc_handle: target.gc_handle().0,
                    canonical_type_name_ptr: type_name.as_ptr(),
                    canonical_type_name_len: name_len,
                })
            })
            .ok_or_else(|| fail(StatusCode::InternalError, "no world pointer set"))??;
            unsafe { out_view.write(resolved) };
            Ok(())
        })();
        finish(result)
    })
}

#[no_mangle]
pub unsafe extern "C" fn acacia_script_reference_try_install_gc_handle(
    entity: FfiEntity,
    table_owner_id: u64,
    reference_id: u64,
    concrete_type_id: u64,
    layout_id: u64,
    candidate_gc_handle: u64,
    out_winner_gc_handle: *mut u64,
) -> StatusCode {
    guarded(|| {
        if out_winner_gc_handle.is_null() {
            return finish(Err(fail(
                StatusCode::InvalidArgument,
                "out_winner_gc_handle pointer is null",
            )));
        }
        unsafe { out_winner_gc_handle.write(0) };
        let result = (|| {
            if candidate_gc_handle == 0 {
                return Err(fail(
                    StatusCode::InvalidArgument,
                    "candidate GC handle zero is invalid",
                ));
            }
            let reference_id = parse_reference_id(reference_id, false)?;
            let winner = write_world(|world| {
                let table = require_table_mut(world, Entity::from(entity))?;
                exact_entry(
                    table,
                    table_owner_id,
                    reference_id,
                    concrete_type_id,
                    layout_id,
                )?;
                table
                    .try_install_gc_handle(reference_id, GCHandle(candidate_gc_handle))
                    .map(|handle| handle.0)
                    .map_err(map_table_error)
            })
            .ok_or_else(|| fail(StatusCode::InternalError, "no world pointer set"))??;
            unsafe { out_winner_gc_handle.write(winner) };
            Ok(())
        })();
        finish(result)
    })
}

/// Return a writable fixed-blob pointer for an exact reference identity.
///
/// The pointer is valid only while the entity retains `table_owner_id` and
/// [`acacia_script_reference_get_table_revision`] still returns `revision`.
/// Managed code must never write RID slots through this raw scalar view.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_reference_get_blob_ptr(
    entity: FfiEntity,
    table_owner_id: u64,
    reference_id: u64,
    concrete_type_id: u64,
    layout_id: u64,
    out_view: *mut FfiScriptReferenceBlobView,
) -> StatusCode {
    guarded(|| {
        if out_view.is_null() {
            return finish(Err(fail(
                StatusCode::InvalidArgument,
                "out_view pointer is null",
            )));
        }
        unsafe { out_view.write(empty_blob_view()) };
        let result = (|| {
            let reference_id = parse_reference_id(reference_id, false)?;
            let view = write_world(|world| {
                let table = require_table_mut(world, Entity::from(entity))?;
                exact_entry(
                    table,
                    table_owner_id,
                    reference_id,
                    concrete_type_id,
                    layout_id,
                )?;
                let revision = table.revision();
                let entry = table.get_mut(reference_id).ok_or_else(|| {
                    fail(
                        StatusCode::ReferenceNotFound,
                        format!("reference ID {} does not exist", reference_id.get()),
                    )
                })?;
                let len = u32::try_from(entry.fixed().len()).map_err(|_| {
                    fail(
                        StatusCode::InternalError,
                        "reference fixed blob exceeds the C ABI length range",
                    )
                })?;
                Ok(FfiScriptReferenceBlobView {
                    base: if len == 0 {
                        std::ptr::null_mut()
                    } else {
                        entry.fixed_mut().as_mut_ptr()
                    },
                    len,
                    revision,
                })
            })
            .ok_or_else(|| fail(StatusCode::InternalError, "no world pointer set"))??;
            unsafe { out_view.write(view) };
            Ok(())
        })();
        finish(result)
    })
}

#[no_mangle]
pub unsafe extern "C" fn acacia_script_reference_get_table_revision(
    entity: FfiEntity,
    table_owner_id: u64,
    out_revision: *mut u64,
) -> StatusCode {
    guarded(|| {
        if out_revision.is_null() {
            return finish(Err(fail(
                StatusCode::InvalidArgument,
                "out_revision pointer is null",
            )));
        }
        unsafe { out_revision.write(0) };
        let result = (|| {
            let revision = write_world(|world| {
                let table = require_table_mut(world, Entity::from(entity))?;
                if table.owner().get() != table_owner_id {
                    return Err(fail(
                        StatusCode::ReferenceOwnerMismatch,
                        format!(
                            "reference table owner mismatch: expected {table_owner_id}, actual {}",
                            table.owner().get()
                        ),
                    ));
                }
                Ok(table.revision())
            })
            .ok_or_else(|| fail(StatusCode::InternalError, "no world pointer set"))??;
            unsafe { out_revision.write(revision) };
            Ok(())
        })();
        finish(result)
    })
}

#[no_mangle]
pub unsafe extern "C" fn acacia_script_reference_get_dynamic_field(
    entity: FfiEntity,
    table_owner_id: u64,
    reference_id: u64,
    concrete_type_id: u64,
    layout_id: u64,
    field_name_ptr: *const u8,
    field_name_len: i32,
    out_buf: *mut u8,
    buf_len: i32,
    out_len: *mut i32,
) -> StatusCode {
    guarded(|| {
        if out_len.is_null() {
            return finish(Err(fail(
                StatusCode::InvalidArgument,
                "out_len pointer is null",
            )));
        }
        unsafe { out_len.write(0) };
        let result = (|| {
            let query_only = out_buf.is_null() && buf_len == 0;
            if !query_only && (out_buf.is_null() || buf_len < 0) {
                return Err(fail(
                    StatusCode::InvalidArgument,
                    "output buffer must use either (null, 0) or a non-null pointer with nonnegative capacity",
                ));
            }
            let field_name =
                unsafe { required_utf8(field_name_ptr, field_name_len, "field name") }?;
            let reference_id = parse_reference_id(reference_id, false)?;
            let bytes = write_world(|world| {
                let table = require_table_mut(world, Entity::from(entity))?;
                let entry = exact_entry(
                    table,
                    table_owner_id,
                    reference_id,
                    concrete_type_id,
                    layout_id,
                )?;
                entry.dynamic().get(field_name).cloned().ok_or_else(|| {
                    fail(
                        StatusCode::InvalidArgument,
                        format!("reference dynamic field {field_name:?} does not exist"),
                    )
                })
            })
            .ok_or_else(|| fail(StatusCode::InternalError, "no world pointer set"))??;
            let required = i32::try_from(bytes.len()).map_err(|_| {
                fail(
                    StatusCode::InternalError,
                    "reference dynamic field exceeds the C ABI length range",
                )
            })?;
            unsafe { out_len.write(required) };
            if query_only {
                return Ok(());
            }
            if buf_len < required {
                return Err(fail(
                    StatusCode::InvalidArgument,
                    format!(
                        "output buffer has {buf_len} bytes but reference dynamic field requires {required}"
                    ),
                ));
            }
            if !bytes.is_empty() {
                unsafe {
                    std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len());
                }
            }
            Ok(())
        })();
        finish(result)
    })
}

#[no_mangle]
pub unsafe extern "C" fn acacia_script_reference_set_dynamic_field(
    entity: FfiEntity,
    table_owner_id: u64,
    reference_id: u64,
    concrete_type_id: u64,
    layout_id: u64,
    field_name_ptr: *const u8,
    field_name_len: i32,
    data_ptr: *const u8,
    data_len: i32,
) -> StatusCode {
    guarded(|| {
        let result = (|| {
            let field_name =
                unsafe { required_utf8(field_name_ptr, field_name_len, "field name") }?;
            let bytes = if data_ptr.is_null() && data_len == 0 {
                Vec::new()
            } else if data_ptr.is_null() || data_len <= 0 {
                return Err(fail(
                    StatusCode::InvalidArgument,
                    "field data must use either (null, 0) or a non-null pointer with positive length",
                ));
            } else {
                unsafe { std::slice::from_raw_parts(data_ptr, data_len as usize) }.to_vec()
            };
            let reference_id = parse_reference_id(reference_id, false)?;
            write_world(|world| {
                let table = require_table_mut(world, Entity::from(entity))?;
                exact_entry(
                    table,
                    table_owner_id,
                    reference_id,
                    concrete_type_id,
                    layout_id,
                )?;
                if table
                    .schema()
                    .dynamic_field_contains_reference(
                        SerializedTypeOwnerKind::Reference,
                        concrete_type_id,
                        field_name,
                    )
                    .map_err(map_table_error)?
                {
                    return Err(fail(
                        StatusCode::InvalidArgument,
                        "serialized-reference fields must be written through the atomic reference mutation API",
                    ));
                }
                table
                    .replace_dynamic_field(reference_id, field_name, bytes)
                    .map_err(map_table_error)
            })
            .ok_or_else(|| fail(StatusCode::InternalError, "no world pointer set"))??;
            Ok(())
        })();
        finish(result)
    })
}

#[no_mangle]
pub unsafe extern "C" fn acacia_script_reference_get_script_mutation_field(
    entity: FfiEntity,
    source_owner_type_id: u64,
    field_name_ptr: *const u8,
    field_name_len: i32,
    out_buf: *mut u8,
    buf_len: i32,
    out_len: *mut i32,
) -> StatusCode {
    guarded(|| {
        if out_len.is_null() {
            return finish(Err(fail(
                StatusCode::InvalidArgument,
                "script mutation field output length pointer is null",
            )));
        }
        unsafe { out_len.write(0) };
        let result = (|| {
            if source_owner_type_id == 0 {
                return Err(fail(
                    StatusCode::ReferenceTypeMismatch,
                    "script mutation source owner type ID is zero",
                ));
            }
            if buf_len < 0 || (out_buf.is_null() && buf_len != 0) {
                return Err(fail(
                    StatusCode::InvalidArgument,
                    "script mutation field output must use (null, 0) or a non-null buffer with nonnegative capacity",
                ));
            }
            let field_name =
                unsafe { required_utf8(field_name_ptr, field_name_len, "field name")? };
            let bytes = write_world(|world| {
                let entity = Entity::from(entity);
                validate_script_source_attached(world, entity, source_owner_type_id)?;
                let (_, canonical_type_id, payload) =
                    script_payload_snapshot(world, entity, source_owner_type_id)?;
                let layout = world
                    .get_resource::<FieldMapResource>()
                    .and_then(|field_map| field_map.get_by_id(canonical_type_id))
                    .ok_or_else(|| {
                        fail(
                            StatusCode::InternalError,
                            "canonical script type disappeared from the field map",
                        )
                    })?;
                if let Some(field) = layout.fields.iter().find(|field| field.name == field_name) {
                    let width = element_fixed_size(field.type_tag).ok_or_else(|| {
                        fail(
                            StatusCode::InternalError,
                            format!(
                                "script mutation fixed field {field_name:?} has unsupported tag {}",
                                field.type_tag
                            ),
                        )
                    })?;
                    let start = usize::from(field.ecs_offset);
                    let end = start.checked_add(width).ok_or_else(|| {
                        fail(
                            StatusCode::InternalError,
                            "script mutation fixed field range overflows",
                        )
                    })?;
                    return payload
                        .fixed()
                        .get(start..end)
                        .map(<[u8]>::to_vec)
                        .ok_or_else(|| {
                            fail(
                                StatusCode::InternalError,
                                "script mutation fixed field lies outside its owner payload",
                            )
                        });
                }
                if layout
                    .dynamic_fields
                    .iter()
                    .any(|field| field.name == field_name)
                {
                    return payload.dynamic().get(field_name).cloned().ok_or_else(|| {
                        fail(
                            StatusCode::InternalError,
                            "script mutation dynamic field is missing from its complete snapshot",
                        )
                    });
                }
                Err(fail(
                    StatusCode::InvalidArgument,
                    format!("script mutation field {field_name:?} is absent from the field map"),
                ))
            })
            .ok_or_else(|| fail(StatusCode::InternalError, "no world pointer set"))??;
            let required = i32::try_from(bytes.len()).map_err(|_| {
                fail(
                    StatusCode::InternalError,
                    "script mutation field exceeds the C ABI length range",
                )
            })?;
            unsafe { out_len.write(required) };
            if out_buf.is_null() {
                return Ok(());
            }
            if buf_len < required {
                return Err(fail(
                    StatusCode::InvalidArgument,
                    format!(
                        "script mutation field output has {buf_len} bytes but requires {required}"
                    ),
                ));
            }
            if !bytes.is_empty() {
                unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len()) };
            }
            Ok(())
        })();
        finish(result)
    })
}

#[no_mangle]
pub unsafe extern "C" fn acacia_script_reference_apply_mutation(
    entity: FfiEntity,
    source_owner_kind: u8,
    source_owner_type_id: u64,
    source_table_owner_id: u64,
    source_reference_id: u64,
    patches_ptr: *const FfiScriptReferenceMutationPatch,
    patch_count: i32,
    nodes_ptr: *const FfiScriptReferenceAdoptNode,
    node_count: i32,
    fields_ptr: *const FfiScriptReferenceAdoptField,
    field_count: i32,
    external_table_owner_id: u64,
    out_adopted: *mut FfiScriptReferenceAdopted,
    adopted_capacity: i32,
    out_adopted_count: *mut i32,
    out_token: *mut FfiScriptReferenceMutationToken,
) -> StatusCode {
    guarded(|| {
        if out_adopted_count.is_null() || out_token.is_null() {
            return finish(Err(fail(
                StatusCode::InvalidArgument,
                "mutation output count and token pointers must be non-null",
            )));
        }
        unsafe {
            out_adopted_count.write(0);
            out_token.write(empty_mutation_token());
        }
        let result = (|| {
            if node_count < 0 {
                return Err(fail(
                    StatusCode::InvalidArgument,
                    "mutation node count cannot be negative",
                ));
            }
            unsafe { out_adopted_count.write(node_count) };
            if (node_count == 0 && (!out_adopted.is_null() || adopted_capacity != 0))
                || (node_count > 0 && (out_adopted.is_null() || adopted_capacity < node_count))
            {
                return Err(fail(
                    StatusCode::InvalidArgument,
                    format!(
                        "mutation adopted output capacity {adopted_capacity} does not match required count {node_count}"
                    ),
                ));
            }
            if adopted_capacity < 0 {
                return Err(fail(
                    StatusCode::InvalidArgument,
                    "mutation adopted output capacity cannot be negative",
                ));
            }
            if adopted_capacity > 0 {
                unsafe {
                    for index in 0..adopted_capacity as usize {
                        out_adopted.add(index).write(empty_adopted());
                    }
                }
            }
            if source_owner_type_id == 0 {
                return Err(fail(
                    StatusCode::ReferenceTypeMismatch,
                    "mutation source owner type ID is zero",
                ));
            }
            let owner_kind = parse_owner_kind(source_owner_kind)?;
            let source_reference_id = parse_reference_id(source_reference_id, true)?;
            match owner_kind {
                SerializedTypeOwnerKind::Script
                    if source_table_owner_id != 0 || !source_reference_id.is_null() =>
                {
                    return Err(fail(
                        StatusCode::ReferenceOwnerMismatch,
                        "script mutation sources require table owner ID 0 and source RID 0",
                    ));
                }
                SerializedTypeOwnerKind::Reference
                    if source_table_owner_id == 0 || source_reference_id.is_null() =>
                {
                    return Err(fail(
                        StatusCode::ReferenceOwnerMismatch,
                        "reference mutation sources require nonzero table owner and source RID values",
                    ));
                }
                _ => {}
            }
            let source = mutation_source(owner_kind, source_owner_type_id, source_reference_id);
            let patches = unsafe { parse_mutation_patches(patches_ptr, patch_count)? };
            let nodes =
                unsafe { parse_detached_nodes(nodes_ptr, node_count, fields_ptr, field_count)? };
            let external_owner = if external_table_owner_id == 0 {
                None
            } else {
                Some(ReferenceOwnerId::new(external_table_owner_id).map_err(map_table_error)?)
            };
            let (mutation, mutation_flags) = write_world(|world| {
                let entity = Entity::from(entity);
                if !world.is_alive(entity) {
                    return Err(fail(StatusCode::EntityDead, "entity is not alive"));
                }
                match owner_kind {
                    SerializedTypeOwnerKind::Script => {
                        validate_script_source_attached(world, entity, source_owner_type_id)?;
                        let (blob_component_id, canonical_type_id, current) =
                            script_payload_snapshot(world, entity, source_owner_type_id)?;
                        if world
                            .get_component::<ScriptReferenceTable>(entity)
                            .is_some()
                        {
                            let mutation = {
                                let table = require_table_mut(world, entity)?;
                                table
                                    .apply_mutation(
                                        source,
                                        Some(&current),
                                        &patches,
                                        &nodes,
                                        external_owner,
                                    )
                                    .map_err(map_table_error)?
                            };
                            write_script_payload(
                                world,
                                entity,
                                blob_component_id,
                                canonical_type_id,
                                &current,
                                mutation.payload(),
                            )?;
                            Ok((mutation, 0))
                        } else {
                            if external_owner.is_some() {
                                return Err(fail(
                                    StatusCode::ReferenceOwnerMismatch,
                                    "a new script reference table cannot target external RIDs",
                                ));
                            }
                            let schema = world
                                .get_resource::<FieldMapResource>()
                                .ok_or_else(|| {
                                    fail(StatusCode::InternalError, "field map is not installed")
                                })?
                                .reference_schema();
                            let mut table = ScriptReferenceTable::new(schema);
                            table.bind_entity(entity).map_err(map_table_error)?;
                            let mutation = table
                                .apply_mutation(source, Some(&current), &patches, &nodes, None)
                                .map_err(map_table_error)?;
                            write_script_payload(
                                world,
                                entity,
                                blob_component_id,
                                canonical_type_id,
                                &current,
                                mutation.payload(),
                            )?;
                            let flags = if nodes.is_empty() {
                                MUTATION_FLAG_NO_TABLE
                            } else {
                                world.add_component(entity, table);
                                MUTATION_FLAG_CREATED_TABLE
                            };
                            Ok((mutation, flags))
                        }
                    }
                    SerializedTypeOwnerKind::Reference => {
                        let table = require_table_mut(world, entity)?;
                        validate_reference_source(
                            table,
                            source_owner_type_id,
                            source_table_owner_id,
                            source_reference_id,
                        )?;
                        let mutation = table
                            .apply_mutation(source, None, &patches, &nodes, external_owner)
                            .map_err(map_table_error)?;
                        Ok((mutation, 0))
                    }
                }
            })
            .ok_or_else(|| fail(StatusCode::InternalError, "no world pointer set"))??;
            if mutation.adopted().len() != node_count as usize {
                return Err(fail(
                    StatusCode::InternalError,
                    "native mutation adopted count differs from its input node count",
                ));
            }
            let table_owner_id = mutation.rollback().owner().get();
            for (index, adopted) in mutation.adopted().iter().enumerate() {
                unsafe {
                    out_adopted
                        .add(index)
                        .write(adopted_to_ffi(table_owner_id, adopted));
                }
            }
            let first_reference_id = mutation
                .adopted()
                .first()
                .map_or(0, |adopted| adopted.id().get());
            let pre = mutation.rollback().pre_payload_fingerprint();
            let post = mutation.rollback().post_payload_fingerprint();
            unsafe {
                out_token.write(FfiScriptReferenceMutationToken {
                    table_owner_id,
                    post_revision: mutation.rollback().revision(),
                    source_owner_type_id,
                    source_reference_id: source_reference_id.get(),
                    pre_payload_fingerprint_low: pre.low(),
                    pre_payload_fingerprint_high: pre.high(),
                    post_payload_fingerprint_low: post.low(),
                    post_payload_fingerprint_high: post.high(),
                    first_reference_id,
                    node_count: node_count as u32,
                    source_owner_kind: u32::from(source_owner_kind),
                    flags: mutation_flags,
                    reserved: 0,
                });
            }
            Ok(())
        })();
        finish(result)
    })
}

#[no_mangle]
pub unsafe extern "C" fn acacia_script_reference_rollback_mutation(
    entity: FfiEntity,
    source_owner_kind: u8,
    source_owner_type_id: u64,
    source_table_owner_id: u64,
    source_reference_id: u64,
    patches_ptr: *const FfiScriptReferenceMutationPatch,
    patch_count: i32,
    token: *const FfiScriptReferenceMutationToken,
    out_collected: *mut FfiScriptReferenceCollected,
    collected_capacity: i32,
    out_collected_count: *mut i32,
) -> StatusCode {
    guarded(|| {
        if out_collected_count.is_null() {
            return finish(Err(fail(
                StatusCode::InvalidArgument,
                "mutation rollback output count pointer is null",
            )));
        }
        unsafe { out_collected_count.write(0) };
        let result = (|| {
            if token.is_null() {
                return Err(fail(
                    StatusCode::InvalidArgument,
                    "mutation rollback token pointer is null",
                ));
            }
            let token = unsafe { *token };
            if token.table_owner_id == 0
                || token.post_revision == 0
                || token.source_owner_type_id == 0
                || token.source_owner_kind > u32::from(OWNER_KIND_REFERENCE)
                || token.flags & !(MUTATION_FLAG_CREATED_TABLE | MUTATION_FLAG_NO_TABLE) != 0
                || token.flags == (MUTATION_FLAG_CREATED_TABLE | MUTATION_FLAG_NO_TABLE)
                || token.reserved != 0
                || (token.node_count == 0 && token.first_reference_id != 0)
                || (token.node_count > 0 && token.first_reference_id == 0)
                || (token.flags & MUTATION_FLAG_CREATED_TABLE != 0
                    && (token.source_owner_kind != u32::from(OWNER_KIND_SCRIPT)
                        || token.source_reference_id != 0
                        || token.node_count == 0))
                || (token.flags & MUTATION_FLAG_NO_TABLE != 0
                    && (token.source_owner_kind != u32::from(OWNER_KIND_SCRIPT)
                        || token.source_reference_id != 0
                        || token.node_count != 0))
            {
                return Err(fail(
                    StatusCode::InvalidArgument,
                    "mutation rollback token is malformed",
                ));
            }
            if token.source_owner_kind != u32::from(source_owner_kind)
                || token.source_owner_type_id != source_owner_type_id
                || token.source_reference_id != source_reference_id
            {
                return Err(fail(
                    StatusCode::InvalidArgument,
                    "mutation rollback source identity does not match its token",
                ));
            }
            let owner_kind = parse_owner_kind(source_owner_kind)?;
            let source_reference_id = parse_reference_id(source_reference_id, true)?;
            match owner_kind {
                SerializedTypeOwnerKind::Script
                    if source_table_owner_id != 0 || !source_reference_id.is_null() =>
                {
                    return Err(fail(
                        StatusCode::ReferenceOwnerMismatch,
                        "script mutation rollback requires table owner ID 0 and source RID 0",
                    ));
                }
                SerializedTypeOwnerKind::Reference
                    if source_table_owner_id != token.table_owner_id
                        || source_reference_id.is_null()
                        || token.flags != 0 =>
                {
                    return Err(fail(
                        StatusCode::ReferenceOwnerMismatch,
                        "reference mutation rollback source does not match its token",
                    ));
                }
                _ => {}
            }
            let last_reference_id = if token.node_count == 0 {
                None
            } else {
                Some(
                    token
                        .first_reference_id
                        .checked_add(u64::from(token.node_count) - 1)
                        .filter(|last| *last <= acacia_scripting_core::MAX_REFERENCE_ID)
                        .ok_or_else(|| {
                            fail(
                                StatusCode::InvalidArgument,
                                "mutation rollback RID range is malformed",
                            )
                        })?,
                )
            };
            let required = i32::try_from(token.node_count).map_err(|_| {
                fail(
                    StatusCode::InvalidArgument,
                    "mutation rollback node count is not addressable",
                )
            })?;
            unsafe { out_collected_count.write(required) };
            let patches = unsafe { parse_mutation_patches(patches_ptr, patch_count)? };
            let query_only = out_collected.is_null() && collected_capacity == 0;
            if query_only {
                return Ok(());
            }
            if collected_capacity < required
                || (required > 0 && out_collected.is_null())
                || collected_capacity < 0
            {
                return Err(fail(
                    StatusCode::InvalidArgument,
                    format!(
                        "mutation rollback output capacity {collected_capacity} is smaller than required count {required}"
                    ),
                ));
            }
            if collected_capacity > 0 {
                unsafe {
                    for index in 0..collected_capacity as usize {
                        out_collected.add(index).write(empty_collected());
                    }
                }
            }
            let source = mutation_source(owner_kind, source_owner_type_id, source_reference_id);
            let (collected, remove_created_table) = write_world(|world| {
                let entity = Entity::from(entity);
                if !world.is_alive(entity) {
                    return Err(fail(StatusCode::EntityDead, "entity is not alive"));
                }
                if owner_kind == SerializedTypeOwnerKind::Script {
                    validate_script_source_attached(world, entity, source_owner_type_id)?;
                }
                let script_snapshot = if owner_kind == SerializedTypeOwnerKind::Script {
                    Some(script_payload_snapshot(
                        world,
                        entity,
                        source_owner_type_id,
                    )?)
                } else {
                    None
                };
                if token.flags & MUTATION_FLAG_NO_TABLE != 0 {
                    if world
                        .get_component::<ScriptReferenceTable>(entity)
                        .is_some()
                    {
                        return Err(fail(
                            StatusCode::ReferenceOwnerMismatch,
                            "no-table mutation rollback found an attached reference table",
                        ));
                    }
                    let (blob_component_id, canonical_type_id, previous) =
                        script_snapshot.as_ref().ok_or_else(|| {
                            fail(
                                StatusCode::InternalError,
                                "no-table mutation rollback has no script snapshot",
                            )
                        })?;
                    let schema = world
                        .get_resource::<FieldMapResource>()
                        .ok_or_else(|| {
                            fail(StatusCode::InternalError, "field map is not installed")
                        })?
                        .reference_schema();
                    let owner =
                        ReferenceOwnerId::new(token.table_owner_id).map_err(map_table_error)?;
                    let mut guard = ScriptReferenceTable::recreate_empty_mutation_guard(
                        schema,
                        owner,
                        entity,
                        token.post_revision,
                    )
                    .map_err(map_table_error)?;
                    let rollback = ReferenceMutationRollback::new(
                        owner,
                        token.post_revision,
                        source,
                        ReferencePayloadFingerprint::new(
                            token.pre_payload_fingerprint_low,
                            token.pre_payload_fingerprint_high,
                        ),
                        ReferencePayloadFingerprint::new(
                            token.post_payload_fingerprint_low,
                            token.post_payload_fingerprint_high,
                        ),
                        Vec::new(),
                    );
                    let (restored, collected) = guard
                        .rollback_mutation(source, Some(previous), &patches, &rollback)
                        .map_err(map_table_error)?;
                    write_script_payload(
                        world,
                        entity,
                        *blob_component_id,
                        *canonical_type_id,
                        previous,
                        &restored,
                    )?;
                    return Ok((collected, false));
                }
                let (collected, restored, remove_created_table) = {
                    let table = require_table_mut(world, entity)?;
                    if table.owner().get() != token.table_owner_id {
                        return Err(fail(
                            StatusCode::ReferenceOwnerMismatch,
                            "mutation rollback table owner does not match its token",
                        ));
                    }
                    if table.revision() != token.post_revision {
                        return Err(fail(
                            StatusCode::InvalidArgument,
                            "mutation rollback table revision is stale",
                        ));
                    }
                    if token.flags & MUTATION_FLAG_CREATED_TABLE != 0
                        && table.len() != token.node_count as usize
                    {
                        return Err(fail(
                            StatusCode::InvalidArgument,
                            "created mutation table contains references outside the adopted graph",
                        ));
                    }
                    if owner_kind == SerializedTypeOwnerKind::Reference {
                        validate_reference_source(
                            table,
                            source_owner_type_id,
                            source_table_owner_id,
                            source_reference_id,
                        )?;
                    }
                    let mut adopted = Vec::with_capacity(token.node_count as usize);
                    for index in 0..u64::from(token.node_count) {
                        let raw_id = token
                            .first_reference_id
                            .checked_add(index)
                            .filter(|raw| last_reference_id.is_some_and(|last| *raw <= last))
                            .ok_or_else(|| {
                                fail(
                                    StatusCode::InvalidArgument,
                                    "mutation rollback RID range overflows",
                                )
                            })?;
                        let id = parse_reference_id(raw_id, false)?;
                        let entry = table.get(id).ok_or_else(|| {
                            fail(
                                StatusCode::ReferenceNotFound,
                                format!("mutation rollback reference ID {raw_id} is missing"),
                            )
                        })?;
                        adopted.push(AdoptedReference::new(
                            index + 1,
                            id,
                            entry.concrete_type_id(),
                            entry.layout_id(),
                        ));
                    }
                    let rollback = ReferenceMutationRollback::new(
                        ReferenceOwnerId::new(token.table_owner_id).map_err(map_table_error)?,
                        token.post_revision,
                        source,
                        ReferencePayloadFingerprint::new(
                            token.pre_payload_fingerprint_low,
                            token.pre_payload_fingerprint_high,
                        ),
                        ReferencePayloadFingerprint::new(
                            token.post_payload_fingerprint_low,
                            token.post_payload_fingerprint_high,
                        ),
                        adopted,
                    );
                    let script_payload = script_snapshot.as_ref().map(|(_, _, payload)| payload);
                    let (restored, collected) = table
                        .rollback_mutation(source, script_payload, &patches, &rollback)
                        .map_err(map_table_error)?;
                    let remove = token.flags & MUTATION_FLAG_CREATED_TABLE != 0;
                    if remove && !table.is_empty() {
                        return Err(fail(
                            StatusCode::InternalError,
                            "created mutation table is not empty after rollback",
                        ));
                    }
                    (collected, restored, remove)
                };
                if let Some((blob_component_id, canonical_type_id, previous)) = script_snapshot {
                    write_script_payload(
                        world,
                        entity,
                        blob_component_id,
                        canonical_type_id,
                        &previous,
                        &restored,
                    )?;
                }
                if remove_created_table && !world.remove_component::<ScriptReferenceTable>(entity) {
                    return Err(fail(
                        StatusCode::InternalError,
                        "created mutation table disappeared before rollback removal",
                    ));
                }
                Ok((collected, remove_created_table))
            })
            .ok_or_else(|| fail(StatusCode::InternalError, "no world pointer set"))??;
            let _ = remove_created_table;
            for (index, entry) in collected.iter().enumerate() {
                unsafe {
                    out_collected
                        .add(index)
                        .write(collected_to_ffi(token.table_owner_id, entry));
                }
            }
            Ok(())
        })();
        finish(result)
    })
}

#[no_mangle]
pub unsafe extern "C" fn acacia_script_reference_collect(
    entity: FfiEntity,
    table_owner_id: u64,
    out_collected: *mut FfiScriptReferenceCollected,
    collected_capacity: i32,
    out_collected_count: *mut i32,
) -> StatusCode {
    guarded(|| {
        if out_collected_count.is_null() {
            return finish(Err(fail(
                StatusCode::InvalidArgument,
                "collection output count pointer is null",
            )));
        }
        unsafe { out_collected_count.write(0) };
        let result = (|| {
            let query_only = out_collected.is_null() && collected_capacity == 0;
            if collected_capacity < 0
                || (!query_only && out_collected.is_null())
                || (collected_capacity == 0 && !out_collected.is_null())
            {
                return Err(fail(
                    StatusCode::InvalidArgument,
                    "collection output buffer must use either (null, 0) or a non-null pointer with positive capacity",
                ));
            }
            if collected_capacity > 0 {
                unsafe {
                    for index in 0..collected_capacity as usize {
                        out_collected.add(index).write(empty_collected());
                    }
                }
            }
            if table_owner_id == 0 {
                return Err(fail(
                    StatusCode::ReferenceOwnerMismatch,
                    "collection table owner ID is zero",
                ));
            }
            let collected = write_world(|world| {
                let entity = Entity::from(entity);
                if !world.is_alive(entity) {
                    return Err(fail(StatusCode::EntityDead, "entity is not alive"));
                }
                let table = world
                    .get_component::<ScriptReferenceTable>(entity)
                    .ok_or_else(|| {
                        fail(
                            StatusCode::ReferenceNotFound,
                            "entity has no script reference table",
                        )
                    })?;
                if table.owner().get() != table_owner_id {
                    return Err(fail(
                        StatusCode::ReferenceOwnerMismatch,
                        "collection table owner does not match the entity table",
                    ));
                }
                if world
                    .get_component::<PendingScriptFields>(entity)
                    .is_some_and(|pending| !pending.is_empty())
                {
                    return Ok(Vec::new());
                }
                let roots = collect_script_roots(world, entity, table)?;
                let mark = table.mark(&roots).map_err(map_table_error)?;
                let required = table
                    .iter()
                    .filter(|(id, _)| !mark.is_reachable(*id))
                    .count();
                let required_i32 = i32::try_from(required).map_err(|_| {
                    fail(
                        StatusCode::InternalError,
                        "collectable reference count exceeds the C ABI range",
                    )
                })?;
                unsafe { out_collected_count.write(required_i32) };
                if query_only {
                    return Ok(Vec::new());
                }
                if collected_capacity < required_i32 {
                    return Err(fail(
                        StatusCode::InvalidArgument,
                        format!(
                            "collection output capacity {collected_capacity} is smaller than required count {required_i32}"
                        ),
                    ));
                }
                let table = world
                    .get_component_mut::<ScriptReferenceTable>(entity)
                    .expect("reference table was validated before collection commit");
                table.mark_and_sweep(&roots).map_err(map_table_error)
            })
            .ok_or_else(|| fail(StatusCode::InternalError, "no world pointer set"))??;
            if !query_only {
                for (index, entry) in collected.iter().enumerate() {
                    unsafe {
                        out_collected
                            .add(index)
                            .write(collected_to_ffi(table_owner_id, entry));
                    }
                }
            }
            Ok(())
        })();
        finish(result)
    })
}

#[cfg(test)]
mod tests;
