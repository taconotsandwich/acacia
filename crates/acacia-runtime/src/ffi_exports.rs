#[path = "ffi_exports/legacy.rs"]
mod legacy;

pub(super) fn retain_ffi_symbol(symbol: usize) {
    std::hint::black_box(symbol);
}

/// Retain the native FFI surface in host binaries that initialize managed
/// Acacia scripts in-process.
pub fn retain_managed_pinvoke_exports() {
    // Sentinel probed by the managed NativeLibraryResolver to confirm the
    // current process image carries the live FFI surface. Must stay in the
    // dynamic symbol table; see crates/acacia-scripting-core/src/host_marker.rs.
    #[cfg(not(target_arch = "wasm32"))]
    retain_ffi_symbol(acacia_scripting::acacia_ffi_main_program_marker as *const () as usize);

    // The bulk of the FFI surface is described by the acacia-bindgen API
    // descriptors; retention for it is generated into
    // bindings/output/ffi_retain.rs. Symbol-name based, so it can never drift
    // from the engine's Rust module tree the way this hand-list used to.
    super::retain_generated_ffi_exports();

    retain_script_blob_exports();
    retain_script_reference_exports();

    legacy::retain_legacy_ffi_exports();
}

fn retain_script_reference_exports() {
    extern "C" {
        fn acacia_script_reference_resolve();
        fn acacia_script_reference_try_install_gc_handle();
        fn acacia_script_reference_get_blob_ptr();
        fn acacia_script_reference_get_table_revision();
        fn acacia_script_reference_get_dynamic_field();
        fn acacia_script_reference_set_dynamic_field();
        fn acacia_script_reference_get_script_mutation_field();
        fn acacia_script_reference_apply_mutation();
        fn acacia_script_reference_rollback_mutation();
        fn acacia_script_reference_collect();
    }
    retain_ffi_symbol(acacia_script_reference_resolve as *const () as usize);
    retain_ffi_symbol(acacia_script_reference_try_install_gc_handle as *const () as usize);
    retain_ffi_symbol(acacia_script_reference_get_blob_ptr as *const () as usize);
    retain_ffi_symbol(acacia_script_reference_get_table_revision as *const () as usize);
    retain_ffi_symbol(acacia_script_reference_get_dynamic_field as *const () as usize);
    retain_ffi_symbol(acacia_script_reference_set_dynamic_field as *const () as usize);
    retain_ffi_symbol(acacia_script_reference_get_script_mutation_field as *const () as usize);
    retain_ffi_symbol(acacia_script_reference_apply_mutation as *const () as usize);
    retain_ffi_symbol(acacia_script_reference_rollback_mutation as *const () as usize);
    retain_ffi_symbol(acacia_script_reference_collect as *const () as usize);
}

/// Retain the script field-blob accessor, the structural-epoch probe, the
/// dynamic-field version probe, the engine-access fatal channel, and the
/// per-script overlay brackets used by the managed batched-dispatch loop.
///
/// These live in the unconditional `script` FFI module but are not yet described
/// by the bindgen API model, so the generated retention list does not cover them.
/// Retain them by symbol name here (the same extern-decl + address-take technique
/// the generated file uses), which needs neither the Rust module path nor a
/// feature gate. Never called; only their addresses are taken so the linker keeps
/// them in the dynamic symbol table for managed `acacia_ffi` resolution.
fn retain_script_blob_exports() {
    extern "C" {
        fn acacia_script_get_blob_ptr();
        fn acacia_world_structural_epoch();
        fn acacia_script_get_dynamic_field_version();
        fn acacia_script_commit_aggregate_root_fields();
        fn acacia_script_get_array_length();
        fn acacia_script_get_array_element();
        fn acacia_script_set_array_element();
        fn acacia_script_list_insert_element();
        fn acacia_script_list_remove_element();
        fn acacia_script_dictionary_get_count();
        fn acacia_script_dictionary_try_get();
        fn acacia_script_dictionary_upsert();
        fn acacia_script_dictionary_remove();
        fn acacia_script_dictionary_get_entry();
        fn acacia_script_dictionary_clear();
        fn acacia_script_hash_set_get_count();
        fn acacia_script_hash_set_contains();
        fn acacia_script_hash_set_add();
        fn acacia_script_hash_set_remove();
        fn acacia_script_hash_set_get_element();
        fn acacia_script_hash_set_clear();
        fn acacia_script_report_engine_access_fatal();
        fn acacia_script_overlay_begin();
        fn acacia_script_overlay_end();
        fn acacia_script_collect_handles();
    }
    retain_ffi_symbol(acacia_script_get_blob_ptr as *const () as usize);
    retain_ffi_symbol(acacia_world_structural_epoch as *const () as usize);
    // The managed string-field cache polls this stamp before re-materialising a
    // woven string; like the blob accessors it is not in the bindgen API model.
    retain_ffi_symbol(acacia_script_get_dynamic_field_version as *const () as usize);
    retain_ffi_symbol(acacia_script_commit_aggregate_root_fields as *const () as usize);
    // The woven single-dimension array element/length accessors, likewise outside
    // the bindgen API model, back `arr[i]` / `arr[i] = v` / `arr.Length`.
    retain_ffi_symbol(acacia_script_get_array_length as *const () as usize);
    retain_ffi_symbol(acacia_script_get_array_element as *const () as usize);
    retain_ffi_symbol(acacia_script_set_array_element as *const () as usize);
    // The woven `List<T>` structural primitives (grow/shrink), also outside the
    // bindgen API model, back `List<T>.Add` / `Insert` / `RemoveAt` / `Remove`.
    retain_ffi_symbol(acacia_script_list_insert_element as *const () as usize);
    retain_ffi_symbol(acacia_script_list_remove_element as *const () as usize);
    retain_ffi_symbol(acacia_script_dictionary_get_count as *const () as usize);
    retain_ffi_symbol(acacia_script_dictionary_try_get as *const () as usize);
    retain_ffi_symbol(acacia_script_dictionary_upsert as *const () as usize);
    retain_ffi_symbol(acacia_script_dictionary_remove as *const () as usize);
    retain_ffi_symbol(acacia_script_dictionary_get_entry as *const () as usize);
    retain_ffi_symbol(acacia_script_dictionary_clear as *const () as usize);
    retain_ffi_symbol(acacia_script_hash_set_get_count as *const () as usize);
    retain_ffi_symbol(acacia_script_hash_set_contains as *const () as usize);
    retain_ffi_symbol(acacia_script_hash_set_add as *const () as usize);
    retain_ffi_symbol(acacia_script_hash_set_remove as *const () as usize);
    retain_ffi_symbol(acacia_script_hash_set_get_element as *const () as usize);
    retain_ffi_symbol(acacia_script_hash_set_clear as *const () as usize);
    retain_ffi_symbol(acacia_script_report_engine_access_fatal as *const () as usize);
    retain_ffi_symbol(acacia_script_overlay_begin as *const () as usize);
    retain_ffi_symbol(acacia_script_overlay_end as *const () as usize);
    retain_ffi_symbol(acacia_script_collect_handles as *const () as usize);
}
