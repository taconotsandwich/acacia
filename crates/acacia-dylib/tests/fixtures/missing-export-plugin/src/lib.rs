use acacia_dylib::{PluginExport, PluginInfo, PLUGIN_ABI};

#[unsafe(no_mangle)]
pub extern "C" fn real_fn() -> i32 {
    42
}

const EXPORTS: &[PluginExport] = &[PluginExport {
    name: c"nonexistent_fn".as_ptr(),
    function: real_fn as *const (),
    signature: std::ptr::null(),
}];

const INFO: &PluginInfo = &PluginInfo {
    struct_size: size_of::<PluginInfo>() as u32,
    abi_version: PLUGIN_ABI,
    name: c"missing_export_plugin".as_ptr(),
    version: c"0.1.0".as_ptr(),
    exports: EXPORTS.as_ptr(),
    export_count: EXPORTS.len(),
    load: None,
    unload: None,
};

#[unsafe(no_mangle)]
pub extern "C" fn acacia_plugin_entry_missing_export_plugin() -> *const PluginInfo {
    INFO
}
