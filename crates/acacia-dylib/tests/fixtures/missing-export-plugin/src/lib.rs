use acacia_dylib::{ExportEntry, LibManifest, ABI_VERSION};

#[no_mangle]
pub extern "C" fn real_fn() -> i32 {
    42
}

static EXPORTS: [ExportEntry; 1] = [ExportEntry {
    name: b"nonexistent_fn\0".as_ptr(),
}];

#[no_mangle]
pub extern "C-unwind" fn _acacia_manifest() -> LibManifest {
    LibManifest {
        name: b"missing_export_plugin\0".as_ptr(),
        version: b"0.1.0\0".as_ptr(),
        abi_version: ABI_VERSION,
        exports: EXPORTS.as_ptr(),
        export_count: EXPORTS.len(),
    }
}
