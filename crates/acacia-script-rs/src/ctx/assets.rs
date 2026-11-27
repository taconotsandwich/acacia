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
//! The seam names the fourteen *operations* rather than forwarding an
//! `AssetOpError` or a `HandleState`, for the reason
//! [`CommandSeam`](super::CommandSeam) names the five verbs rather than
//! forwarding a `CoreCommand`: both of those types come from `acacia-loader`,
//! which `acacia-scripting-core` links only under its `assets` feature, and the
//! two images do not agree on that feature set. What crosses instead is the
//! flat [`AssetError`] and the mirrored [`AssetState`], neither of which has a
//! feature to disagree about.
//!
//! # Why owned buffers cross as out-parameters
//!
//! Six entries answer with text or bytes, and none of them returns an owned
//! `String` or `Vec<u8>`. The answer would be allocated in the image that owns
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

use acacia_core::AssetId;
use acacia_ecs::{Entity, World};
use acacia_scripting_core::StatusCode;
pub use acacia_scripting_core::spawn::{SpawnOptions, SpawnPlacement};

/// The catalog marker used to load reusable node assets from a script plugin.
#[derive(Debug)]
pub struct NodeAsset;
impl acacia_core::Resource for NodeAsset {}
impl acacia_core::Asset for NodeAsset {
    const TYPE_NAME: &'static str = "acacia.node.nodeasset";
}

#[cfg(feature = "assets")]
use acacia_loader::HandleState;
#[cfg(feature = "assets")]
use acacia_scripting_core::assets::{
    AssetOpError, add_asset_ref, asset_path, binary_asset, handle_error_message, handle_progress,
    handle_state, load_by_id, load_by_key, raw_bytes, release_asset_handle, text_asset,
    type_name_for_id, with_loaded_asset,
};

mod ctx_api;
mod data;
mod handle;

pub use data::DataError;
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetError {
    /// No host installed an asset seam, so this build cannot reach the table.
    Unavailable,
    /// The world holds no asset server, so nothing can be loaded or resolved.
    NoAssetServer,
    /// No live entry stands for the handle passed.
    InvalidHandle,
    /// The handle was already released, or one more reference would overflow
    /// its count.
    HandleReleased,
    /// The catalog knows no asset under the id or key passed.
    AssetIdNotFound,
    /// The handle is live but holds no loaded asset of the type asked for:
    /// either the load has not finished or the asset is of another type.
    NotLoaded,
    /// The loader refused the load.
    LoadFailed,
    /// The catalog knows the id, but files it under another asset type than the
    /// one asked for.
    ///
    /// Checked before loading by [`ScriptCtx::load_asset_by_id`](super::ScriptCtx::load_asset_by_id)
    /// against the catalog's type name. [`AssetHandle::with_loaded`] also raises
    /// this when the payload's Rust type identity differs from the requested type.
    /// It sits last to preserve the existing discriminants.
    WrongType,
}

/// How far along the asset a handle stands for is.
///
/// A mirror of `acacia_loader::HandleState`, discriminant for discriminant.
/// `acacia-loader` sits behind `acacia-scripting-core`'s `assets` feature, which
/// the host and a plugin do not agree on, so the real enum cannot cross
/// [`AssetSeam`]; this one has no dependency to disagree about. The two are
/// pinned together by an executed test over every variant.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetState {
    /// The load has not started.
    NotLoaded = 0,
    /// The load is in flight.
    Loading = 1,
    /// The asset is resident and readable.
    Loaded = 2,
    /// The load ran and failed; the handle carries the message.
    Failed = 3,
    /// Nothing the catalog knows answers to this asset's id.
    Missing = 4,
}

/// The one place an `AssetOpError` becomes the code that crosses the seam.
///
/// No entry on this seam takes group-table or index arguments, so a script
/// cannot distinguish those errors from an invalid asset handle. They all
/// collapse onto [`AssetError::InvalidHandle`]. The payloads go the same
/// way: a missing asset's id or key is the one the caller just passed, the
/// type name in `NotLoaded` is fixed per entry, and the loader error in `Load`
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
        AssetOpError::AssetIdNotFound(_) | AssetOpError::AssetKeyNotFound(_) => {
            AssetError::AssetIdNotFound
        }
        AssetOpError::NotLoaded(_) => AssetError::NotLoaded,
        AssetOpError::Load(_) => AssetError::LoadFailed,
    }
}

