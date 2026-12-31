//! Asset access, as pointers into the image that owns the handle table.
//!
//! Loading an asset by key or by id, asking a handle how far along it is,
//! reading an untyped payload and asking the catalog about an id are what a
//! script has on the asset axis. Every one of them goes through [`AssetSeam`],
//! the asset-axis sibling of the structural [`CommandSeam`](super::CommandSeam)
//! next door, carrying the same reasoning for the same reason.
//!
//! # Why the operations go through a seam
//!
//! The asset handle table is a process-global `DashMap` in
//! `acacia-scripting-core`, which is linked statically into the host *and* into
//! every plugin cdylib, so each image owns a separate table. A plugin script
//! calling its own copy would allocate handles in a table the host never reads:
//! the `u64` it got back would name nothing on the host side, the reference it
//! took would hold nothing alive, and the host's own release would find no
//! entry to release. [`AssetSeam`] is the fix and follows the identity seams
//! next door ([`ScriptSeams`](super::ScriptSeams)): the host fills it with
//! pointers into its own copy of `acacia_scripting_core::assets`, hands it to
//! every context, and a script's asset operation is an ordinary in-process
//! indirect call into the image that owns the table.
//!
//! The seam names the thirty-three *operations* rather than forwarding an
//! `AssetOpError` or a `AssetState`, for the reason
//! [`CommandSeam`](super::CommandSeam) names the five verbs rather than
//! forwarding a `CoreCommand`: both of those types come from `acacia-loader`,
//! which `acacia-scripting-core` links only under its `assets` feature, and the
//! two images do not agree on that feature set. What crosses instead is the
//! flat [`AssetError`] and [`acacia_core::AssetState`], neither of which has a
//! feature to disagree about.
//!
//! # Why owned buffers cross as out-parameters
//!
//! Nine entries answer with text, bytes or ids, and none of them returns an
//! owned `String` or `Vec`. The answer would be allocated in the image that owns
//! the table and dropped in the image that called, so the buffer would be freed
//! through allocator state that never allocated it. So the caller allocates and
//! owns the buffer, passes it by `&mut`, and the far side appends into it. Each
//! entry clears the buffer before it appends, so a buffer reused across calls
//! cannot come back holding two answers - the one exception being
//! [`AssetSeam::error_message`], which reports "this handle carries no error"
//! as `Ok(false)` and leaves the caller's buffer exactly as it found it.

use alloc::string::String;
use alloc::vec::Vec;
use core::any::Any;

use acacia_core::{AssetId, AssetState};
use acacia_ecs::{Entity, World};
use acacia_scripting_core::StatusCode;
pub use acacia_scripting_core::spawn::{SpawnOptions, SpawnPlacement};

/// The catalog queries and the label and group loads, the twin of the managed
/// static `Assets` class. Each takes the context it runs in, which reaches the
/// world's asset server through [`AssetSeam`].
#[derive(Debug)]
pub struct Assets;

/// The catalog marker used to load reusable node assets from a script plugin.
#[derive(Debug)]
pub struct NodeAsset;
impl acacia_core::Resource for NodeAsset {}
impl acacia_core::Asset for NodeAsset {
    const TYPE_NAME: &'static str = "acacia.node.nodeasset";
}

#[cfg(feature = "assets")]
use acacia_scripting_core::assets::{
    AssetOpError, add_asset_ref, alloc_asset_handle, asset_path, binary_asset, dependency_at, dependency_count,
    dependent_at, dependent_count, dispose_group, get_loaded_by_id, group_error_at, group_error_count,
    group_failed_count, group_has_failed, group_loaded_count, group_total_count, handle_asset_id, handle_error_message,
    handle_progress, handle_state, id_for_key, load_by_id, load_group, load_label, preload_label, raw_bytes,
    release_asset_handle, reload_from_bytes, resident_count, store_loader_handle, text_asset, type_name_for_id,
    unload_label, with_loaded_asset,
};

mod ctx_api;
mod data;
mod group;
mod handle;

