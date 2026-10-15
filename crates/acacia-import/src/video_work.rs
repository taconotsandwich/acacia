use std::path::{Path, PathBuf};
use std::time::Duration;

use acacia_asset::{ImportExecuteRequest, ImporterSettingValue, ImporterSettings};
use acacia_core::AssetId;

pub(crate) const DEFAULT_MAX_IMPORT_SECONDS: f64 = 1200.0;

pub(crate) fn timeout(settings: &ImporterSettings) -> Option<Duration> {
    let seconds = match settings.get("max_import_seconds") {
        Some(ImporterSettingValue::Float(seconds)) => *seconds,
        None => DEFAULT_MAX_IMPORT_SECONDS,
        _ => return None,
    };
    (seconds > 0.0)
        .then(|| Duration::try_from_secs_f64(seconds).ok())
        .flatten()
}

pub(crate) fn temporary_output_path(output: &Path, asset: AssetId) -> PathBuf {
    output.with_file_name(format!(".{asset}.video-import"))
}

pub(crate) fn temporary_transcoded_media_path(output: &Path, asset: AssetId) -> PathBuf {
    output.with_file_name(format!(".{asset}.video-transcode"))
}

pub(crate) fn remove_stale_file(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

// Only called after the owning worker has exited. Published artifacts are
// never removed, including an older successful import of the same asset.
pub(crate) fn cleanup(request: &ImportExecuteRequest) -> std::io::Result<()> {
    let output = PathBuf::from(request.output_path(request.asset_id()));
    remove_stale_file(&temporary_output_path(&output, request.asset_id()))?;
    remove_stale_file(&temporary_transcoded_media_path(
        &output,
        request.asset_id(),
    ))
}