/// The one place a `HandleState` becomes the state that crosses the seam.
///
/// Exhaustive on purpose: a new loader state fails to compile here until the
/// mirror grows its counterpart.
#[cfg(feature = "assets")]
fn mirror_state(state: HandleState) -> AssetState {
    match state {
        HandleState::NotLoaded => AssetState::NotLoaded,
        HandleState::Loading => AssetState::Loading,
        HandleState::Loaded => AssetState::Loaded,
        HandleState::Failed => AssetState::Failed,
        HandleState::Missing => AssetState::Missing,
    }
}

type VisitLoadedAsset = fn(u64, &mut dyn FnMut(&dyn Any)) -> Result<(), AssetError>;

/// The asset operations a [`ScriptCtx`](super::ScriptCtx) issues, as pointers
/// into the image that owns the asset handle table.
///
/// One is carried by every [`ScriptSeams`](super::ScriptSeams), so a context
/// always has one and a plugin author cannot forget to install it. Its layout
/// and the meaning of each entry are part of the script plugin contract, like
/// the rest of the seams a `ScriptCtx` points at, so changing either bumps
/// [`SCRIPT_ABI_REVISION`](crate::registry::records::SCRIPT_ABI_REVISION).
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
    /// Load the asset filed under a catalog key, answering with its handle.
    load_key: fn(&World, &str) -> Result<u64, AssetError>,
    /// Load the asset with a stable id, answering with its handle.
    load_id: fn(&World, AssetId) -> Result<u64, AssetError>,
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
            load_key: |_, _| Err(AssetError::Unavailable),
            load_id: |_, _| Err(AssetError::Unavailable),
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
            load_key: |world, key| load_by_key(world, key).map_err(flatten),
            load_id: |world, id| load_by_id(world, id).map_err(flatten),
            state: |handle| handle_state(handle).map(mirror_state).map_err(flatten),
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
                out.extend_from_slice(&asset.bytes);
                Ok(())
            },
            text: |handle, out| {
                let asset = text_asset(handle).map_err(flatten)?;
                out.clear();
                out.push_str(&asset.text);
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
        }
    }

    /// Load the asset the catalog files under `key`, answering with the handle
    /// that stands for it.
    pub fn load_key(&self, world: &World, key: &str) -> Result<u64, AssetError> {
        (self.load_key)(world, key)
    }

    /// Load the asset with the stable id `id`, answering with the handle that
    /// stands for it.
    pub fn load_id(&self, world: &World, id: AssetId) -> Result<u64, AssetError> {
        (self.load_id)(world, id)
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
    pub fn type_name(
        &self,
        world: &World,
        id: AssetId,
        out: &mut String,
    ) -> Result<(), AssetError> {
        (self.type_name)(world, id, out)
    }

    /// Replace `out` with the first catalog key recorded for `id`.
    pub fn path(&self, world: &World, id: AssetId, out: &mut String) -> Result<(), AssetError> {
        (self.path)(world, id, out)
    }

    /// Replace `out` with the bytes `id` is stored as, read from its provider
    /// without a load or a handle.
    pub fn raw_bytes(
        &self,
        world: &World,
        id: AssetId,
        out: &mut Vec<u8>,
    ) -> Result<(), AssetError> {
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

impl super::ScriptCtx<'_> {
    /// Reserve a loaded asset's root and enqueue its complete hierarchy.
    /// Components become visible after this exclusive callback's flush barrier.
    ///
    /// Until then the returned root is pending: commands aimed at it queue
    /// behind the spawn, and reads see it unspawned, with no components or
    /// children.
    pub fn spawn_node(
        &mut self,
        asset: &AssetHandle<NodeAsset>,
        options: SpawnOptions,
    ) -> Result<Entity, StatusCode> {
        if let Some(view) = self.declared_view() {
            view.structural_violation("spawn_node", super::INSTANTIATE_GUIDANCE);
        }
        if !self.seams().commands().is_deferred() {
            return Err(StatusCode::InvalidArgument);
        }
        asset.spawn_node(self.world_ref(), options)
    }
}
