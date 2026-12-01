use core::marker::PhantomData;
use std::sync::Arc;

use acacia_core::{Color, ComponentTypeId, Entity};
use acacia_value::{Value, ValueShape};
use glam::{Quat, Vec2, Vec3, Vec4};

use crate::error::TweenError;

mod sealed {
    pub trait Sealed {}
    impl Sealed for f32 {}
    impl Sealed for glam::Vec2 {}
    impl Sealed for glam::Vec3 {}
    impl Sealed for glam::Vec4 {}
    impl Sealed for glam::Quat {}
    impl Sealed for acacia_core::Color {}
}

pub trait TweenType: sealed::Sealed + Copy + Send + Sync + 'static {
    const SHAPE: ValueShape;
    fn into_value(self) -> Value;
    fn from_value(value: Value) -> Option<Self>;
}

pub trait TweenRgba: TweenType {}
impl TweenRgba for Color {}
impl TweenRgba for Vec4 {}

impl TweenType for f32 {
    const SHAPE: ValueShape = ValueShape::Float;
    fn into_value(self) -> Value {
        Value::from_f32(self)
    }
    fn from_value(value: Value) -> Option<Self> {
        if let Value::Float(value) = value {
            Some(value as f32)
        } else {
            None
        }
    }
}

impl TweenType for Color {
    const SHAPE: ValueShape = ValueShape::Color;
    fn into_value(self) -> Value {
        Value::Color(self)
    }
    fn from_value(value: Value) -> Option<Self> {
        if let Value::Color(value) = value {
            Some(value)
        } else {
            None
        }
    }
}

macro_rules! tween_type {
    ($ty:ty, $shape:ident) => {
        impl TweenType for $ty {
            const SHAPE: ValueShape = ValueShape::$shape;
            fn into_value(self) -> Value {
                Value::$shape(self)
            }
            fn from_value(value: Value) -> Option<Self> {
                if let Value::$shape(value) = value {
                    Some(value)
                } else {
                    None
                }
            }
        }
    };
}
tween_type!(Vec2, Vec2);
tween_type!(Vec3, Vec3);
tween_type!(Vec4, Vec4);
tween_type!(Quat, Quat);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TweenAxis {
    X,
    Y,
    Z,
}

pub trait TweenVector: TweenType {
    const DIMENSIONS: u8;
}
impl TweenVector for Vec2 {
    const DIMENSIONS: u8 = 2;
}
impl TweenVector for Vec3 {
    const DIMENSIONS: u8 = 3;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransformProperty {
    LocalPosition2D,
    LocalPosition3D,
    LocalRotation2D,
    LocalRotation3D,
    LocalScale2D,
    LocalScale3D,
    WorldPosition2D,
    WorldPosition3D,
    WorldRotation2D,
    WorldRotation3D,
    WorldScale2D,
    WorldScale3D,
}

impl TransformProperty {
    /// Whether this writes a field of the local transform, needing no walk of
    /// the entity's parents.
    pub(crate) fn is_local(self) -> bool {
        (self as u8) < 6
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TargetBinding {
    Output(crate::output::OutputTarget),
    Adapter(crate::adapters::AdapterTarget),
    Transform {
        entity: Entity,
        property: TransformProperty,
    },
    Field {
        entity: Entity,
        component: ComponentTypeId,
        byte_offset: u32,
    },
    Component {
        entity: Entity,
        component: ComponentTypeId,
        field_path: Arc<str>,
    },
    Named(Arc<str>),
    Channels {
        source: Arc<TargetBinding>,
        source_shape: ValueShape,
        mask: u8,
    },
}

impl TargetBinding {
    pub(crate) fn is_concrete(&self) -> bool {
        match self {
            Self::Named(_) => false,
            Self::Channels { source, .. } => source.is_concrete(),
            _ => true,
        }
    }
}

/// A destination description. Creating one performs no world access and
/// captures no property value; playback resolves it when the node activates.
#[derive(Clone, Debug)]
pub struct TweenTarget<T: TweenType> {
    pub(crate) binding: TargetBinding,
    marker: PhantomData<T>,
}

impl<T: TweenType> TweenTarget<T> {
    pub(crate) fn from_output(output: crate::output::OutputTarget) -> Self {
        Self {
            binding: TargetBinding::Output(output),
            marker: PhantomData,
        }
    }

    #[cfg(any(
        feature = "audio",
        feature = "camera-2d",
        feature = "camera-3d",
        feature = "material",
        feature = "ui"
    ))]
    pub(crate) fn adapter(target: crate::adapters::AdapterTarget) -> Self {
        Self {
            binding: TargetBinding::Adapter(target),
            marker: PhantomData,
        }
    }
    pub fn component(entity: Entity, binding: crate::TweenBinding<T>) -> Result<Self, TweenError> {
        if entity.generation() == 0 {
            return Err(TweenError::MissingBinding);
        }
        Ok(Self {
            binding: TargetBinding::Component {
                entity,
                component: binding.component_type(),
                field_path: binding.field_path().into(),
            },
            marker: PhantomData,
        })
    }

