use alloc::vec::Vec;
use core::ffi::c_void;
use core::mem::{align_of, size_of};

use acacia_binary::Table;
use acacia_script_rs::{
    AccessList, CallbackStatus, DeserializeStatus, ScriptCtx, ScriptManifest, ScriptRecord,
    SCRIPT_ABI_REVISION,
};
use acacia_scripting_core::CallbackMask;

pub(super) use crate::test_fixtures::{content_image, runtime_manifest};
use crate::test_fixtures::{
    empty_content_image, node_bytes as fixture_node_bytes, scripted_content_image,
};
use crate::{native_script_registry, Host};

pub(super) const SCRIPT_NAME: &str = "boot_fixture::Counter";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct CounterScript {
    pub ticks: u32,
    pub last_delta: f32,
    pub elapsed: f64,
}

unsafe extern "C" fn counter_construct(dst: *mut c_void) {
    // SAFETY: the host supplies aligned CounterScript storage for this record.
    unsafe { dst.cast::<CounterScript>().write(CounterScript::default()) };
}

unsafe extern "C" fn counter_drop(instance: *mut c_void) {
    // SAFETY: the host calls this only for a live CounterScript instance.
    unsafe { core::ptr::drop_in_place(instance.cast::<CounterScript>()) };
}

unsafe extern "C" fn counter_clone(src: *const c_void, dst: *mut c_void) {
    // SAFETY: both pointers refer to CounterScript storage described by the record.
    unsafe {
        dst.cast::<CounterScript>()
            .write(*src.cast::<CounterScript>())
    };
}

unsafe extern "C" fn counter_deserialize(
    _: *mut c_void,
    _: *const u8,
    _: usize,
) -> DeserializeStatus {
    DeserializeStatus::OK
}

unsafe extern "C" fn counter_update(instance: *mut c_void, ctx: *mut ScriptCtx) -> CallbackStatus {
    // SAFETY: the runner passes the record's live instance and callback context.
    let script = unsafe { &mut *instance.cast::<CounterScript>() };
    // SAFETY: the runner keeps the callback context live for this thunk call.
    let ctx = unsafe { &mut *ctx };
    script.ticks += 1;
    script.last_delta = ctx.delta_time();
    script.elapsed = ctx.elapsed();
    CallbackStatus::OK
}

static SCRIPT_RECORDS: [ScriptRecord; 1] = [ScriptRecord {
    name_ptr: SCRIPT_NAME.as_ptr(),
    name_len: SCRIPT_NAME.len(),
    callback_mask: CallbackMask::CB_UPDATE,
    execution_order: 0,
    size: size_of::<CounterScript>(),
    align: align_of::<CounterScript>(),
    construct: counter_construct,
    drop_in_place: counter_drop,
    clone: counter_clone,
    deserialize: counter_deserialize,
    awake: None,
    on_enable: None,
    start: None,
    update: Some(counter_update),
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
}];

pub(super) static SCRIPT_MANIFEST: ScriptManifest = ScriptManifest {
    abi_revision: SCRIPT_ABI_REVISION,
    record_count: SCRIPT_RECORDS.len(),
    records: SCRIPT_RECORDS.as_ptr(),
    data_record_count: 0,
    data_records: core::ptr::null(),
};

pub(super) static BAD_ABI_MANIFEST: ScriptManifest = ScriptManifest {
    abi_revision: SCRIPT_ABI_REVISION.wrapping_add(1),
    record_count: 0,
    records: core::ptr::null(),
    data_record_count: 0,
    data_records: core::ptr::null(),
};

pub(super) fn node_bytes(script_name: Option<&str>) -> Vec<u8> {
    fixture_node_bytes(script_name.map(|name| (name, Table::new())))
}

pub(super) fn scripted_image() -> Vec<u8> {
    scripted_content_image(SCRIPT_NAME, Table::new())
}

pub(super) fn empty_image() -> Vec<u8> {
    empty_content_image()
}

pub(super) fn counter(host: &Host) -> CounterScript {
    let registry = native_script_registry(host.app()).expect("script registry should be installed");
    let entry = registry
        .iter()
        .find(|entry| entry.name().as_str() == SCRIPT_NAME)
        .expect("counter script should be registered");
    let component = entry
        .component_type_id()
        .expect("counter column should be registered");
    let loaded = host
        .app()
        .world
        .resource::<acacia_node::LoadedNodeRegistry>();
    let entity = loaded
        .loaded_nodes()
        .values()
        .next()
        .expect("startup node should be loaded")
        .root_entities[0];
    let ptr = host
        .app()
        .world
        .get_component_ptr_by_id(entity, component)
        .expect("counter should be attached");
    // SAFETY: the component id comes from the CounterScript manifest record.
    unsafe { *ptr.cast::<CounterScript>() }
}
