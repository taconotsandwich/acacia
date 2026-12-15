use acacia_core::{AssetId, AssetState};

use super::error::AssetOpError;
use super::group::group_handles;
use super::registry::asset_handles;

/// The stable asset id an asset handle stands for.
pub fn handle_asset_id(handle: u64) -> Result<AssetId, AssetOpError> {
    asset_handles()
        .get(&handle)
        .map(|entry| entry.handle().id())
        .ok_or(AssetOpError::InvalidHandle)
}

/// The loading state of an asset handle.
pub fn handle_state(handle: u64) -> Result<AssetState, AssetOpError> {
    asset_handles()
        .get(&handle)
        .map(|entry| entry.handle().state())
        .ok_or(AssetOpError::InvalidHandle)
}

/// The loading progress of an asset or group handle, from 0.0 to 1.0.
///
/// An asset is all or nothing; a group reports the fraction of its members that
/// have arrived.
pub fn handle_progress(handle: u64) -> Result<f32, AssetOpError> {
    if let Some(asset) = asset_handles().get(&handle) {
        return Ok(if asset.handle().state() == AssetState::Loaded {
            1.0
        } else {
            0.0
        });
    }

    group_handles()
        .get(&handle)
        .map(|group| group.progress())
        .ok_or(AssetOpError::InvalidAssetOrGroupHandle)
}

/// The loading error an asset handle carries, if it failed.
pub fn handle_error_message(handle: u64) -> Result<Option<String>, AssetOpError> {
    asset_handles()
        .get(&handle)
        .map(|entry| entry.error_message())
        .ok_or(AssetOpError::InvalidHandle)
}
