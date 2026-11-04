use acacia_dylib::{export_plugin, set_last_error, PluginHost};

#[unsafe(no_mangle)]
pub extern "C" fn linked_plugin_a_value() -> i32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn linked_plugin_a_fail() -> i32 {
    set_last_error("linked-plugin-a failed");
    -1
}

fn on_load(_host: &PluginHost) -> Result<(), String> {
    println!("load a");
    Ok(())
}

fn on_unload() {
    println!("unload a");
}

export_plugin! {
    name: "linked_plugin_a",
    version: "0.1.0",
    exports: [linked_plugin_a_value, linked_plugin_a_fail],
    load: on_load,
    unload: on_unload,
}
