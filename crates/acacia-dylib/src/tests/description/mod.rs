use super::*;
use crate::abi::PluginExport;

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

#[test]
fn an_export_table_that_cannot_be_read_is_refused_by_its_reason() {
    extern "C" fn exported() {}
    let table = [
        PluginExport {
            name: c"first".as_ptr(),
            function: exported as *const (),
            signature: core::ptr::null(),
        },
        PluginExport {
            name: c"second".as_ptr(),
            function: exported as *const (),
            signature: core::ptr::null(),
        },
    ];
    let describe = |exports: *const PluginExport| {
        let info = PluginInfo {
            struct_size: size_of::<PluginInfo>() as u32,
            abi_version: PLUGIN_ABI,
            name: c"tables".as_ptr(),
            version: c"0.1.0".as_ptr(),
            exports,
            export_count: 1,
            load: None,
            unload: None,
        };
        // SAFETY: `info` is a whole description, its strings are static, and
        // `exports` is null or has room for its one entry.
        unsafe { read_description(&info, "library") }.map(|plugin| plugin.exports)
    };
    let refusal = |exports| match describe(exports) {
        Err(PluginFault::InvalidPlugin { reason, .. }) => reason,
        other => panic!("expected an invalid plugin, got {other:?}"),
    };

    assert_eq!(describe(table.as_ptr()).expect("a readable table"), ["first"]);
    assert_eq!(refusal(core::ptr::null()), "it declares exports through a null table");
    assert_eq!(
        refusal(table.as_ptr().wrapping_byte_add(1)),
        "its export table is misaligned or too large"
    );
}
