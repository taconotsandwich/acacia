use acacia_dylib::export_lib;

#[no_mangle]
pub extern "C" fn replacement_value() -> i32 {
    2
}

export_lib! {
    name: "renamed_plugin",
    version: "0.2.0",
    exports: [replacement_value],
}
