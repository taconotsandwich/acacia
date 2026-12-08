use crate::{TweenError, TweenOutcome};
use acacia_ecs::World;
use acacia_value::{Value, ValueShape};

#[cfg(feature = "audio")]
mod audio;
#[cfg(any(feature = "camera-2d", feature = "camera-3d"))]
mod camera;
#[cfg(feature = "material")]
mod material;
#[cfg(feature = "ui")]
mod ui;

/// Concrete resource identities are runtime bindings; serialized definitions
/// refer to them through symbolic target names.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum AdapterTarget {
    Ui {
        entity: u64,
        slot: u64,
        generation: u32,
        property: u32,
    },
    UiMaterial {
        entity: u64,
        slot: u64,
        generation: u32,
        parameter: String,
    },
    Material {
        id_lo: u64,
        id_hi: u64,
        parameter: String,
    },
    AudioVolume {
        voice: u32,
    },
    AudioPitch {
        voice: u32,
    },
    CameraFieldOfView {
        entity: u64,
    },
    CameraOrthographicSize {
        entity: u64,
    },
}

#[derive(Debug)]
pub(crate) enum ResolvedAdapter {
    #[cfg(feature = "ui")]
    Ui(ui::UiTarget),
    #[cfg(feature = "ui")]
    UiMaterial(ui::UiMaterialTarget),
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
            AdapterTarget::Ui {
                entity,
                slot,
                generation,
                property,
            } => {
                #[cfg(feature = "ui")]
                {
                    ui::UiTarget::resolve(world, *entity, *slot, *generation, *property, shape).map(Self::Ui)
                }
                #[cfg(not(feature = "ui"))]
                {
                    let _ = (world, entity, slot, generation, property, shape);
                    Err(TweenError::MissingBinding)
                }
            }
            AdapterTarget::UiMaterial {
                entity,
                slot,
                generation,
                parameter,
            } => {
                #[cfg(feature = "ui")]
                {
                    ui::UiMaterialTarget::resolve(world, *entity, *slot, *generation, parameter, shape)
                        .map(Self::UiMaterial)
                }
                #[cfg(not(feature = "ui"))]
                {
                    let _ = (world, entity, slot, generation, parameter, shape);
                    Err(TweenError::MissingBinding)
                }
            }
            AdapterTarget::Material {
                id_lo,
                id_hi,
                parameter,
            } => {
                #[cfg(feature = "material")]
                {
                    material::MaterialTarget::resolve(world, *id_lo, *id_hi, parameter, shape).map(Self::Material)
                }
                #[cfg(not(feature = "material"))]
                {
                    let _ = (world, id_lo, id_hi, parameter, shape);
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
        match self {
            #[cfg(feature = "ui")]
            Self::Ui(target) => target.check(world),
            #[cfg(feature = "ui")]
            Self::UiMaterial(target) => target.check(world),
            #[allow(unreachable_patterns)]
            _ => self.read(world).map(|_| ()),
        }
    }

    pub(crate) fn read(&self, world: &World) -> Result<Value, TweenOutcome> {
        match self {
            #[cfg(feature = "ui")]
            Self::Ui(target) => target.read(world),
            #[cfg(feature = "ui")]
            Self::UiMaterial(target) => target.read(world),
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
                feature = "material",
                feature = "ui"
            )))]
            _ => {
                let _ = world;
                unreachable!("no adapter feature is installed")
            }
        }
    }

    pub(crate) fn accepts(&self, value: Value) -> bool {
        match self {
            #[cfg(feature = "ui")]
            Self::Ui(target) => target.accepts(value),
            #[cfg(feature = "ui")]
            Self::UiMaterial(target) => target.accepts(value),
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
                feature = "material",
                feature = "ui"
            )))]
            _ => {
                let _ = value;
                unreachable!("no adapter feature is installed")
            }
        }
    }

    pub(crate) fn write(&self, world: &mut World, value: Value) -> Result<(), TweenOutcome> {
        match self {
            #[cfg(feature = "ui")]
            Self::Ui(target) => target.write(world, value),
            #[cfg(feature = "ui")]
            Self::UiMaterial(target) => target.write(world, value),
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
                feature = "material",
                feature = "ui"
            )))]
            _ => {
                let _ = (world, value);
                unreachable!("no adapter feature is installed")
            }
        }
    }

    pub(crate) fn entity(&self) -> acacia_core::Entity {
        match self {
            #[cfg(feature = "ui")]
            Self::Ui(target) => target.entity,
            #[cfg(feature = "ui")]
            Self::UiMaterial(target) => target.entity,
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

    pub(crate) fn restore_physical_field(&mut self, _world: &World) {
        match self {
            #[cfg(any(feature = "camera-2d", feature = "camera-3d"))]
            Self::Camera(target) => target.restore_physical_field(),
            #[cfg(feature = "ui")]
            Self::Ui(target) => target.restore_physical_field(_world),
            #[cfg(feature = "ui")]
            Self::UiMaterial(target) => target.restore_physical_field(_world),
            #[cfg(feature = "material")]
            Self::Material(target) => target.restore_physical_field(_world),
            #[allow(unreachable_patterns)]
            _ => {}
        }
    }
}

impl ResolvedAdapter {
    pub(crate) fn prepare(&mut self, _world: &mut World) -> Result<(), TweenError> {
        match self {
            #[cfg(feature = "ui")]
            Self::Ui(target) => target.prepare(_world),
            #[cfg(feature = "ui")]
            Self::UiMaterial(target) => target.prepare(_world),
            #[cfg(feature = "material")]
            Self::Material(target) => target.prepare(_world),
            #[allow(unreachable_patterns)]
            _ => Ok(()),
        }
    }
    pub(crate) fn capture_restoration(&mut self, _world: &World) {
        match self {
            #[cfg(feature = "ui")]
            Self::Ui(target) => target.capture_restoration(_world),
            #[cfg(feature = "ui")]
            Self::UiMaterial(target) => target.capture_restoration(_world),
            #[cfg(feature = "material")]
            Self::Material(target) => target.capture_restoration(_world),
            #[allow(unreachable_patterns)]
            _ => {}
        }
    }
    #[cfg(any(feature = "ui", feature = "material"))]
    pub(crate) fn resource_range(&self) -> Option<(u8, u128, u64, u64)> {
        match self {
            #[cfg(feature = "ui")]
            Self::Ui(target) => Some(target.resource_range()),
            #[cfg(feature = "ui")]
            Self::UiMaterial(target) => Some(target.resource_range()),
            #[cfg(feature = "material")]
            Self::Material(target) => Some(target.resource_range()),
            #[allow(unreachable_patterns)]
            _ => None,
        }
    }
}
