// Each test publishes under its own plugin name: the table is the process's.

use super::*;

fn signed(address: usize, signature: &str) -> ExportedFunction {
    ExportedFunction {
        address,
        signature: Some(signature.to_owned()),
    }
}

#[test]
fn an_export_with_the_expected_signature_is_found() {
    let step = signed(0x10, "i32(f32)");
    publish("signed_plugin", [("step", &step)].into_iter());

    assert_eq!(
        plugin_function("signed_plugin", "step", "i32(f32)"),
        Ok(0x10 as *const ())
    );
}

#[test]
fn an_export_with_another_signature_is_refused() {
    let step = signed(0x10, "i32(f32)");
    publish("mismatched_plugin", [("step", &step)].into_iter());

    let error = plugin_function("mismatched_plugin", "step", "i32(f64)").unwrap_err();

    assert_eq!(
        error,
        PluginFunctionError::Mismatch {
            plugin: "mismatched_plugin".into(),
            function: "step".into(),
            expected: "i32(f64)".into(),
            found: "i32(f32)".into(),
        }
    );
    assert!(error.to_string().contains("regenerate the bindings"));
}

#[test]
fn an_export_without_a_signature_is_refused() {
    let step = ExportedFunction {
        address: 0x10,
        signature: None,
    };
    publish("unsigned_plugin", [("step", &step)].into_iter());

    assert_eq!(
        plugin_function("unsigned_plugin", "step", "i32(f32)"),
        Err(PluginFunctionError::Unsigned {
            plugin: "unsigned_plugin".into(),
            function: "step".into(),
        })
    );
    assert_eq!(
        find_export("unsigned_plugin", "step"),
        Some(step),
        "the export is still loaded"
    );
}

#[test]
fn a_missing_export_is_refused() {
    assert_eq!(
        plugin_function("no_such_plugin", "step", "i32(f32)"),
        Err(PluginFunctionError::Missing {
            plugin: "no_such_plugin".into(),
            function: "step".into(),
        })
    );
}

#[test]
fn a_reload_replaces_the_signature_with_the_new_images() {
    let old = signed(0x10, "i32(f32)");
    let new = signed(0x20, "i32(f64)");
    // A reload publishes the new image before it retires the old one.
    publish("reloaded_plugin", [("step", &old)].into_iter());
    publish("reloaded_plugin", [("step", &new)].into_iter());
    retire("reloaded_plugin", [("step", &old)].into_iter());

    assert_eq!(
        plugin_function("reloaded_plugin", "step", "i32(f64)"),
        Ok(0x20 as *const ())
    );
    assert!(matches!(
        plugin_function("reloaded_plugin", "step", "i32(f32)"),
        Err(PluginFunctionError::Mismatch { .. })
    ));

    retire("reloaded_plugin", [("step", &new)].into_iter());
    assert_eq!(find_export("reloaded_plugin", "step"), None);
}

#[cfg(any(feature = "loader", feature = "host-symbol"))]
#[test]
fn the_c_check_reports_a_mismatch_through_the_last_error() {
    let step = signed(0x10, "i32(f32)");
    publish("checked_plugin", [("step", &step)].into_iter());
    let check = |signature: &str| {
        let (plugin, function) = ("checked_plugin", "step");
        // SAFETY: each pointer comes with its string's length.
        unsafe {
            acacia_plugin_check_export(
                plugin.as_ptr(),
                plugin.len(),
                function.as_ptr(),
                function.len(),
                signature.as_ptr(),
                signature.len(),
            )
        }
    };

    assert_eq!(check("i32(f32)"), 0);
    assert_eq!(check("i32(f64)"), -1);
    // SAFETY: the last error is this thread's NUL-terminated message, read before
    // anything on this thread sets another.
    let message = unsafe { core::ffi::CStr::from_ptr(crate::get_last_error().cast()) };
    let message = message.to_str().unwrap();
    assert!(message.contains("as `i32(f32)`"), "{message}");
    assert!(message.contains("as `i32(f64)`"), "{message}");
}