    pub fn named(name: impl Into<Arc<str>>) -> Result<Self, TweenError> {
        let name = name.into();
        if name.trim().is_empty() {
            return Err(TweenError::MissingBinding);
        }
        Ok(Self {
            binding: TargetBinding::Named(name),
            marker: PhantomData,
        })
    }

    pub fn field(entity: Entity, component: ComponentTypeId, byte_offset: u32) -> Result<Self, TweenError> {
        if entity.generation() == 0 {
            return Err(TweenError::MissingBinding);
        }
        Ok(Self {
            binding: TargetBinding::Field {
                entity,
                component,
                byte_offset,
            },
            marker: PhantomData,
        })
    }

    fn transform(entity: Entity, property: TransformProperty) -> Result<Self, TweenError> {
        if entity.generation() == 0 {
            return Err(TweenError::MissingBinding);
        }
        Ok(Self {
            binding: TargetBinding::Transform { entity, property },
            marker: PhantomData,
        })
    }
}

macro_rules! transform_targets {
    ($ty:ty; $( $method:ident => $property:ident ),+ $(,)?) => {
        impl TweenTarget<$ty> {
            $( pub fn $method(entity: Entity) -> Result<Self, TweenError> {
                Self::transform(entity, TransformProperty::$property)
            } )+
        }
    };
}
transform_targets!(Vec2;
    local_position_2d => LocalPosition2D, local_scale_2d => LocalScale2D,
    world_position_2d => WorldPosition2D, world_scale_2d => WorldScale2D);
transform_targets!(Vec3;
    local_position_3d => LocalPosition3D, local_scale_3d => LocalScale3D,
    world_position_3d => WorldPosition3D, world_scale_3d => WorldScale3D);
transform_targets!(f32; local_rotation_2d => LocalRotation2D, world_rotation_2d => WorldRotation2D);
transform_targets!(Quat; local_rotation_3d => LocalRotation3D, world_rotation_3d => WorldRotation3D);

impl TweenTarget<f32> {
    pub fn axis<T: TweenVector>(target: TweenTarget<T>, axis: TweenAxis) -> Result<Self, TweenError> {
        if axis as u8 >= T::DIMENSIONS {
            return Err(TweenError::TypeMismatch);
        }
        Ok(Self::channels(target, 1 << axis as u8))
    }

    pub fn uniform_scale_2d(entity: Entity) -> Result<Self, TweenError> {
        Ok(Self::channels(TweenTarget::local_scale_2d(entity)?, 3))
    }

    pub fn uniform_scale_3d(entity: Entity) -> Result<Self, TweenError> {
        Ok(Self::channels(TweenTarget::local_scale_3d(entity)?, 7))
    }

    fn channels<T: TweenVector>(target: TweenTarget<T>, mask: u8) -> Self {
        Self {
            binding: TargetBinding::Channels {
                source: Arc::new(target.binding),
                source_shape: T::SHAPE,
                mask,
            },
            marker: PhantomData,
        }
    }
}
