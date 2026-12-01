pub use android_activity::AndroidApp;

/// Name of the asset-extraction manifest emitted into the APK `assets/` root by
/// the bundler. Must match `acacia-build`'s `ANDROID_ASSET_MANIFEST`.
const ANDROID_ASSET_MANIFEST: &str = "acacia_asset_manifest.txt";

/// Extract the APK-bundled assets listed in the generated manifest into the
/// app's internal storage, and return the extracted `data` directory for boot
/// to load the project from, so asset data and managed-script loading resolve
/// exactly as they do on desktop.
///
/// `AAssetManager` cannot recursively enumerate asset directories, so the
/// bundler writes an explicit file list (`acacia_asset_manifest.txt`) that we
/// replay here. Returns `None` when there is no internal storage path or no
/// manifest (e.g. an assetless project), and when `overrides` names a data
/// directory: boot's own data discovery applies that override, as it does on
/// every platform.
pub fn prepare_assets(android_app: &AndroidApp, overrides: &crate::EnvOverrides) -> Option<std::path::PathBuf> {
    use std::ffi::CString;

    let base = android_app.internal_data_path()?;
    let manager = android_app.asset_manager();

    let manifest_cstr = CString::new(ANDROID_ASSET_MANIFEST).ok()?;
    let manifest = {
        let mut asset = manager.open(&manifest_cstr)?;
        match asset.buffer() {
            Ok(bytes) => String::from_utf8_lossy(bytes).into_owned(),
            Err(err) => {
                tracing::error!("failed to read Android asset manifest: {err}");
                return None;
            }
        }
    };

    let mut extracted = 0usize;
    for rel in manifest.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let Ok(rel_cstr) = CString::new(rel) else {
            continue;
        };
        let Some(mut asset) = manager.open(&rel_cstr) else {
            tracing::warn!("Android asset listed in manifest but missing from APK: {rel}");
            continue;
        };
        let bytes = match asset.buffer() {
            Ok(bytes) => bytes,
            Err(err) => {
                tracing::warn!("failed to read Android asset {rel}: {err}");
                continue;
            }
        };
        let dest = base.join(rel);
        if let Some(parent) = dest.parent()
            && let Err(err) = std::fs::create_dir_all(parent)
        {
            tracing::warn!("failed to create directory for Android asset {rel}: {err}");
            continue;
        }
        if let Err(err) = std::fs::write(&dest, bytes) {
            tracing::warn!("failed to write Android asset {rel}: {err}");
            continue;
        }
        extracted += 1;
    }

    tracing::info!("extracted {extracted} Android asset(s) into {}", base.display());

    if overrides.data_dir.is_some() {
        return None;
    }
    Some(base.join("data"))
}

/// Point `TMPDIR` at a `tmp` directory in the app's internal storage.
///
/// Android starts app processes without `TMPDIR`, so `std::env::temp_dir()`
/// falls back to `/data/local/tmp`, which an app cannot write. The directory is
/// emptied first, because a process that dies leaves its temporary files
/// behind. A later activity in the same process finds `TMPDIR` already set and
/// leaves it alone, since earlier threads may still use it.
pub fn prepare_temp_dir(android_app: &AndroidApp) {
    if std::env::var_os("TMPDIR").is_some() {
        return;
    }
    let Some(base) = android_app.internal_data_path() else {
        return;
    };
    let dir = base.join("tmp");
    let _ = std::fs::remove_dir_all(&dir);
    if let Err(err) = std::fs::create_dir_all(&dir) {
        tracing::error!("failed to create Android temporary directory {}: {err}", dir.display());
        return;
    }
    // SAFETY: only the first activity in a process gets here, and android_main
    // calls this before build_app starts any engine thread.
    unsafe { std::env::set_var("TMPDIR", &dir) };
}

/// Populate `inspect_listen` / `inspect_token` overrides from an optional
/// dev-pushed `acacia_inspect.env` file in app internal storage.
pub fn prepare_inspect_overrides(android_app: &AndroidApp, overrides: &mut crate::EnvOverrides) {
    if overrides.inspect_listen.is_some() {
        return;
    }
    let Some(base) = android_app.internal_data_path() else {
        return;
    };
    let Ok(contents) = std::fs::read_to_string(base.join("acacia_inspect.env")) else {
        return;
    };
    for line in contents.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        match key.trim() {
            crate::EnvOverrides::INSPECT_LISTEN => overrides.inspect_listen = Some(value.to_owned()),
            crate::EnvOverrides::INSPECT_TOKEN => overrides.inspect_token = Some(value.to_owned()),
            _ => {}
        }
    }
}