pub use data::DataError;
pub(super) use data::read_payload;
pub use group::{AssetGroupHandle, AssetLoadError};
pub use handle::AssetHandle;

#[cfg(test)]
#[path = "../tests/ctx/assets/tests.rs"]
mod tests;

/// Why an asset operation could not be carried out, as a code with no payload.
///
/// The operations themselves answer with
/// `acacia_scripting_core::assets::AssetOpError`, which carries an
/// `acacia_loader::AssetError` and an [`AssetId`]. Neither of those types exists
/// in an image that builds `acacia-scripting-core` without its `assets` feature,
/// so `AssetOpError` cannot cross [`AssetSeam`] by value. This is what crosses
/// instead: one code per failure a script can act on, produced on the far side
/// of the pointer, in the image that owns the table.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AssetError {
    /// No host installed an asset seam, so this build cannot reach the table.
    #[error("assets are not available in this build")]
    Unavailable,
    /// The world holds no asset server, so nothing can be loaded or resolved.
    #[error("there is no asset server to load assets from")]
    NoAssetServer,
    /// No live entry stands for the handle passed.
    #[error("the asset handle is not valid")]
    InvalidHandle,
    /// The handle was already released, or one more reference would overflow
    /// its count.
    #[error("the asset handle was already released")]
    HandleReleased,
    /// The catalog knows no asset under the id or key passed.
    #[error("no asset was found for that id or key")]
    AssetIdNotFound,
    /// The handle is live but holds no loaded asset of the type asked for:
    /// either the load has not finished or the asset is of another type.
    #[error("the asset is not loaded, or is not of the type asked for")]
    NotLoaded,
    /// The loader refused the load.
    #[error("the asset failed to load")]
    LoadFailed,
    /// The catalog knows the id, but files it under another asset type than the
    /// one asked for.
    ///
    /// Checked before loading by [`Assets::load`] and [`Assets::resolve`]
    /// against the catalog's type name. [`AssetHandle::asset`] also raises
    /// this when the payload's Rust type identity differs from the requested type.
    #[error("the asset is of a different type than the one asked for")]
    WrongType,
    /// The supplied binary catalog buffer is empty or failed to decode.
    /// It sits last to preserve the existing discriminants.
    #[error("the asset catalog data is invalid")]
    InvalidCatalog,
}

/// The one place an `AssetOpError` becomes the code that crosses the seam.
///
/// A stale group handle, an asset handle where a group handle belongs and an
/// error index past the end all mean the handle has nothing more to answer, so
/// they collapse onto [`AssetError::InvalidHandle`]; the dependency entries
/// walk only the indices the count answered, so theirs never arise. The payloads go the same
/// way: a missing asset's id or key is the one the caller just passed, the
/// type name in `NotLoaded` is fixed per entry, and the loader error in `Asset`
/// is a `String`-carrying enum that could not cross by value anyway.
#[cfg(feature = "assets")]
fn flatten(error: AssetOpError) -> AssetError {
    match error {
        AssetOpError::NoAssetServer => AssetError::NoAssetServer,
        AssetOpError::InvalidHandle
        | AssetOpError::InvalidAssetOrGroupHandle
        | AssetOpError::InvalidGroupHandle
        | AssetOpError::InvalidDependencyIndex
        | AssetOpError::InvalidDependentIndex
        | AssetOpError::InvalidGroupErrorIndex => AssetError::InvalidHandle,
        AssetOpError::HandleReleased => AssetError::HandleReleased,
        AssetOpError::AssetIdNotFound(_) | AssetOpError::AssetKeyNotFound(_) => AssetError::AssetIdNotFound,
        AssetOpError::NotLoaded(_) => AssetError::NotLoaded,
        AssetOpError::Asset(_) => AssetError::LoadFailed,
    }
}

type VisitLoadedAsset = fn(u64, &mut dyn FnMut(&dyn Any)) -> Result<(), AssetError>;

