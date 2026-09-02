//! Registry tests: a manifest is built in-test with hand-written thunks over a
//! real test struct, then round-tripped through the registry. Validation
//! failures (mask/thunk mismatch both directions, invalid name, duplicates,
//! foreign collisions, ABI mismatch, malformed pointers) are all exercised.

use core::mem::{align_of, size_of, MaybeUninit};
use core::sync::atomic::{AtomicUsize, Ordering};

#[cfg(not(feature = "std"))]
use crate::test_prelude::*;
use alloc::{format, vec};
use core::ffi::c_void;

use acacia_ecs::{ComponentTypeId, Entity, World};
use acacia_scripting_core::{encode_fields, AuthoredValue, CallbackMask, ScriptTypeId};

use super::*;
use crate::abi::{
    AccessList, AccessName, CallbackStatus, DeserializeStatus, FieldKind, FieldMeta, LayoutClaim,
    ScriptManifest, ScriptRecord, CLAIM_AXIS_RESOURCE_READ, FIELD_FLAG_LIST, SCRIPT_ABI_REVISION,
};
use crate::access::AccessAxis;
use crate::callbacks::Update;
use crate::ctx::{ScriptCtx, ScriptSeams};
use crate::identity::ScriptNameError;
use crate::mask::Callback;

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

unsafe extern "C" fn mover_construct(dst: *mut c_void) {
    dst.cast::<Mover>().write(Mover::default());
}

unsafe extern "C" fn mover_drop(inst: *mut c_void) {
    core::ptr::drop_in_place(inst.cast::<Mover>());
}

unsafe extern "C" fn mover_clone(src: *const c_void, dst: *mut c_void) {
    dst.cast::<Mover>().write((*src.cast::<Mover>()).clone());
}

unsafe extern "C" fn mover_deserialize(
    _inst: *mut c_void,
    _payload: *const u8,
    _payload_len: usize,
) -> DeserializeStatus {
    DeserializeStatus::OK
}

unsafe extern "C" fn mover_update(inst: *mut c_void, ctx: *mut ScriptCtx) -> CallbackStatus {
    (*inst.cast::<Mover>()).update(&mut *ctx);
    CallbackStatus::OK
}

/// A default record with *no* callbacks; callers set mask/slots as needed.
fn bare_record(name: &'static str) -> ScriptRecord {
    ScriptRecord {
        name_ptr: name.as_ptr(),
        name_len: name.len(),
        callback_mask: CallbackMask::NONE.0,
        execution_order: 0,
        size: size_of::<Mover>(),
        align: align_of::<Mover>(),
        construct: mover_construct,
        drop_in_place: mover_drop,
        clone: mover_clone,
        deserialize: mover_deserialize,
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
        component_reads: AccessList::EMPTY,
        component_writes: AccessList::EMPTY,
        resource_reads: AccessList::EMPTY,
        resource_writes: AccessList::EMPTY,
        event_reads: AccessList::EMPTY,
        fields: core::ptr::null(),
        field_count: 0,
        field_defaults: core::ptr::null(),
        field_defaults_len: 0,
        layout_claims: core::ptr::null(),
        layout_claim_count: 0,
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

fn manifest(records: &[ScriptRecord]) -> ScriptManifest {
    ScriptManifest {
        abi_revision: SCRIPT_ABI_REVISION,
        record_count: records.len(),
        records: records.as_ptr(),
        data_record_count: 0,
        data_records: core::ptr::null(),
    }
}

// ---- Round-trip ------------------------------------------------------------

include!("registration.rs");
include!("thunks.rs");
include!("fields.rs");

mod asset_types;
mod data_registration;
// The linked-slice registration path exists only where the record slices are
// compiled, so its equivalence suite rides the same feature.
#[cfg(feature = "plugin")]
mod linked_registration;
