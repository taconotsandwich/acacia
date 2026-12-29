use acacia::plugin::{export_plugin, set_last_error};

include!("test_plugin_exports.rs");

#[unsafe(no_mangle)]
pub extern "C" fn add(a: i32, b: i32) -> i32 {
    a + b
}

#[unsafe(no_mangle)]
pub extern "C" fn get_value() -> i32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn record_error() -> i32 {
    set_last_error("test-plugin failure");
    -1
}

export_plugin! {
    name: "test_plugin",
    version: "0.1.0",
    exports: TEST_PLUGIN_EXPORTS,
}
