//! The manifest registration entry points: one script record in, one validated
//! host-side entry out.

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;

use acacia_scripting_core::CallbackMask;

use crate::identity::{ScriptName, is_rust_ident};
use crate::mask::Callback;
use crate::registry::records::{AccessList, CallbackThunk, ScriptRecord};
use crate::registry::{RegistryError, ScriptTypeEntry};

use super::records::{decode_record_fields, read_layout_claims};

/// Canonical array index for a callback, matching [`Callback::ALL`] order.
pub(in crate::registry) const fn callback_index(cb: Callback) -> usize {
    match cb {
        Callback::Awake => 0,
        Callback::OnEnable => 1,
        Callback::Start => 2,
        Callback::Update => 3,
        Callback::FixedUpdate => 4,
        Callback::LateUpdate => 5,
        Callback::OnDisable => 6,
        Callback::OnDestroy => 7,
        Callback::OnApplicationQuit => 8,
        Callback::OnApplicationFocusGained => 9,
        Callback::OnApplicationFocusLost => 10,
        Callback::OnApplicationSuspended => 11,
        Callback::OnApplicationResumed => 12,
        Callback::OnLowMemory => 13,
    }
}

/// The record's thunk slot for `cb`.
fn record_slot(record: &ScriptRecord, cb: Callback) -> Option<CallbackThunk> {
    match cb {
        Callback::Awake => record.awake,
        Callback::OnEnable => record.on_enable,
        Callback::Start => record.start,
        Callback::Update => record.update,
        Callback::FixedUpdate => record.fixed_update,
        Callback::LateUpdate => record.late_update,
        Callback::OnDisable => record.on_disable,
        Callback::OnDestroy => record.on_destroy,
        Callback::OnApplicationQuit => record.on_application_quit,
        Callback::OnApplicationFocusGained => record.on_application_focus_gained,
        Callback::OnApplicationFocusLost => record.on_application_focus_lost,
        Callback::OnApplicationSuspended => record.on_application_suspended,
        Callback::OnApplicationResumed => record.on_application_resumed,
        Callback::OnLowMemory => record.on_low_memory,
    }
}

