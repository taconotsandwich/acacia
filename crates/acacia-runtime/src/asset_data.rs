use acacia_app::App;

#[cfg(not(target_arch = "wasm32"))]
use crate::RuntimeError;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn discover_data_dir() -> Option<std::path::PathBuf> {
    if let Some(path) = std::env::var_os("ACACIA_DATA_DIR").map(std::path::PathBuf::from) {
        if path.exists() {
            return Some(path);
        }
    }

    let exe = std::env::current_exe().ok();
    let cwd = std::env::current_dir().ok();
    data_dir_candidates(exe.as_deref(), cwd.as_deref())
        .into_iter()
        .find(|path| path.exists())
}

/// Build the ordered list of locations to probe for the asset `data` dir,
/// given the executable path and current working directory.
///
/// Split out from [`discover_data_dir`] so the platform-specific layouts can be
/// unit-tested without depending on the real process environment.
#[cfg(any(not(target_arch = "wasm32"), test))]
pub(crate) fn data_dir_candidates(
    exe: Option<&std::path::Path>,
    cwd: Option<&std::path::Path>,
) -> Vec<std::path::PathBuf> {
    let mut candidates = Vec::new();
    if let Some(parent) = exe.and_then(std::path::Path::parent) {
        if parent.file_name() == Some(std::ffi::OsStr::new("bin")) {
            if let Some((prefix, name)) = parent
                .parent()
                .zip(exe.and_then(std::path::Path::file_name))
            {
                // Installed tools can share bin/ while each keeps its authored
                // application payload in share/<executable>/.
                candidates.push(prefix.join("share").join(name).join("data"));
            }
        }
        // Desktop / dev layout and iOS app bundle: assets sit beside the
        // executable. On iOS the bundle is flat: the executable and `data`
        // both live at the `<App>.app` root.
        candidates.push(parent.join("data"));
        if let Some(contents) = parent.parent() {
            // macOS `.app`: `<App>.app/Contents/MacOS/<exe>` -> sibling Resources.
            candidates.push(contents.join("Resources/data"));
        }
    }
    if let Some(cwd) = cwd {
        candidates.push(cwd.join("data"));
    }
    candidates
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn mount_asset_data(
    app: &mut App,
    data_dir: &std::path::Path,
) -> Result<(), RuntimeError> {
    let server = app.world.resource_mut::<acacia_loader::AssetServer>();
    let catalog_path = data_dir.join("catalog.bin");
    if catalog_path.exists() {
        let bytes = std::fs::read(&catalog_path)?;
        let catalog = acacia_loader::BinaryCatalog::from_bytes(&bytes)?;
        server.add_catalog(catalog);
    }
    server.add_provider(acacia_loader::LocalProvider::new(data_dir));
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn mount_asset_data_web(
    app: &mut App,
    catalog: acacia_loader::BinaryCatalog,
    provider: acacia_loader::PackedMemoryProvider,
) {
    let server = app.world.resource_mut::<acacia_loader::AssetServer>();
    server.add_catalog(catalog);
    if !provider.is_empty() {
        server.add_provider(provider);
    }
}
