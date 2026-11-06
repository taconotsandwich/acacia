use acacia_dylib::{export_lib, set_last_error};

#[unsafe(no_mangle)]
pub extern "C" fn trigger_error() -> i32 {
    set_last_error("error-plugin failure: boom");
    -1
}

export_lib! {
    name: "error_plugin",
    version: "0.1.0",
    exports: [trigger_error],
}
