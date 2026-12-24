//! Cross-crate engine helpers for `acacia-loader` types.

use alloc::string::ToString;
use alloc::sync::Arc;
use core::task::Waker;

use acacia_core::Asset;

use crate::{AssetError, Handle};
#[cfg(feature = "std")]
use crate::{AssetLoader, AssetServer};

/// Register `loader` for a world that has no loader of its own for the asset
/// type, such as a server that reads metadata naming a texture and never the
/// pixels. A loader registered for the same catalog type takes its place,
/// before it or after it, and [`require_loader`] keeps it out. Of two
/// stand-ins the first serves.
#[cfg(feature = "std")]
pub fn register_stand_in_loader<L: AssetLoader>(server: &mut AssetServer, loader: L) {
    server.register_stand_in_loader(loader);
}

/// Keep a stand-in for `T` out of a world that uses the asset itself: loading
/// one fails there until `T` has a loader of its own.
#[cfg(feature = "std")]
pub fn require_loader<T: Asset>(server: &mut AssetServer) {
    server.refuse_stand_in(T::TYPE_NAME);
}

/// Convert a binary codec failure into an [`AssetError::Deserialize`].
pub fn asset_error_from_binary(error: acacia_binary::BinaryError) -> AssetError {
    AssetError::Deserialize(error.to_string())
}

/// Return the failure error recorded on `handle`, or `None` if it did not fail.
pub fn handle_error<T: Asset>(handle: &Handle<T>) -> Option<Arc<AssetError>> {
    handle.error()
}

/// Return the current logical reference count of `handle`.
pub fn handle_ref_count<T: Asset>(handle: &Handle<T>) -> u32 {
    handle.ref_count()
}

/// Transition `handle` from `NotLoaded` to `Loading`.
pub fn handle_set_loading<T: Asset>(handle: &Handle<T>) -> bool {
    handle.set_loading()
}

/// Transition `handle` from `Loading` to `Loaded` with `data`.
pub fn handle_set_loaded<T: Asset>(handle: &Handle<T>, data: T) -> bool {
    handle.set_loaded(data)
}

/// Transition `handle` from `Loading` to `Failed` with `error`.
pub fn handle_set_failed<T: Asset>(handle: &Handle<T>, error: Arc<AssetError>) -> bool {
    handle.set_failed(error)
}

/// Transition `handle` from any state to `Missing`.
pub fn handle_set_missing<T: Asset>(handle: &Handle<T>) -> bool {
    handle.set_missing()
}

/// Atomically swap new asset data into a loaded `handle`.
pub fn handle_reload_with<T: Asset>(handle: &Handle<T>, data: T) -> bool {
    handle.reload_with(data)
}

/// Register a waker notified when `handle` transitions to `Loaded` or `Failed`.
pub fn handle_add_waker<T: Asset>(handle: &Handle<T>, waker: Waker) {
    handle.add_waker(waker);
}

/// Increment `handle`'s logical reference count.
pub fn handle_add_ref<T: Asset>(handle: &Handle<T>) {
    handle.add_ref();
}

/// Decrement `handle`'s logical reference count.
pub fn handle_remove_ref<T: Asset>(handle: &Handle<T>) {
    handle.remove_ref();
}