/// Write a handle's loader handle into a caller's `Handle<T>` slot.
type StoreLoaderHandle = fn(u64, &mut dyn Any) -> Result<(), AssetError>;

/// Give a caller's `UntypedHandle` a script handle.
type AdoptLoaderHandle = fn(&dyn Any) -> Result<u64, AssetError>;

/// A group handle's total, loaded and failed asset counts.
type CountGroup = fn(u64) -> Result<(usize, usize, usize), AssetError>;

/// The asset operations a [`ScriptCtx`](super::ScriptCtx) issues, as pointers
/// into the image that owns the asset handle table.
///
/// One is carried by every [`ScriptSeams`](super::ScriptSeams), so a context
/// always has one and a plugin author cannot forget to install it. Its layout
/// and the meaning of each entry are part of the script plugin contract, like
/// the rest of the seams a `ScriptCtx` points at, so changing either bumps
/// [`SCRIPT_ABI_REVISION`](acacia_script_manifest::SCRIPT_ABI_REVISION).
///
/// The entries are plain Rust `fn` pointers, not `extern "C"` ones: host and
/// plugin are built by the same compiler from the same sources, which is the
/// premise the whole `ScriptCtx` boundary already rests on. Every argument and
/// every return is feature-independent, so the call is sound across the two
/// images even though their `acacia-scripting-core` feature sets are not.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct AssetSeam {
    spawn_node: fn(&World, u64, SpawnOptions) -> Result<Entity, StatusCode>,
    /// Load the asset with a stable id, answering with its handle.
    load_id: fn(&World, AssetId) -> Result<u64, AssetError>,
    /// Return a handle for an already loaded asset matching an expected type
    /// name without starting a load, or `None` when not loaded or mismatched.
    get_loaded: fn(&World, AssetId, &str) -> Result<Option<u64>, AssetError>,
    /// Resolve a catalog key to its stable asset id without loading.
    resolve_key: fn(&World, &str) -> Result<AssetId, AssetError>,
    /// Whether an asset id's catalog type satisfies an expected type name.
    type_compatible: fn(&World, AssetId, &str) -> Result<bool, AssetError>,
    /// Reload an already tracked asset from raw bytes.
    reload: fn(&World, AssetId, &[u8]) -> Result<(), AssetError>,
    /// Count resident assets of a catalog type name.
    resident_count: fn(&World, &str) -> Result<usize, AssetError>,
    /// Decode and add a binary DLC catalog to the world's asset server.
    add_catalog: fn(&World, &[u8]) -> Result<(), AssetError>,
    /// The stable asset id a handle stands for.
    asset_id: fn(u64) -> Result<AssetId, AssetError>,
    /// How far along the asset a handle stands for is.
    state: fn(u64) -> Result<AssetState, AssetError>,
    /// The fraction of an asset or group handle that has arrived, 0.0 to 1.0.
    progress: fn(u64) -> Result<f32, AssetError>,
    /// Append the handle's load error to the buffer, answering whether there
    /// was one; a handle with no error leaves the buffer alone.
    error_message: fn(u64, &mut String) -> Result<bool, AssetError>,
    /// Take one more script reference to a handle.
    add_ref: fn(u64) -> Result<(), AssetError>,
    /// Drop one script reference to a handle.
    release: fn(u64) -> Result<(), AssetError>,
    /// Replace the buffer with the loaded binary payload's bytes.
    binary_bytes: fn(u64, &mut Vec<u8>) -> Result<(), AssetError>,
    /// Replace the buffer with the loaded text payload.
    text: fn(u64, &mut String) -> Result<(), AssetError>,
    /// Replace the buffer with the catalog type name recorded for an asset id.
    type_name: fn(&World, AssetId, &mut String) -> Result<(), AssetError>,
    /// Replace the buffer with the first catalog key recorded for an asset id.
    path: fn(&World, AssetId, &mut String) -> Result<(), AssetError>,
    /// Replace the buffer with the bytes an asset id is stored as, read without
    /// a load or a handle.
    raw_bytes: fn(&World, AssetId, &mut Vec<u8>) -> Result<(), AssetError>,
    /// Visit the resident payload while its owning image keeps it alive.
    with_loaded: VisitLoadedAsset,
    /// Overwrite a caller's `acacia_loader::Handle<T>` slot with the loader
    /// handle a handle stands for. The image that owns the table makes the new
    /// handle and drops the old one, so the calling image never clones or
    /// drops a `Handle<T>` laid out by its own copy of `acacia-loader`.
    store_loader_handle: StoreLoaderHandle,
    /// Enter an `acacia_loader::UntypedHandle` an engine package holds into the
    /// table, answering with the script handle that stands for it. The table's
    /// copy may point into the caller's image, whose code stays mapped for the
    /// process.
    adopt_loader_handle: AdoptLoaderHandle,
    /// Replace the buffer with the catalog dependencies an asset id declares.
    dependencies: fn(&World, AssetId, &mut Vec<AssetId>) -> Result<(), AssetError>,
    /// Replace the buffer with the catalog assets that declare a dependency on
    /// an asset id.
    dependents: fn(&World, AssetId, &mut Vec<AssetId>) -> Result<(), AssetError>,
    /// Load every asset carrying a label, answering with the group handle.
    load_label: fn(&World, &str) -> Result<u64, AssetError>,
    /// Load every asset carrying a label at critical priority, pinned.
    preload_label: fn(&World, &str) -> Result<u64, AssetError>,
    /// Load every asset in a content group, answering with the group handle.
    load_group: fn(&World, u32) -> Result<u64, AssetError>,
    /// Unload every cached asset carrying a label, answering how many went.
    unload_label: fn(&World, &str) -> Result<usize, AssetError>,
    /// A group handle's total, loaded and failed asset counts.
    group_counts: CountGroup,
    /// Whether any asset of a group handle failed to load.
    group_has_failed: fn(u64) -> Result<bool, AssetError>,
    /// How many detailed errors a group handle carries.
    group_error_count: fn(u64) -> Result<usize, AssetError>,
    /// Replace the buffer with one of a group handle's error messages,
    /// answering with the id of the asset that failed.
    group_error: fn(u64, usize, &mut String) -> Result<AssetId, AssetError>,
    /// Forget a group handle, releasing every asset reference it held.
    dispose_group: fn(u64) -> Result<(), AssetError>,
}

