use acacia_dylib::{ExportEntry, LibManifest};

#[unsafe(no_mangle)]
pub extern "C" fn dummy() -> i32 {
    0
}

const EXPORTS: &[ExportEntry] = &[ExportEntry {
    name: b"dummy\0".as_ptr(),
}];

#[unsafe(no_mangle)]
pub extern "C-unwind" fn _acacia_manifest() -> LibManifest {
    LibManifest {
        name: b"bad_abi_plugin\0".as_ptr(),
        version: b"0.1.0\0".as_ptr(),
        abi_version: u64::MAX,
        exports: EXPORTS.as_ptr(),
        export_count: EXPORTS.len(),
    }
}
