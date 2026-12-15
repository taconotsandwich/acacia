use super::options::{FfiAudioPlayOptions, ResolvedPlayOptions, marker_positions, resolve_play_options};
use super::preset::PresetInput;
use super::status_from_audio_error;
use crate::ffi_types::{
    FfiAudioAmbisonicOptions, FfiAudioAttenuationPoint, FfiAudioConcurrencyOptions, FfiAudioMixMatrix, FfiAudioPreset,
};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::value;
use acacia_audio_core::{AudioError, AudioMemory, ChannelMixMatrix, ConcurrencyOptions};
use acacia_audio_mixer::state::options::AudioPlacement;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{self, In};
use acacia_scripting_core::error_buffer::report;

/// Common FFI playback settings passed beside generator-specific play arguments.
pub(super) struct Playback<'a> {
    pub(super) options: In<'a, FfiAudioPlayOptions>,
    pub(super) spatializer_ptr: *const u8,
    pub(super) spatializer_len: u32,
    pub(super) preset: In<'a, FfiAudioPreset>,
    pub(super) markers_ptr: *const f32,
    pub(super) markers_len: u32,
    pub(super) concurrency: In<'a, FfiAudioConcurrencyOptions>,
    pub(super) mix_matrix: In<'a, FfiAudioMixMatrix>,
    pub(super) ambisonic: In<'a, FfiAudioAmbisonicOptions>,
    pub(super) curve_ptr: *const FfiAudioAttenuationPoint,
    pub(super) curve_len: u32,
}

/// Validated playback inputs borrowed from caller FFI buffers prior to world locking.
pub(super) struct PreparedPlayback<'a> {
    pub(super) options: In<'a, FfiAudioPlayOptions>,
    pub(super) spatializer: &'a [u8],
    pub(super) preset: Option<PresetInput<'a>>,
    pub(super) markers: &'a [f32],
    pub(super) concurrency: ConcurrencyOptions,
    pub(super) mix_matrix: Option<ChannelMixMatrix>,
    pub(super) ambisonic: In<'a, FfiAudioAmbisonicOptions>,
    pub(super) curve: &'a [FfiAudioAttenuationPoint],
}

impl<'a> Playback<'a> {
    /// Validate caller pointers and slices before entering the audio state lock.
    ///
    /// # Safety
    ///
    /// Caller upholds the slice and nested array contracts documented on the play FFI exports.
    pub(super) unsafe fn prepare(self) -> Result<PreparedPlayback<'a>, StatusCode> {
        // SAFETY: caller upholds spatializer slice readability contract.
        let spatializer = unsafe { abi::slice(self.spatializer_ptr, self.spatializer_len) }
            .map_err(|err| report("spatializer_ptr", err))?;
        // SAFETY: caller upholds nested preset array readability contract.
        let preset = unsafe { super::preset::optional(self.preset) }?;
        // SAFETY: caller upholds marker float slice readability contract.
        let markers = unsafe { marker_positions(self.markers_ptr, self.markers_len) }?;
        // SAFETY: caller upholds concurrency group array readability contract.
        let concurrency =
            unsafe { super::concurrency::resolve_options(self.concurrency) }.map_err(status_from_audio_error)?;
        // SAFETY: caller upholds mix matrix gain readability contract.
        let mix_matrix = unsafe { crate::conversions::channels::resolve_matrix(self.mix_matrix) }
            .map_err(status_from_audio_error)?;
        // SAFETY: caller upholds attenuation curve point slice readability contract.
        let curve = unsafe { super::attenuation::curve(self.curve_ptr, self.curve_len) }?;
        Ok(PreparedPlayback {
            options: self.options,
            spatializer,
            preset,
            markers,
            concurrency,
            mix_matrix,
            ambisonic: self.ambisonic,
            curve,
        })
    }
}

impl PreparedPlayback<'_> {
    /// Resolve prepared inputs into mixer play options, optionally assigning `placement`.
    pub(super) fn into_options(
        self,
        placement: Option<AudioPlacement>,
        memory: &AudioMemory,
    ) -> Result<ResolvedPlayOptions, AudioError> {
        let mut options = resolve_play_options(
            self.options,
            self.spatializer,
            self.preset,
            self.markers,
            self.concurrency,
            self.mix_matrix,
            self.ambisonic,
            self.curve,
            None,
            placement.is_some(),
            memory,
        )?;
        options.placement = placement;
        Ok(options)
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub(super) fn resolve_placement_at(
    dimension: u8,
    x: f32,
    y: f32,
    z: f32,
    error_reason: &'static str,
) -> Result<AudioPlacement, StatusCode> {
    let _ = (x, y, z);
    match dimension {
        #[cfg(feature = "dimension-2d")]
        2 => Ok(AudioPlacement::At2D(glam::Vec2::new(x, y))),
        #[cfg(feature = "dimension-3d")]
        3 => Ok(AudioPlacement::At3D(glam::Vec3::new(x, y, z))),
        _ => Err(value::invalid(error_reason)),
    }
}
