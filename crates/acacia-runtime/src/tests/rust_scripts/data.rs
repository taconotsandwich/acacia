//! Boot wiring for a plugin whose Rust manifest contains data types only.

use acacia_app::App;
use acacia_script_rs::{
    DataRecord, DeserializeStatus, ScriptManifest, ScriptTypeId, SCRIPT_ABI_REVISION,
};

use crate::rust_scripts::{wiring, NativeScriptHost};

const DATA_ONLY_NAME: &str = "data_only_plugin::Settings";

unsafe extern "C" fn data_only_construct(dst: *mut core::ffi::c_void) {
    dst.cast::<u32>().write(7);
}

unsafe extern "C" fn data_only_drop(_: *mut core::ffi::c_void) {}

unsafe extern "C" fn data_only_deserialize(
    _: *mut core::ffi::c_void,
    _: *const u8,
    _: usize,
) -> DeserializeStatus {
    DeserializeStatus::OK
}

static DATA_ONLY_RECORDS: [DataRecord; 1] = [DataRecord {
    name_ptr: DATA_ONLY_NAME.as_ptr(),
    name_len: DATA_ONLY_NAME.len(),
    size: std::mem::size_of::<u32>(),
    align: std::mem::align_of::<u32>(),
    construct: data_only_construct,
    drop_in_place: data_only_drop,
    deserialize: data_only_deserialize,
    fields: std::ptr::null(),
    field_count: 0,
    field_defaults: std::ptr::null(),
    field_defaults_len: 0,
}];

static DATA_ONLY_MANIFEST: ScriptManifest = ScriptManifest {
    abi_revision: SCRIPT_ABI_REVISION,
    record_count: 0,
    records: std::ptr::null(),
    data_record_count: DATA_ONLY_RECORDS.len(),
    data_records: DATA_ONLY_RECORDS.as_ptr(),
};

unsafe extern "C-unwind" fn data_only_manifest() -> *const ScriptManifest {
    &DATA_ONLY_MANIFEST
}

#[test]
fn data_only_plugin_installs_data_registry_without_script_scheduling() {
    let mut app = App::new();
    wiring::wire_manifest_getters(
        &mut app,
        &[("data_only_plugin".to_owned(), data_only_manifest)],
    )
    .expect("a data-only plugin manifest should wire");

    let data = NativeScriptHost::data_registry(&app)
        .expect("data-only wiring must install the data registry");
    assert_eq!(data.len(), 1);
    assert!(data.contains(ScriptTypeId::from_name(DATA_ONLY_NAME)));
    assert!(NativeScriptHost::registry(&app).is_none());
    assert!(!app.schedule.remove_node(
        acacia_script_rs::NATIVE_SCRIPT_UPDATE_PHASE,
        acacia_script_rs::native_script_update_key()
    ));
    assert!(!app.schedule.remove_node(
        acacia_script_rs::NATIVE_SCRIPT_FIXED_UPDATE_PHASE,
        acacia_script_rs::native_script_fixed_update_key()
    ));
    assert!(!app.schedule.remove_node(
        acacia_script_rs::NATIVE_SCRIPT_LATE_UPDATE_PHASE,
        acacia_script_rs::native_script_late_update_key()
    ));
}
