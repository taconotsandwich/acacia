pub use acacia_audio_mixer::config::AudioConfig;
pub use acacia_audio_mixer::config::BusConfig;
pub use acacia_audio_mixer::config::ConcurrencyGroupConfig;
pub use acacia_audio_mixer::config::HapticBusRow;
pub use acacia_audio_mixer::config::MasterConfig;
pub use acacia_audio_mixer::config::RetiredBusConfig;
pub use acacia_audio_mixer::config::SecondaryOutputRow;
pub use acacia_audio_mixer::config::SendConfig;
pub use acacia_audio_mixer::config::SendTap;
pub use acacia_audio_mixer::config::SidechainConfig;
pub use acacia_audio_mixer::config::VcaConfig;
pub use acacia_audio_mixer::config::db_to_linear;

#[cfg(test)]
#[path = "tests/config/mod.rs"]
pub(crate) mod tests;

#[cfg(test)]
use acacia_app::AuthoringSettingsProvider;
#[cfg(test)]
use acacia_app::{SettingsError, SettingsProvider};
#[cfg(test)]
use acacia_binary::{Table, Value};
