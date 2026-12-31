//! Engine-facing audio traits and plumbing that sit outside the game script API.

pub use acacia_audio_bank::AudioBanksInternal;
pub use acacia_audio_bank::engine::load_clip_bytes;
pub use acacia_audio_core::engine::{AssetReferences, Validate, ValidateAt, clip_data, streaming_encoded_clip};
pub use acacia_audio_device::engine::{AudioState, voice_handle};
pub use acacia_audio_effects::AudioEffectProcessor;
pub use acacia_audio_effects::engine::effect_name;
pub use acacia_audio_io::engine::{monitor_input, monitor_voice};
pub use acacia_audio_midi::engine::{bank_instruments, bank_samples};
pub use acacia_audio_mixer::engine::backend_id;
pub use acacia_audio_mixer_control::control::internal::AudioMixerInternal;
pub use acacia_audio_spatial::engine::REFLECT_SETTINGS_PATH;
pub use acacia_audio_voice::engine::max_lookahead_frames;
pub use acacia_audio_voice::voice::modulation::ModulatorInternal;
