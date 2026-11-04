use acacia_dylib::export_plugin;

#[unsafe(no_mangle)]
pub extern "C" fn linked_plugin_b_value() -> i32 {
    2
}

export_plugin! {
    name: "linked_plugin_b",
    version: "0.1.0",
    exports: [linked_plugin_b_value],
}