/// Validate one record and build its safe host-side entry.
pub(in crate::registry) fn build_entry(record: &ScriptRecord) -> Result<ScriptTypeEntry, RegistryError> {
    let name = ScriptName::parse_rust(record.name).map_err(|source| RegistryError::InvalidName {
        raw: record.name.to_owned(),
        source,
    })?;

    // Mask must agree with every thunk slot, both directions. The record
    // builder derives the mask from the slots, so this only ever catches a
    // hand-written record - which is exactly who it is for.
    let mask = CallbackMask(record.callback_mask);
    let mut callbacks: [Option<CallbackThunk>; 14] = [None; 14];
    for cb in Callback::ALL {
        let mask_declares = mask.has(cb.mask_bit());
        let slot = record_slot(record, cb);
        let thunk_present = slot.is_some();
        if mask_declares != thunk_present {
            return Err(RegistryError::MaskThunkMismatch {
                script: name.as_str().to_owned(),
                callback: cb,
                mask_declares,
                thunk_present,
            });
        }
        callbacks[callback_index(cb)] = slot;
    }

    let component_reads = own_access_list(record.component_reads);
    let component_writes = own_access_list(record.component_writes);
    let resource_reads = own_access_list(record.resource_reads);
    let resource_writes = own_access_list(record.resource_writes);
    let event_reads = own_access_list(record.event_reads);

    let fields = decode_record_fields(record.fields, record.field_defaults, "script", name.as_str())?;

    if fields.iter().any(|field| field.replication.replicated) && record.field_access.is_none() {
        return Err(RegistryError::MalformedManifest {
            reason: alloc::format!(
                "script `{}` declares replicated fields without generated field access",
                name.as_str()
            ),
        });
    }

    let layout_claims = read_layout_claims(
        record,
        name.as_str(),
        [
            &component_reads,
            &component_writes,
            &resource_reads,
            &resource_writes,
            &event_reads,
        ],
    )?;

    // A required name is a script's `<crate>::<Type>` or an engine
    // component's identifier; the attach keys a component by it.
    let requires = record
        .requires
        .iter()
        .map(|required| required().to_owned())
        .collect::<Vec<String>>();
    if let Some(required) = requires.iter().find(|required| ScriptName::parse(required).is_err()) {
        return Err(RegistryError::MalformedManifest {
            reason: alloc::format!(
                "script `{}` requires `{required}`, which is neither a script nor a component name",
                name.as_str()
            ),
        });
    }

    let former_names = read_former_names(record, &name)?;

    let type_id = name.type_id();
    let mut method_ids = alloc::collections::BTreeSet::new();
    if record.network_type_id == 0
        || record.rpc_methods.len() > 4096
        || record.rpc_methods.is_empty() != record.invoke_rpc.is_none()
        || record
            .rpc_methods
            .iter()
            .any(|method| !method.is_valid() || method.script_type != type_id.value() || !method_ids.insert(method.id))
    {
        return Err(RegistryError::MalformedManifest {
            reason: alloc::format!(
                "script '{}' has invalid RPC metadata or no dispatch thunk",
                name.as_str()
            ),
        });
    }
    let methods = record_methods(record, name.as_str())?;
    Ok(ScriptTypeEntry {
        name,
        type_id,
        callback_mask: mask,
        execution_order: record.execution_order,
        size: record.size,
        align: record.align,
        construct: record.construct,
        behavior: record.behavior,
        register_column: record.register_column,
        deserialize: record.deserialize,
        callbacks,
        network_type_id: record.network_type_id,
        rpc_methods: record.rpc_methods.to_vec(),
        invoke_rpc: record.invoke_rpc,
        methods,
        invoke_method: record.invoke_method,
        component_reads,
        component_writes,
        resource_reads,
        resource_writes,
        event_reads,
        fields,
        field_access: record.field_access,
        layout_claims,
        presentation: record.presentation,
        requires,
        former_names,
        component_type_id: None,
        resolved_access: None,
    })
}

/// Validate the record's method table: at most 4096 Rust identifiers in
/// strictly ascending order, with a dispatch thunk exactly when there are any.
fn record_methods(record: &ScriptRecord, script: &str) -> Result<Vec<String>, RegistryError> {
    let methods = record.methods;
    if methods.len() > 4096
        || methods.is_empty() != record.invoke_method.is_none()
        || methods.iter().any(|method| !is_rust_ident(method))
        || methods.windows(2).any(|pair| pair[0] >= pair[1])
    {
        return Err(RegistryError::MalformedManifest {
            reason: alloc::format!("script '{script}' has an invalid method table or no method dispatch thunk"),
        });
    }
    Ok(methods.iter().map(|method| (*method).to_owned()).collect())
}

/// The record's former names, each a `<crate>::<Type>` name listed once. The
/// script's own name is dropped, as the C# generator drops a class's own name.
fn read_former_names(record: &ScriptRecord, name: &ScriptName) -> Result<Vec<String>, RegistryError> {
    let mut former_names = Vec::with_capacity(record.former_names.len());
    for &former in record.former_names {
        let problem = if let Err(source) = ScriptName::parse_rust(former) {
            alloc::format!("gives the former name `{former}`, which is not a `<crate>::<Type>` name: {source}")
        } else if former_names.iter().any(|listed| listed == former) {
            alloc::format!("lists the former name `{former}` twice")
        } else {
            if former != name.as_str() {
                former_names.push(former.to_owned());
            }
            continue;
        };
        return Err(RegistryError::MalformedManifest {
            reason: alloc::format!("script `{}` {problem}", name.as_str()),
        });
    }
    Ok(former_names)
}

/// Own a declared-access list as the `Vec<String>` a [`ScriptTypeEntry`]
/// exposes.
fn own_access_list(list: AccessList) -> Vec<String> {
    list.iter().map(|name| (*name).to_owned()).collect()
}
