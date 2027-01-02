use crate::{TweenError, TweenOutcome};
use acacia_core::engine::EntityBits;
use acacia_ecs::World;
use acacia_value::{Value, ValueShape};

#[cfg(feature = "audio")]
mod audio;
#[cfg(any(feature = "camera-2d", feature = "camera-3d"))]
mod camera;
#[cfg(feature = "material")]
mod material;

/// Concrete resource identities are runtime bindings; serialized definitions
/// refer to them through symbolic target names.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum AdapterTarget {
    Material { entity: u64, key: u64 },
    AudioVolume { voice: u32 },
    AudioPitch { voice: u32 },
    CameraFieldOfView { entity: u64 },
    CameraOrthographicSize { entity: u64 },
}

#[derive(Debug)]
pub(crate) enum ResolvedAdapter {
    #[cfg(feature = "material")]
    Material(material::MaterialTarget),
    #[cfg(feature = "audio")]
    Audio(audio::AudioTarget),
    #[cfg(any(feature = "camera-2d", feature = "camera-3d"))]
    Camera(camera::CameraTarget),
}

impl ResolvedAdapter {
    pub(crate) fn new(world: &World, target: &AdapterTarget, shape: ValueShape) -> Result<Self, TweenError> {
        match target {
            AdapterTarget::Material { entity, key } => {
                #[cfg(feature = "material")]
                {
                    material::MaterialTarget::resolve(world, *entity, *key, shape).map(Self::Material)
                }
                #[cfg(not(feature = "material"))]
                {
                    let _ = (world, entity, key, shape);
                    Err(TweenError::MissingBinding)
                }
            }
            AdapterTarget::AudioVolume { .. } | AdapterTarget::AudioPitch { .. } => {
                #[cfg(feature = "audio")]
                {
                    audio::AudioTarget::resolve(world, target, shape).map(Self::Audio)
                }
                #[cfg(not(feature = "audio"))]
                {
                    let _ = (world, shape);
                    Err(TweenError::MissingBinding)
                }
            }
            AdapterTarget::CameraFieldOfView { entity } | AdapterTarget::CameraOrthographicSize { entity } => {
                #[cfg(any(feature = "camera-2d", feature = "camera-3d"))]
                {
                    camera::CameraTarget::resolve(
                        world,
                        *entity,
                        matches!(target, AdapterTarget::CameraFieldOfView { .. }),
                        shape,
                    )
                    .map(Self::Camera)
                }
                #[cfg(not(any(feature = "camera-2d", feature = "camera-3d")))]
                {
                    let _ = (world, entity, shape);
                    Err(TweenError::MissingBinding)
                }
            }
        }
    }

    pub(crate) fn validate(&self, world: &World) -> Result<(), TweenOutcome> {
        self.read(world).map(|_| ())
    }

    pub(crate) fn read(&self, world: &World) -> Result<Value, TweenOutcome> {
        match self {
            #[cfg(feature = "audio")]
            Self::Audio(target) => target.read(world),
            #[cfg(feature = "material")]
            Self::Material(target) => target.read(world),
            #[cfg(any(feature = "camera-2d", feature = "camera-3d"))]
            Self::Camera(target) => target.read(world),
            #[cfg(not(any(
                feature = "audio",
                feature = "camera-2d",
                feature = "camera-3d",
                feature = "material"
            )))]
            _ => {
                let _ = world;
                unreachable!("no adapter feature is installed")
            }
        }
    }

    pub(crate) fn accepts(&self, value: Value) -> bool {
        match self {
            #[cfg(feature = "audio")]
            Self::Audio(target) => target.accepts(value),
            #[cfg(feature = "material")]
            Self::Material(target) => target.accepts(value),
            #[cfg(any(feature = "camera-2d", feature = "camera-3d"))]
            Self::Camera(target) => target.accepts(value),
            #[cfg(not(any(
                feature = "audio",
                feature = "camera-2d",
                feature = "camera-3d",
                feature = "material"
            )))]
            _ => {
                let _ = value;
                unreachable!("no adapter feature is installed")
            }
        }
    }

    pub(crate) fn write(&self, world: &mut World, value: Value) -> Result<(), TweenOutcome> {
        match self {
            #[cfg(feature = "audio")]
            Self::Audio(target) => target.write(world, value),
            #[cfg(feature = "material")]
            Self::Material(target) => target.write(world, value),
            #[cfg(any(feature = "camera-2d", feature = "camera-3d"))]
            Self::Camera(target) => target.write(world, value),
            #[cfg(not(any(
                feature = "audio",
                feature = "camera-2d",
                feature = "camera-3d",
                feature = "material"
            )))]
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
            #[cfg(feature = "material")]
            Self::Material(target) => target.entity,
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

    pub(crate) fn restore_physical_field(&mut self, _world: &World) {
        match self {
            #[cfg(any(feature = "camera-2d", feature = "camera-3d"))]
            Self::Camera(target) => target.restore_physical_field(),
            #[cfg(feature = "material")]
            Self::Material(target) => target.restore_physical_field(_world),
            #[allow(unreachable_patterns)]
            _ => {}
        }
    }
}

impl ResolvedAdapter {
    #[cfg(feature = "material")]
    pub(crate) fn prepare(&mut self, world: &mut World) -> Result<(), TweenError> {
        match self {
            Self::Material(target) => target.prepare(world),
            #[allow(unreachable_patterns)]
            _ => Ok(()),
        }
    }
    pub(crate) fn capture_restoration(&mut self, _world: &World) {
        match self {
            #[cfg(feature = "material")]
            Self::Material(target) => target.capture_restoration(_world),
            #[allow(unreachable_patterns)]
            _ => {}
        }
    }
}

/// An entity as an adapter target holds it: the generation in the upper 32
/// bits and the index in the lower, as `Entity` packs them.
#[cfg(any(feature = "camera-2d", feature = "camera-3d", feature = "material"))]
fn entity_bits(entity: acacia_core::Entity) -> u64 {
    (u64::from(entity.generation()) << 32) | u64::from(entity.index())
}

/// The entity an adapter target's bits name.
#[cfg(any(feature = "camera-2d", feature = "camera-3d", feature = "material"))]
fn entity_from_bits(bits: u64) -> acacia_core::Entity {
    acacia_core::Entity::new(bits as u32, (bits >> 32) as u32)
}
