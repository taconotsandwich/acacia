use std::path::Path;

/// Returns the `Contents` directory containing a macOS app executable.
pub fn macos_contents_dir_from_executable(executable: &Path) -> Option<&Path> {
    let executable_dir = executable.parent()?;
    if executable_dir.file_name() != Some(std::ffi::OsStr::new("MacOS")) {
        return None;
    }

    let contents_dir = executable_dir.parent()?;
    let app_dir = contents_dir.parent()?;
    (contents_dir.file_name() == Some(std::ffi::OsStr::new("Contents"))
        && app_dir.extension() == Some(std::ffi::OsStr::new("app")))
    .then_some(contents_dir)
}

/// Returns the outer `Contents` directory containing a nested macOS helper app.
///
/// The outer bundle is identified by the `Contents/Library/Helpers` structure
/// above the helper `.app`, not by a `.app` extension on the directory that
/// holds it. A built bundle is staged as `target/dev-app/acacia.app`, but
/// installing one copies that tree to `dev-bundles/<id>/payload`, so requiring
/// the extension recognised the build output and no installed bundle at all.
pub fn outer_macos_contents_dir_from_helper_executable(executable: &Path) -> Option<&Path> {
    let helper_contents_dir = macos_contents_dir_from_executable(executable)?;
    let helper_app_dir = helper_contents_dir.parent()?;
    let helpers_dir = helper_app_dir.parent()?;
    let library_dir = helpers_dir.parent()?;
    let outer_contents_dir = library_dir.parent()?;

    (helpers_dir.file_name() == Some(std::ffi::OsStr::new("Helpers"))
        && library_dir.file_name() == Some(std::ffi::OsStr::new("Library"))
        && outer_contents_dir.file_name() == Some(std::ffi::OsStr::new("Contents")))
    .then_some(outer_contents_dir)
}

/// Returns the outer bundle `Contents` directory for a helper executable, or
/// the executable's own `Contents` directory for a flat app bundle.
pub fn bundled_macos_contents_dir_from_executable(executable: &Path) -> Option<&Path> {
    outer_macos_contents_dir_from_helper_executable(executable)
        .or_else(|| macos_contents_dir_from_executable(executable))
}
