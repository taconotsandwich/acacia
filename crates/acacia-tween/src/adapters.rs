use crate::{TweenError, TweenOutcome, TweenValue, TweenValueKind};
use acacia_ecs::World;

#[cfg(feature = "audio")]
mod audio;
#[cfg(any(feature = "camera-2d", feature = "camera-3d"))]
mod camera;

/// Concrete resource identities are runtime bindings; serialized definitions
/// refer to them through symbolic target names.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum AdapterTarget {
    AudioVolume { voice: u32 },
    AudioPitch { voice: u32 },
    CameraFieldOfView { entity: u64 },
    CameraOrthographicSize { entity: u64 },
}

#[derive(Debug)]
pub(crate) enum ResolvedAdapter {
    #[cfg(feature = "audio")]
    Audio(audio::AudioTarget),
    #[cfg(any(feature = "camera-2d", feature = "camera-3d"))]
    Camera(camera::CameraTarget),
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
            AdapterTarget::CameraFieldOfView { entity }
            | AdapterTarget::CameraOrthographicSize { entity } => {
                #[cfg(any(feature = "camera-2d", feature = "camera-3d"))]
                {
                    camera::CameraTarget::resolve(
                        world,
                        *entity,
                        matches!(target, AdapterTarget::CameraFieldOfView { .. }),
                        kind,
                    )
                    .map(Self::Camera)
                }
                #[cfg(not(any(feature = "camera-2d", feature = "camera-3d")))]
                {
                    let _ = (world, entity, kind);
                    Err(TweenError::MissingBinding)
                }
            }
        }
    }

    pub(crate) fn read(&self, world: &World) -> Result<TweenValue, TweenOutcome> {
        match self {
            #[cfg(feature = "audio")]
            Self::Audio(target) => target.read(world),
            #[cfg(any(feature = "camera-2d", feature = "camera-3d"))]
            Self::Camera(target) => target.read(world),
            #[cfg(not(any(feature = "audio", feature = "camera-2d", feature = "camera-3d")))]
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
            #[cfg(any(feature = "camera-2d", feature = "camera-3d"))]
            Self::Camera(target) => target.accepts(value),
            #[cfg(not(any(feature = "audio", feature = "camera-2d", feature = "camera-3d")))]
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
            #[cfg(any(feature = "camera-2d", feature = "camera-3d"))]
            Self::Camera(target) => target.write(world, value),
            #[cfg(not(any(feature = "audio", feature = "camera-2d", feature = "camera-3d")))]
            _ => {
                let _ = (world, value);
                unreachable!("no adapter feature is installed")
            }
        }
    }

    pub(crate) fn entity(&self) -> acacia_core::Entity {
        match self {
            #[cfg(any(feature = "camera-2d", feature = "camera-3d"))]
            Self::Camera(target) => target.entity,
            #[allow(unreachable_patterns)]
            _ => acacia_core::Entity::PLACEHOLDER,
        }
    }

    pub(crate) fn component_range(&self) -> Option<(acacia_core::ComponentTypeId, u64, u64)> {
        match self {
            #[cfg(any(feature = "camera-2d", feature = "camera-3d"))]
            Self::Camera(target) => Some(target.component_range()),
            #[allow(unreachable_patterns)]
            _ => None,
        }
    }

    pub(crate) fn restore_physical_field(&mut self) {
        match self {
            #[cfg(any(feature = "camera-2d", feature = "camera-3d"))]
            Self::Camera(target) => target.restore_physical_field(),
            #[allow(unreachable_patterns)]
            _ => {}
        }
    }
}
