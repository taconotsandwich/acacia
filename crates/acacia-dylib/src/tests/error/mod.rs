use super::*;
use crate::dynamic::DynamicLibrary;

/// libloading 0.9's `Error::Display` prints only e.g. `"dlopen failed"`,
/// keeping the OS-level `dlerror` text in `source()`. This pins that our
/// `LoadFailed` diagnostic still surfaces that OS detail via the
/// `source()`-walk in `format_error_chain`.
#[test]
fn load_failed_display_surfaces_os_level_detail() {
    let missing = PathBuf::from("/nonexistent/acacia-does-not-exist.dylib");

    // A real dlopen failure. The OS-level detail lives in the source.
    // (`DynamicLibrary` is not `Debug`, so unwrap via `.err()`.)
    // SAFETY: `missing` names a path that does not exist, so `dlopen` fails before mapping any
    // image and no library initializer can run; the error value is all this test keeps.
    let dl_error = unsafe { DynamicLibrary::load(&missing) }
        .err()
        .expect("loading a nonexistent library must fail");
    let os_detail = core::error::Error::source(&dl_error)
        .map(|s| s.to_string())
        .expect("a reported dlopen failure must carry the OS detail in its source");
    assert!(
        !os_detail.is_empty(),
        "expected a non-empty OS-level dlerror detail"
    );

    let rendered = DylibError::LoadFailed {
        path: missing,
        source: dl_error,
    }
    .to_string();

    assert!(
        rendered.contains(&os_detail),
        "diagnostic must surface the OS-level dlerror detail that \
         libloading 0.9's Display drops; got: {rendered}"
    );
}
