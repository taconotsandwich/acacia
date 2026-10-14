use crate::{TweenError, TweenOutcome, TweenValue, TweenValueKind};
use acacia_ecs::World;

#[cfg(feature = "audio")]
mod audio;

/// Concrete resource identities are runtime bindings; serialized definitions
/// refer to them through symbolic target names.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum AdapterTarget {
    AudioVolume { voice: u32 },
    AudioPitch { voice: u32 },
}

#[derive(Debug)]
pub(crate) enum ResolvedAdapter {
    #[cfg(feature = "audio")]
    Audio(audio::AudioTarget),
}

impl ResolvedAdapter {
    pub(crate) fn new(
        world: &World,
        target: &AdapterTarget,
        kind: TweenValueKind,
    ) -> Result<Self, TweenError> {
        match target {
            AdapterTarget::AudioVolume { .. } | AdapterTarget::AudioPitch { .. } => {
                #[cfg(feature = "audio")]
                {
                    audio::AudioTarget::resolve(world, target, kind).map(Self::Audio)
                }
                #[cfg(not(feature = "audio"))]
                {
                    let _ = (world, kind);
                    Err(TweenError::MissingBinding)
                }
            }
        }
    }

    pub(crate) fn read(&self, world: &World) -> Result<TweenValue, TweenOutcome> {
        match self {
            #[cfg(feature = "audio")]
            Self::Audio(target) => target.read(world),
            #[cfg(not(feature = "audio"))]
            _ => {
                let _ = world;
                unreachable!("no adapter feature is installed")
            }
        }
    }

    pub(crate) fn accepts(&self, value: TweenValue) -> bool {
        match self {
            #[cfg(feature = "audio")]
            Self::Audio(target) => target.accepts(value),
            #[cfg(not(feature = "audio"))]
            _ => {
                let _ = value;
                unreachable!("no adapter feature is installed")
            }
        }
    }

    pub(crate) fn write(&self, world: &mut World, value: TweenValue) -> Result<(), TweenOutcome> {
        match self {
            #[cfg(feature = "audio")]
            Self::Audio(target) => target.write(world, value),
            #[cfg(not(feature = "audio"))]
            _ => {
                let _ = (world, value);
                unreachable!("no adapter feature is installed")
            }
        }
    }
}
