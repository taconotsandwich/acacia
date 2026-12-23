//! Registry tests: records are built in-test with hand-written thunks over a
//! real test struct, then round-tripped through the registry. Validation
//! failures (mask/thunk mismatch both directions, invalid name, duplicates,
//! foreign collisions) are all exercised.

use core::mem::{align_of, size_of};
use core::sync::atomic::{AtomicUsize, Ordering};

#[cfg(not(feature = "std"))]
use crate::test_prelude::*;
use alloc::{format, vec};

use acacia_binary::Value;
use acacia_ecs::{ComponentTypeId, Entity, World, WorldAccess};
use acacia_script_manifest::{FieldContainer, FieldKind};
use acacia_scripting_core::{CallbackMask, ScriptTypeId};

use super::*;
use crate::access::AccessAxis;
use crate::callbacks::Update;
use crate::ctx::{ScriptCtx, ScriptSeams};
use crate::identity::ScriptNameError;
use crate::mask::Callback;
use crate::registry::records::{
    AccessList, AccessName, CLAIM_AXIS_RESOURCE_READ, CallbackStatus, DeserializeStatus, FieldAttribute, FieldMeta,
    InspectorArgument, InspectorValue, LayoutClaim, ScriptRecord,
};

// ---- A real test script and its hand-written ABI thunks --------------------

#[derive(Default, Clone)]
struct Mover {
    ticks: u32,
}

impl Update for Mover {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        self.ticks += 1;
    }
}

fn mover_update(inst: &mut dyn core::any::Any, ctx: &mut ScriptCtx) -> CallbackStatus {
    crate::export::update_thunk::<Mover>(inst, ctx)
}

/// A default record with *no* callbacks; callers set mask/slots as needed.
fn bare_record(name: &'static str) -> ScriptRecord {
    ScriptRecord {
        name,
        callback_mask: CallbackMask::NONE.0,
        execution_order: 0,
        size: size_of::<Mover>(),
        align: align_of::<Mover>(),
        construct: crate::export::construct_thunk::<Mover>,
        behavior: None,
        register_column: crate::export::register_column::<Mover>,
        deserialize: crate::export::deserialize_thunk::<Mover>,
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
        component_reads: &[],
        component_writes: &[],
        resource_reads: &[],
        resource_writes: &[],
        event_reads: &[],
        fields: &[],
        field_access: None,
        field_defaults: &[],
        layout_claims: &[],
        presentation: crate::registry::records::ScriptPresentation::NONE,
        requires: &[],
        former_names: &[],
    }
}

/// An update-only Mover record for `name`.
fn mover_record(name: &'static str) -> ScriptRecord {
    ScriptRecord {
        callback_mask: CallbackMask::CB_UPDATE,
        update: Some(mover_update),
        ..bare_record(name)
    }
}

// ---- Round-trip ------------------------------------------------------------

include!("registration.rs");
include!("thunks.rs");
include!("fields.rs");
include!("former_script_names.rs");
include!("nested_fields.rs");

mod asset_types;
mod data_registration;
// The linked-slice registration path exists only where the record slices are
// compiled, so its equivalence suite rides the same feature.
#[cfg(feature = "plugin")]
mod linked_registration;
