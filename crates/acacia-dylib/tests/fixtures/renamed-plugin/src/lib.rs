use acacia_dylib::{export_plugin, NativeImporterManifest};

#[unsafe(no_mangle)]
pub extern "C" fn replacement_value() -> i32 {
    2
}

#[unsafe(no_mangle)]
pub extern "C-unwind" fn _acacia_importers() -> NativeImporterManifest {
    NativeImporterManifest {
        abi_version: acacia_dylib::NATIVE_IMPORTER_ABI + 1,
        importers: std::ptr::null(),
        importer_count: 0,
        release_response: None,
    }
}

export_plugin! {
    name: "renamed_plugin",
    version: "0.2.0",
    exports: [replacement_value],
}
