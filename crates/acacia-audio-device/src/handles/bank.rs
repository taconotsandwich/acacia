//! The script calls of one audio bank, `AudioBank`.

use std::path::Path;

use acacia_audio_bank::engine::load_clip_bytes;
use acacia_audio_bank::{AudioBank, AudioBankAssetKind, AudioBankInfo, AudioBankLoadOptions, AudioBanksInternal};
use acacia_audio_codec::stream::source::StreamSource;
use acacia_audio_core::AudioError;
use acacia_core::Asset;
use acacia_loader::Handle;
use acacia_script_host::ctx::{AssetHandle, ScriptCtx};

use super::sealed::Sealed;
use crate::engine::access::{loader_handle, read_audio, script_handle, write_audio};
use crate::{AudioBankAsset, AudioBankLease};

fn info<R>(bank: AudioBank, ctx: &ScriptCtx<'_>, read: impl FnOnce(AudioBankInfo) -> R) -> Result<R, AudioError> {
    read_audio(ctx, |state| state.banks().info(bank).map(read))
}

impl Sealed for AudioBank {}

/// The script calls of an [`AudioBank`], the Rust twins of the members of C#
/// `AudioBank`. A handle of a bank that is gone answers an error.
///
/// Declared-access scripts declare `resource_read(Audio)` for the calls that
/// take `&ScriptCtx` and `resource_write(Audio)` for the rest.
pub trait AudioBankScriptExt: Sealed {
    /// The name the bank was created under.
    fn name(&self, ctx: &ScriptCtx<'_>) -> Result<String, AudioError>;

    /// How many assets the bank holds.
    fn asset_count(&self, ctx: &ScriptCtx<'_>) -> Result<usize, AudioError>;

    /// How many leases keep the bank loaded.
    fn residency_leases(&self, ctx: &ScriptCtx<'_>) -> Result<u32, AudioError>;

    /// Whether the bank unloads once its last lease drops.
    fn unloading(&self, ctx: &ScriptCtx<'_>) -> Result<bool, AudioError>;

    /// Whether the bank is protected from trimming.
    fn pinned(&self, ctx: &ScriptCtx<'_>) -> Result<bool, AudioError>;

    /// Protect the bank from trimming, or allow it. An explicit
    /// [`unload`](Self::unload) still succeeds.
    fn set_pinned(&self, ctx: &mut ScriptCtx<'_>, pinned: bool) -> Result<(), AudioError>;

    /// The names of every asset in the bank.
    fn asset_names(&self, ctx: &ScriptCtx<'_>) -> Result<Vec<String>, AudioError>;

    /// The kind of the asset called `name`.
    fn asset_kind(&self, ctx: &ScriptCtx<'_>, name: &str) -> Result<AudioBankAssetKind, AudioError>;

    /// The reference that names the asset in a runtime-authored definition.
    fn asset_reference(&self, ctx: &ScriptCtx<'_>, name: &str) -> Result<String, AudioError>;

    /// A handle to the loaded asset called `name`. Reloading the asset does not
    /// change the version the bank holds.
    fn asset<T: Asset>(&self, ctx: &ScriptCtx<'_>, name: &str) -> Result<AssetHandle<T>, AudioError>;

    /// Hold the loaded version of `asset` in the bank under `name`.
    fn insert<T: Asset>(&self, ctx: &mut ScriptCtx<'_>, name: &str, asset: &AssetHandle<T>) -> Result<(), AudioError>
    where
        for<'a> AudioBankAsset: TryFrom<&'a Handle<T>, Error = AudioError>;

    /// Drop the asset called `name` from the bank.
    fn remove_asset(&self, ctx: &mut ScriptCtx<'_>, name: &str) -> Result<(), AudioError>;

    /// Decode the audio file at `path` into the bank, or keep the path for a
    /// streaming clip. Needs a local file system.
    fn load_clip(
        &self,
        ctx: &mut ScriptCtx<'_>,
        name: &str,
        path: &str,
        options: AudioBankLoadOptions,
    ) -> Result<(), AudioError>;

    /// Copy encoded audio into the bank once the budget has room, then decode
    /// it or keep it for streaming.
    fn load_clip_bytes(
        &self,
        ctx: &mut ScriptCtx<'_>,
        name: &str,
        encoded: &[u8],
        options: AudioBankLoadOptions,
    ) -> Result<(), AudioError>;

    /// Keep every asset of the bank until the lease drops, across a pending
    /// unload too.
    fn retain(&self, ctx: &ScriptCtx<'_>) -> Result<AudioBankLease, AudioError>;

    /// Unload the bank once its last lease drops. Clips already taken from it
    /// and playing voices stay valid.
    fn unload(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), AudioError>;
}

impl AudioBankScriptExt for AudioBank {
    fn name(&self, ctx: &ScriptCtx<'_>) -> Result<String, AudioError> {
        info(*self, ctx, |info| info.name)
    }

    fn asset_count(&self, ctx: &ScriptCtx<'_>) -> Result<usize, AudioError> {
        info(*self, ctx, |info| info.asset_count)
    }

    fn residency_leases(&self, ctx: &ScriptCtx<'_>) -> Result<u32, AudioError> {
        info(*self, ctx, |info| info.residency_leases)
    }

    fn unloading(&self, ctx: &ScriptCtx<'_>) -> Result<bool, AudioError> {
        info(*self, ctx, |info| info.unloading)
    }

    fn pinned(&self, ctx: &ScriptCtx<'_>) -> Result<bool, AudioError> {
        info(*self, ctx, |info| info.pinned)
    }

    fn set_pinned(&self, ctx: &mut ScriptCtx<'_>, pinned: bool) -> Result<(), AudioError> {
        write_audio(ctx, |state| state.banks().set_pinned(*self, pinned))
    }

    fn asset_names(&self, ctx: &ScriptCtx<'_>) -> Result<Vec<String>, AudioError> {
        read_audio(ctx, |state| state.banks().asset_names(*self))
    }

    fn asset_kind(&self, ctx: &ScriptCtx<'_>, name: &str) -> Result<AudioBankAssetKind, AudioError> {
        read_audio(ctx, |state| state.banks().asset_kind(*self, name))
    }

    fn asset_reference(&self, ctx: &ScriptCtx<'_>, name: &str) -> Result<String, AudioError> {
        read_audio(ctx, |state| state.banks().asset_reference(*self, name))
    }

    fn asset<T: Asset>(&self, ctx: &ScriptCtx<'_>, name: &str) -> Result<AssetHandle<T>, AudioError> {
        let asset: Handle<T> = read_audio(ctx, |state| state.banks().asset(*self, name))?;
        script_handle(ctx, &asset, "bank asset")
    }

    fn insert<T: Asset>(&self, ctx: &mut ScriptCtx<'_>, name: &str, asset: &AssetHandle<T>) -> Result<(), AudioError>
    where
        for<'a> AudioBankAsset: TryFrom<&'a Handle<T>, Error = AudioError>,
    {
        let asset = AudioBankAsset::try_from(&loader_handle(asset, "bank asset")?)?;
        write_audio(ctx, |state| state.banks().insert(*self, name, asset))
    }

    fn remove_asset(&self, ctx: &mut ScriptCtx<'_>, name: &str) -> Result<(), AudioError> {
        write_audio(ctx, |state| state.banks().remove_asset(*self, name))
    }

    fn load_clip(
        &self,
        ctx: &mut ScriptCtx<'_>,
        name: &str,
        path: &str,
        options: AudioBankLoadOptions,
    ) -> Result<(), AudioError> {
        write_audio(ctx, |state| {
            state
                .banks()
                .load_clip(*self, name, StreamSource::Path(Path::new(path).into()), options)
        })
    }

    fn load_clip_bytes(
        &self,
        ctx: &mut ScriptCtx<'_>,
        name: &str,
        encoded: &[u8],
        options: AudioBankLoadOptions,
    ) -> Result<(), AudioError> {
        write_audio(ctx, |state| {
            load_clip_bytes(state.banks(), *self, name, encoded, options)
        })
    }

    fn retain(&self, ctx: &ScriptCtx<'_>) -> Result<AudioBankLease, AudioError> {
        read_audio(ctx, |state| state.banks().retain(*self))
    }

    fn unload(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), AudioError> {
        write_audio(ctx, |state| state.banks().unload(*self))
    }
}
