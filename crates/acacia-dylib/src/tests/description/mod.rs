use super::*;

unsafe extern "C" fn fail_without_message(_host: *const PluginHost) -> i32 {
    -1
}

unsafe extern "C" fn fail_with_message(host: *const PluginHost) -> i32 {
    // SAFETY: `run_load` passes `&HOST`, which stays valid across `load`, and `set_error`
    // accepts a valid NUL-terminated static C string.
    unsafe { ((*host).set_error)(c"explicit plugin load failure".as_ptr()) };
    -2
}

fn described_plugin_with_load(load: unsafe extern "C" fn(*const PluginHost) -> i32) -> DescribedPlugin {
    DescribedPlugin {
        meta: LibMeta {
            name: "silent_plugin".to_owned(),
            version: "0.1.0".to_owned(),
        },
        exports: Vec::new(),
        functions: Vec::new(),
        load: Some(load),
        unload: None,
    }
}

#[test]
fn run_load_reports_fallback_message_when_plugin_leaves_last_error_empty() {
    let plugin = described_plugin_with_load(fail_without_message);
    let err = plugin.run_load().expect_err("failing load must return Err");
    assert!(matches!(
        err,
        PluginFault::LoadFailed {
            library,
            status: -1,
            message,
        } if library == "silent_plugin" && message == "it gave no reason"
    ));
}

#[test]
fn run_load_preserves_non_empty_error_message() {
    let plugin = described_plugin_with_load(fail_with_message);
    let err = plugin.run_load().expect_err("failing load must return Err");
    assert!(matches!(
        err,
        PluginFault::LoadFailed {
            library,
            status: -2,
            message,
        } if library == "silent_plugin" && message == "explicit plugin load failure"
    ));
}
