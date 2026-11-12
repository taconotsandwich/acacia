use acacia_dylib::{PluginExport, PluginInfo, PLUGIN_ABI};

#[unsafe(no_mangle)]
pub extern "C" fn dummy() -> i32 {
    0
}

const EXPORTS: &[PluginExport] = &[PluginExport {
    name: c"dummy".as_ptr(),
    function: dummy as *const (),
    signature: std::ptr::null(),
}];

const INFO: &PluginInfo = &PluginInfo {
    struct_size: size_of::<PluginInfo>() as u32,
    abi_version: PLUGIN_ABI,
    name: std::ptr::null(),
    version: c"0.1.0".as_ptr(),
    exports: EXPORTS.as_ptr(),
    export_count: EXPORTS.len(),
    load: None,
    unload: None,
};

#[unsafe(no_mangle)]
pub extern "C" fn acacia_plugin_entry_invalid_info_plugin() -> *const PluginInfo {
    INFO
}
