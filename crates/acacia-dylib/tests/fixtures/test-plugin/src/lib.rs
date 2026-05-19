use acacia_dylib::export_lib;

#[no_mangle]
pub extern "C" fn add(a: i32, b: i32) -> i32 {
    a + b
}

#[no_mangle]
pub extern "C" fn get_value() -> i32 {
    1
}

export_lib! {
    name: "test_plugin",
    version: "0.1.0",
    exports: [add, get_value],
}