impl AssetSeam {
    /// A seam that reaches nothing: every entry fails with
    /// [`AssetError::Unavailable`].
    ///
    /// This is what a build without the `assets` feature defaults to. Such an
    /// image has no handle table of its own to point at, and until a host
    /// installs its seam through
    /// [`with_assets`](super::ScriptSeams::with_assets) there is no other table
    /// to reach either. A script that asks anyway gets a failure it can act on
    /// rather than a panic or a handle that stands for nothing.
    pub fn unavailable() -> Self {
        Self {
            spawn_node: |_, _, _| Err(StatusCode::NotReady),
            load_id: |_, _| Err(AssetError::Unavailable),
            get_loaded: |_, _, _| Err(AssetError::Unavailable),
            resolve_key: |_, _| Err(AssetError::Unavailable),
            type_compatible: |_, _, _| Err(AssetError::Unavailable),
            reload: |_, _, _| Err(AssetError::Unavailable),
            resident_count: |_, _| Err(AssetError::Unavailable),
            add_catalog: |_, _| Err(AssetError::Unavailable),
            asset_id: |_| Err(AssetError::Unavailable),
            state: |_| Err(AssetError::Unavailable),
            progress: |_| Err(AssetError::Unavailable),
            error_message: |_, _| Err(AssetError::Unavailable),
            add_ref: |_| Err(AssetError::Unavailable),
            release: |_| Err(AssetError::Unavailable),
            binary_bytes: |_, _| Err(AssetError::Unavailable),
            text: |_, _| Err(AssetError::Unavailable),
            type_name: |_, _, _| Err(AssetError::Unavailable),
            path: |_, _, _| Err(AssetError::Unavailable),
            raw_bytes: |_, _, _| Err(AssetError::Unavailable),
            with_loaded: |_, _| Err(AssetError::Unavailable),
            store_loader_handle: |_, _| Err(AssetError::Unavailable),
            adopt_loader_handle: |_| Err(AssetError::Unavailable),
            dependencies: |_, _, _| Err(AssetError::Unavailable),
            dependents: |_, _, _| Err(AssetError::Unavailable),
            load_label: |_, _| Err(AssetError::Unavailable),
            preload_label: |_, _| Err(AssetError::Unavailable),
            load_group: |_, _| Err(AssetError::Unavailable),
            unload_label: |_, _| Err(AssetError::Unavailable),
            group_counts: |_| Err(AssetError::Unavailable),
            group_has_failed: |_| Err(AssetError::Unavailable),
            group_error_count: |_| Err(AssetError::Unavailable),
            group_error: |_, _, _| Err(AssetError::Unavailable),
            dispose_group: |_| Err(AssetError::Unavailable),
        }
    }

