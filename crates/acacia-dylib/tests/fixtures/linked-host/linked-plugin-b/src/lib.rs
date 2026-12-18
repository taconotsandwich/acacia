use acacia::plugin::export_plugin;

include!("linked_plugin_b_exports.rs");

#[unsafe(no_mangle)]
pub extern "C" fn linked_plugin_b_value() -> i32 {
    2
}

#[unsafe(no_mangle)]
pub extern "C" fn linked_plugin_b_add(a: i32, b: i32) -> i32 {
    a + b
}

export_plugin! {
    name: "linked_plugin_b",
    version: "0.1.0",
    exports: LINKED_PLUGIN_B_EXPORTS,
}
