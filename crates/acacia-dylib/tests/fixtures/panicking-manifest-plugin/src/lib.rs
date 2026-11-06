use acacia_dylib::{ExportEntry, LibManifest, ABI_V1};

#[unsafe(no_mangle)]
pub extern "C" fn dummy() -> i32 {
    0
}

static EXPORTS: [ExportEntry; 1] = [ExportEntry {
    name: b"dummy\0".as_ptr(),
}];

#[unsafe(no_mangle)]
pub extern "C-unwind" fn _acacia_manifest() -> LibManifest {
    LibManifest {
        name: std::ptr::null(),
        version: b"0.1.0\0".as_ptr(),
        abi_version: ABI_V1,
        exports: EXPORTS.as_ptr(),
        export_count: EXPORTS.len(),
    }
}