    /// The seam for the image that owns the table: every entry points at this
    /// crate's own copy of `acacia_scripting_core::assets`.
    ///
    /// The host builds its seams here, so the pointers it hands a plugin name
    /// the host's table. Built in the host image the calls are ordinary local
    /// ones, so the host path costs an indirect jump and nothing else.
    #[cfg(feature = "assets")]
    pub fn local() -> Self {
        Self {
            spawn_node: acacia_scripting_ffi::script_spawn::enqueue_node_asset,
            with_loaded: |handle, visit| with_loaded_asset(handle, visit).map_err(flatten),
            store_loader_handle: |handle, slot| match store_loader_handle(handle, slot).map_err(flatten)? {
                true => Ok(()),
                false => Err(AssetError::WrongType),
            },
            adopt_loader_handle: |handle| {
                handle
                    .downcast_ref::<acacia_loader::UntypedHandle>()
                    .map(|handle| alloc_asset_handle(handle.clone()))
                    .ok_or(AssetError::WrongType)
            },
            load_id: |world, id| load_by_id(world, id).map_err(flatten),
            get_loaded: |world, id, expected| {
                get_loaded_by_id(world, id, |actual| {
                    acacia_scripting_ffi::ffi::asset::catalog_type_matches_type_name(actual, expected)
                })
                .map_err(flatten)
            },
            resolve_key: |world, key| id_for_key(world, key).map_err(flatten),
            type_compatible: |world, id, expected| {
                let actual = type_name_for_id(world, id).map_err(flatten)?;
                Ok(acacia_scripting_ffi::ffi::asset::catalog_type_matches_type_name(
                    &actual, expected,
                ))
            },
            reload: |world, id, bytes| reload_from_bytes(world, id, bytes).map_err(flatten),
            resident_count: |world, type_name| resident_count(world, type_name).map_err(flatten),
            add_catalog: |world, data| {
                if data.is_empty() {
                    return Err(AssetError::InvalidCatalog);
                }
                let catalog = acacia_loader::binary_catalog::BinaryCatalog::from_bytes(data)
                    .map_err(|_| AssetError::InvalidCatalog)?;
                let mut server = world
                    .resources()
                    .borrow_mut::<acacia_loader::AssetServer>()
                    .ok_or(AssetError::NoAssetServer)?;
                server.add_catalog(catalog);
                Ok(())
            },
            asset_id: |handle| handle_asset_id(handle).map_err(flatten),
            state: |handle| handle_state(handle).map_err(flatten),
            progress: |handle| handle_progress(handle).map_err(flatten),
            error_message: |handle, out| match handle_error_message(handle).map_err(flatten)? {
                Some(message) => {
                    out.clear();
                    out.push_str(&message);
                    Ok(true)
                }
                None => Ok(false),
            },
            add_ref: |handle| add_asset_ref(handle).map_err(flatten),
            release: |handle| release_asset_handle(handle).map_err(flatten),
            binary_bytes: |handle, out| {
                let asset = binary_asset(handle).map_err(flatten)?;
                out.clear();
                out.extend_from_slice(asset.bytes());
                Ok(())
            },
            text: |handle, out| {
                let asset = text_asset(handle).map_err(flatten)?;
                out.clear();
                out.push_str(asset.text());
                Ok(())
            },
            type_name: |world, id, out| {
                let name = type_name_for_id(world, id).map_err(flatten)?;
                out.clear();
                out.push_str(&name);
                Ok(())
            },
            path: |world, id, out| {
                let path = asset_path(world, id).map_err(flatten)?;
                out.clear();
                out.push_str(&path);
                Ok(())
            },
            raw_bytes: |world, id, out| {
                let bytes = raw_bytes(world, id).map_err(flatten)?;
                out.clear();
                out.extend_from_slice(&bytes);
                Ok(())
            },
            dependencies: |world, id, out| {
                out.clear();
                for index in 0..dependency_count(world, id).map_err(flatten)? {
                    out.push(dependency_at(world, id, index).map_err(flatten)?);
                }
                Ok(())
            },
            dependents: |world, id, out| {
                out.clear();
                for index in 0..dependent_count(world, id).map_err(flatten)? {
                    out.push(dependent_at(world, id, index).map_err(flatten)?);
                }
                Ok(())
            },
            load_label: |world, label| load_label(world, label).map_err(flatten),
            preload_label: |world, label| preload_label(world, label).map_err(flatten),
            load_group: |world, group| load_group(world, acacia_loader::catalog::GroupId(group)).map_err(flatten),
            unload_label: |world, label| unload_label(world, label).map_err(flatten),
            group_counts: |handle| {
                Ok((
                    group_total_count(handle).map_err(flatten)?,
                    group_loaded_count(handle).map_err(flatten)?,
                    group_failed_count(handle).map_err(flatten)?,
                ))
            },
            group_has_failed: |handle| group_has_failed(handle).map_err(flatten),
            group_error_count: |handle| group_error_count(handle).map_err(flatten),
            group_error: |handle, index, out| {
                let (id, message) = group_error_at(handle, index).map_err(flatten)?;
                out.clear();
                out.push_str(&message);
                Ok(id)
            },
            dispose_group: |handle| dispose_group(handle).map_err(flatten),
        }
    }

