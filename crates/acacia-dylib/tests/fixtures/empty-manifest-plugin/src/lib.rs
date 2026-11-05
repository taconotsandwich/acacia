use acacia_dylib::{LibManifest, ABI_V1};

#[unsafe(no_mangle)]
pub extern "C-unwind" fn _acacia_manifest() -> LibManifest {
    LibManifest {
        name: b"empty_manifest_plugin\0".as_ptr(),
        version: b"0.1.0\0".as_ptr(),
        abi_version: ABI_V1,
        exports: std::ptr::null(),
        export_count: 0,
    }
}
