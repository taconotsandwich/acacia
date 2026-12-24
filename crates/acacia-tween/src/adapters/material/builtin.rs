use crate::{TweenError, TweenOutcome, value_ops};
use acacia_ecs::World;
use acacia_material::engine::builtin_fields::{self, BuiltinFieldKind, BuiltinFieldValue, BuiltinMaterialField};
use acacia_material::{MaterialIdentity, MaterialStore};
use acacia_render3d::MaterialId;
use acacia_value::{Value, ValueShape};

#[derive(Debug)]
pub(super) struct BuiltinTarget {
    identity: MaterialIdentity,
    field: BuiltinMaterialField,
}

fn kind_shape(kind: BuiltinFieldKind) -> ValueShape {
    match kind {
        BuiltinFieldKind::Float | BuiltinFieldKind::AlphaCutoff => ValueShape::Float,
        BuiltinFieldKind::Rgba | BuiltinFieldKind::Rgb => ValueShape::Vec4,
    }
}

fn to_value(value: BuiltinFieldValue) -> Value {
    match value {
        BuiltinFieldValue::Float(v) | BuiltinFieldValue::AlphaCutoff(v) => Value::from_f32(v),
        BuiltinFieldValue::Rgba(c) => Value::Vec4(glam::Vec4::new(c.r, c.g, c.b, c.a)),
        BuiltinFieldValue::Rgb(c) => Value::Vec4(glam::Vec3::from(c).extend(1.0)),
    }
}

fn from_value(kind: BuiltinFieldKind, value: Value) -> Option<BuiltinFieldValue> {
    match kind {
        BuiltinFieldKind::Float => value.as_finite_f32().map(BuiltinFieldValue::Float),
        BuiltinFieldKind::AlphaCutoff => value.as_finite_f32().map(BuiltinFieldValue::AlphaCutoff),
        BuiltinFieldKind::Rgba => match value {
            Value::Vec4(v) => Some(BuiltinFieldValue::Rgba(acacia_core::Color::new(v.x, v.y, v.z, v.w))),
            _ => None,
        },
        BuiltinFieldKind::Rgb => match value {
            Value::Vec4(v) if v.w == 1.0 => Some(BuiltinFieldValue::Rgb(v.truncate().to_array())),
            _ => None,
        },
    }
}

impl BuiltinTarget {
    pub(super) fn resolve(world: &World, id: MaterialId, name: &str, shape: ValueShape) -> Result<Self, TweenError> {
        let store = world
            .get_resource::<MaterialStore>()
            .ok_or(TweenError::MissingBinding)?;
        let material = store.material(id).ok_or(TweenError::MissingBinding)?;
        let field = builtin_fields::resolve(material, name).ok_or(TweenError::MissingBinding)?;
        if kind_shape(field.kind()) != shape {
            return Err(TweenError::TypeMismatch);
        }
        if field
            .read(material)
            .map(to_value)
            .and_then(value_ops::validated)
            .is_none()
        {
            return Err(TweenError::MissingBinding);
        }
        Ok(Self {
            identity: store.identity(id).ok_or(TweenError::MissingBinding)?,
            field,
        })
    }

    fn validate(&self, store: &MaterialStore, id: MaterialId) -> Result<(), TweenOutcome> {
        if store.identity(id).as_ref() == Some(&self.identity) {
            Ok(())
        } else {
            Err(TweenOutcome::TargetDestroyed)
        }
    }

    pub(super) fn accepts(&self, value: Value) -> bool {
        value.shape() == kind_shape(self.field.kind())
            && (self.field.kind() != BuiltinFieldKind::Rgb || matches!(value, Value::Vec4(v) if v.w == 1.0))
            && value_ops::validated(value).is_some()
    }

    pub(super) fn range(&self) -> (u64, u64) {
        self.field.byte_range()
    }

    pub(super) fn read(&self, world: &World, id: MaterialId) -> Result<Value, TweenOutcome> {
        let store = world
            .get_resource::<MaterialStore>()
            .ok_or(TweenOutcome::TargetDestroyed)?;
        self.validate(&store, id)?;
        self.field
            .read(store.material(id).ok_or(TweenOutcome::TargetDestroyed)?)
            .map(to_value)
            .and_then(value_ops::validated)
            .ok_or(TweenOutcome::BindingInvalidated)
    }

    pub(super) fn write(&self, world: &mut World, id: MaterialId, value: Value) -> Result<(), TweenOutcome> {
        let mut store = world
            .get_resource_mut::<MaterialStore>()
            .ok_or(TweenOutcome::TargetDestroyed)?;
        self.validate(&store, id)?;
        let material = store.material_mut(id).ok_or(TweenOutcome::TargetDestroyed)?;
        // Alpha-mode changes invalidate an alpha-cutoff binding instead of
        // silently switching an opaque or blended material to cutoff mode.
        self.field
            .read(material)
            .map(to_value)
            .and_then(value_ops::validated)
            .ok_or(TweenOutcome::BindingInvalidated)?;
        let encoded = from_value(self.field.kind(), value).ok_or(TweenOutcome::BindingInvalidated)?;
        self.field
            .write(material, encoded)
            .ok_or(TweenOutcome::BindingInvalidated)
    }
}