    /// Load the asset with the stable id `id`, answering with the handle that
    /// stands for it.
    pub fn load_id(&self, world: &World, id: AssetId) -> Result<u64, AssetError> {
        (self.load_id)(world, id)
    }

    /// Return a handle for an already loaded asset whose type matches
    /// `expected_type`, without starting a load.
    pub fn get_loaded(&self, world: &World, id: AssetId, expected_type: &str) -> Result<Option<u64>, AssetError> {
        (self.get_loaded)(world, id, expected_type)
    }

    /// Resolve a catalog key to its stable asset id without loading.
    pub fn resolve_key(&self, world: &World, key: &str) -> Result<AssetId, AssetError> {
        (self.resolve_key)(world, key)
    }

    /// Whether `id`'s catalog type satisfies `expected_type`.
    pub fn type_compatible(&self, world: &World, id: AssetId, expected_type: &str) -> Result<bool, AssetError> {
        (self.type_compatible)(world, id, expected_type)
    }

    /// Reload an already tracked asset from raw bytes.
    pub fn reload(&self, world: &World, id: AssetId, bytes: &[u8]) -> Result<(), AssetError> {
        (self.reload)(world, id, bytes)
    }

    /// Count resident assets recorded under `type_name`.
    pub fn resident_count(&self, world: &World, type_name: &str) -> Result<usize, AssetError> {
        (self.resident_count)(world, type_name)
    }

    /// Decode and add a binary catalog to the world's asset server.
    pub fn add_catalog(&self, world: &World, data: &[u8]) -> Result<(), AssetError> {
        (self.add_catalog)(world, data)
    }

