//! The script handles of what plays: [`AudioVoice`], [`AudioBus`] and
//! [`AudioVca`], and the traits that give scripts the calls of the handles
//! other crates define. A handle is a copyable id. Each call takes the script
//! context and runs the call engine code makes on [`AudioState`](crate::AudioState)
//! or on the mixer with the id.

#[cfg(feature = "native-scripts")]
pub mod automation;
#[cfg(feature = "native-scripts")]
pub mod bank;
#[cfg(feature = "native-scripts")]
pub mod bus;
#[cfg(feature = "native-scripts")]
pub mod effect;
pub mod input;
#[cfg(feature = "native-scripts")]
pub mod mixer;
pub mod pcm;
#[cfg(feature = "native-scripts")]
pub mod vca;
pub mod voice;
#[cfg(feature = "native-scripts")]
mod voice_sources;

#[cfg(feature = "native-scripts")]
pub use automation::AudioAutomationScriptExt;
#[cfg(feature = "native-scripts")]
pub use bank::AudioBankScriptExt;
#[cfg(feature = "native-scripts")]
pub use bus::AudioBus;
#[cfg(feature = "native-scripts")]
pub use effect::AudioEffectScriptExt;
pub use input::AudioInputSessionScriptExt;
#[cfg(feature = "native-scripts")]
pub use mixer::AudioMixerScriptExt;
pub use pcm::AudioPcmStreamScriptExt;
#[cfg(feature = "native-scripts")]
pub use vca::AudioVca;
pub use voice::AudioVoice;

/// Keeps the traits here to the types they extend.
mod sealed {
    pub trait Sealed {}
}

#[cfg(all(test, feature = "native-scripts"))]
#[path = "tests/handles/mod.rs"]
mod tests;
