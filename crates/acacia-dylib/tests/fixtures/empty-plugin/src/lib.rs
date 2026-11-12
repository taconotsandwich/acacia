use acacia_dylib::{PluginInfo, PLUGIN_ABI};

const INFO: &PluginInfo = &PluginInfo {
    struct_size: size_of::<PluginInfo>() as u32,
    abi_version: PLUGIN_ABI,
    name: c"empty_plugin".as_ptr(),
    version: c"0.1.0".as_ptr(),
    exports: std::ptr::null(),
    export_count: 0,
    load: None,
    unload: None,
};

#[unsafe(no_mangle)]
pub extern "C" fn acacia_plugin_entry_empty_plugin() -> *const PluginInfo {
    INFO
}