    /// The stable asset id `handle` stands for.
    pub fn asset_id(&self, handle: u64) -> Result<AssetId, AssetError> {
        (self.asset_id)(handle)
    }

    /// How far along the asset `handle` stands for is.
    pub fn state(&self, handle: u64) -> Result<AssetState, AssetError> {
        (self.state)(handle)
    }

    /// The fraction of `handle` that has arrived, from 0.0 to 1.0. An asset is
    /// all or nothing; a group reports the fraction of its members that landed.
    pub fn progress(&self, handle: u64) -> Result<f32, AssetError> {
        (self.progress)(handle)
    }

    /// Put the load error `handle` carries into `out`, answering whether it
    /// carries one at all.
    ///
    /// `Ok(true)` means `out` now holds exactly the message. `Ok(false)` means
    /// the handle carries no error and `out` was not touched, so a caller that
    /// keeps one buffer across handles sees the previous contents rather than an
    /// empty string - check the answer, not the buffer.
    pub fn error_message(&self, handle: u64, out: &mut String) -> Result<bool, AssetError> {
        (self.error_message)(handle, out)
    }

    /// Take one more script reference to `handle`.
    pub fn add_ref(&self, handle: u64) -> Result<(), AssetError> {
        (self.add_ref)(handle)
    }

    /// Drop one script reference to `handle`, forgetting it at zero.
    pub fn release(&self, handle: u64) -> Result<(), AssetError> {
        (self.release)(handle)
    }

    /// Replace `out` with the bytes of the loaded binary asset `handle` stands
    /// for.
    pub fn binary_bytes(&self, handle: u64, out: &mut Vec<u8>) -> Result<(), AssetError> {
        (self.binary_bytes)(handle, out)
    }

    /// Replace `out` with the loaded text asset `handle` stands for.
    pub fn text(&self, handle: u64, out: &mut String) -> Result<(), AssetError> {
        (self.text)(handle, out)
    }

    /// Replace `out` with the catalog type name recorded for `id`.
    pub fn type_name(&self, world: &World, id: AssetId, out: &mut String) -> Result<(), AssetError> {
        (self.type_name)(world, id, out)
    }

    /// Replace `out` with the first catalog key recorded for `id`.
    pub fn path(&self, world: &World, id: AssetId, out: &mut String) -> Result<(), AssetError> {
        (self.path)(world, id, out)
    }

    /// Replace `out` with the bytes `id` is stored as, read from its provider
    /// without a load or a handle.
    pub fn raw_bytes(&self, world: &World, id: AssetId, out: &mut Vec<u8>) -> Result<(), AssetError> {
        (self.raw_bytes)(world, id, out)
    }
}

impl Default for AssetSeam {
    /// The seam an image builds for itself: [`local`](Self::local) where there
    /// is a table to point at, [`unavailable`](Self::unavailable) where there is
    /// not.
    fn default() -> Self {
        #[cfg(feature = "assets")]
        {
            Self::local()
        }
        #[cfg(not(feature = "assets"))]
        {
            Self::unavailable()
        }
    }
}

impl super::World {
    /// Reserve a loaded node asset's root and enqueue its complete hierarchy.
    /// Components become visible after this exclusive callback's flush barrier.
    ///
    /// Until then the returned root is pending: commands aimed at it queue
    /// behind the spawn, and reads see it unspawned, with no components or
    /// children.
    pub fn spawn(
        ctx: &mut super::ScriptCtx<'_>,
        asset: &AssetHandle<NodeAsset>,
        options: SpawnOptions,
    ) -> Result<Entity, StatusCode> {
        if let Some(view) = ctx.declared_view() {
            view.structural_violation("World::spawn", super::INSTANTIATE_GUIDANCE);
        }
        if !ctx.seams().commands().is_deferred() {
            return Err(StatusCode::InvalidArgument);
        }
        asset.spawn_node(ctx.world_ref(), options)
    }
}
