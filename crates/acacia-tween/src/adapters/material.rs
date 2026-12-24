//! Material property targets: one renderer entity's override of one
//! property of its material, for built-in and project materials alike.
//!
//! A tween writes the entity's [`MaterialOverrides`], never the material, so
//! it tints one object and leaves the material's routing (lobe flags, alpha
//! mode) alone. It starts from the override when one is set and from the
//! material's own value, as `MaterialBindingLayouts` publishes it, when not.

use super::AdapterTarget;
use crate::{TweenError, TweenOutcome, TweenTarget, value_ops};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_render::material::{MaterialLayoutError, MaterialPropertyKind as Kind};
use acacia_render3d::engine::{
    self, MaterialBindingLayouts, MaterialOverrideValue, MaterialOverridesState, PropertyCheck,
};
use acacia_render3d::{MaterialId, MaterialOverrideError, MaterialOverrides, MaterialPropertyKey};
use acacia_value::{Value, ValueShape};

fn binding(renderer: Entity, key: MaterialPropertyKey) -> Result<AdapterTarget, TweenError> {
    if renderer.generation() == 0 {
        return Err(TweenError::MissingBinding);
    }
    Ok(AdapterTarget::Material {
        entity: super::entity_bits(renderer),
        key: engine::material_property_key_bits(key),
    })
}

impl TweenTarget<f32> {
    /// The float property `key` of the material `renderer` draws, written
    /// as that entity's override.
    pub fn material_float(renderer: Entity, key: MaterialPropertyKey) -> Result<Self, TweenError> {
        Ok(Self::adapter(binding(renderer, key)?))
    }
}

impl<T: crate::TweenType> TweenTarget<T> {
    /// The color, vec4 or vec3 property `key` of the material `renderer`
    /// draws, written as that entity's override. RGB properties require
    /// alpha one; RGBA properties animate all four channels. `Color` or
    /// `Vec4`, which leaves HDR values unrestricted.
    pub fn material_color(renderer: Entity, key: MaterialPropertyKey) -> Result<Self, TweenError> {
        crate::tween::require_rgba::<T>()?;
        Ok(Self::adapter(binding(renderer, key)?))
    }
}

#[derive(Debug)]
pub(crate) struct MaterialTarget {
    pub(super) entity: Entity,
    key: MaterialPropertyKey,
    kind: Kind,
    /// The layout the target resolved against; a material with another
    /// layout invalidates the binding.
    signature: u64,
    /// The layout's row count, the entries a set can need.
    rows: usize,
    /// For a restoration target, whether the baseline held an override:
    /// restoring one that held none clears the key.
    restore_override: Option<bool>,
}

impl MaterialTarget {
    pub(super) fn resolve(world: &World, entity: u64, key: u64, shape: ValueShape) -> Result<Self, TweenError> {
        let entity = super::entity_from_bits(entity);
        if !world.is_alive(entity) {
            return Err(TweenError::MissingBinding);
        }
        let material = engine::world_renderer_material(world, entity).map_err(|error| match error {
            MaterialOverrideError::SeveralRenderers => TweenError::InvalidComposition,
            _ => TweenError::MissingBinding,
        })?;
        let layouts = world
            .get_resource::<MaterialBindingLayouts>()
            .ok_or(TweenError::MissingBinding)?;
        let layout = layouts.layout(material).ok_or(TweenError::MissingBinding)?;
        let kind = match layout.property(key) {
            Ok(kind) => kind,
            // Two property names on one key cannot hold independent overrides.
            Err(MaterialLayoutError::PropertyKeyCollision { .. }) => return Err(TweenError::InvalidComposition),
            Err(MaterialLayoutError::UnknownProperty { .. }) => return Err(TweenError::MissingBinding),
        };
        match (kind, shape) {
            (Kind::Float, ValueShape::Float) | (Kind::Color | Kind::Vec4 | Kind::Vec3, ValueShape::Vec4) => {}
            _ => return Err(TweenError::TypeMismatch),
        }
        let target = Self {
            entity,
            key: engine::material_property_key_from_bits(key),
            kind,
            signature: layout.signature(),
            rows: layout.row_count(),
            restore_override: None,
        };
        drop(layouts);
        target.read(world).map_err(|_| TweenError::MissingBinding)?;
        Ok(target)
    }

    /// The renderer's material, checked against the resolved layout.
    fn check(&self, world: &World) -> Result<(PropertyCheck, MaterialId), TweenOutcome> {
        if !world.is_alive(self.entity) {
            return Err(TweenOutcome::TargetDestroyed);
        }
        let material = engine::world_renderer_material(world, self.entity).map_err(|error| match error {
            MaterialOverrideError::MissingRenderer => TweenOutcome::TargetDestroyed,
            _ => TweenOutcome::BindingInvalidated,
        })?;
        let layouts = world
            .get_resource::<MaterialBindingLayouts>()
            .ok_or(TweenOutcome::BindingInvalidated)?;
        let check = engine::property_check(&layouts, material, self.key, self.kind)
            .map_err(|_| TweenOutcome::BindingInvalidated)?;
        if check.signature() != Some(self.signature) {
            return Err(TweenOutcome::BindingInvalidated);
        }
        Ok((check, material))
    }

    /// Refuse a set that holds an entry of another layout: it belongs to a
    /// material the renderer drew before.
    fn require_current(&self, overrides: &MaterialOverrides) -> Result<(), TweenOutcome> {
        let mut entries = MaterialOverridesState::of(overrides).entries().iter();
        if entries.any(|entry| entry.signature().is_some_and(|checked| checked != self.signature)) {
            return Err(TweenOutcome::BindingInvalidated);
        }
        Ok(())
    }

    fn value(&self, words: [u32; 4]) -> Result<Value, TweenOutcome> {
        let [x, y, z, w] = words.map(f32::from_bits);
        let value = match self.kind {
            Kind::Float => Value::from_f32(x),
            Kind::Vec3 => Value::Vec4(glam::Vec4::new(x, y, z, 1.)),
            _ => Value::Vec4(glam::Vec4::new(x, y, z, w)),
        };
        value_ops::validated(value).ok_or(TweenOutcome::BindingInvalidated)
    }

    pub(super) fn read(&self, world: &World) -> Result<Value, TweenOutcome> {
        let (check, material) = self.check(world)?;
        let overrides = world
            .get_component::<MaterialOverrides>(self.entity)
            .ok_or(TweenOutcome::TargetDestroyed)?;
        self.require_current(&overrides)?;
        let words = match engine::override_value(&overrides, check, self.key, self.kind) {
            Ok(Some(MaterialOverrideValue::Uniform { words, .. })) => words,
            Ok(None) => world
                .get_resource::<MaterialBindingLayouts>()
                .and_then(|layouts| layouts.material_value(material, self.key))
                .ok_or(TweenOutcome::BindingInvalidated)?,
            Ok(Some(MaterialOverrideValue::Texture(_))) | Err(_) => return Err(TweenOutcome::BindingInvalidated),
        };
        self.value(words)
    }

    pub(super) fn write(&self, world: &mut World, value: Value) -> Result<(), TweenOutcome> {
        if !self.accepts(value.clone()) {
            return Err(TweenOutcome::BindingInvalidated);
        }
        let (check, _) = self.check(world)?;
        let overrides = world
            .get_component_mut::<MaterialOverrides>(self.entity)
            .ok_or(TweenOutcome::TargetDestroyed)?;
        self.require_current(overrides)?;
        if self.restore_override == Some(false) {
            engine::apply_clear(overrides, self.key);
            return Ok(());
        }
        let words = value_ops::components(&value).map(f32::to_bits);
        let write = engine::check_set_uniform(overrides, check, self.key, self.kind, words)
            .map_err(|_| TweenOutcome::BindingInvalidated)?;
        engine::apply_set(overrides, write);
        Ok(())
    }

    pub(super) fn accepts(&self, value: Value) -> bool {
        let valid = match value {
            Value::Float(_) => self.kind == Kind::Float,
            Value::Vec4(v) => match self.kind {
                Kind::Color | Kind::Vec4 => true,
                Kind::Vec3 => v.w == 1.,
                _ => false,
            },
            _ => false,
        };
        valid && value_ops::validated(value).is_some()
    }

    /// Make room in the entity's set for every row of its layout, so the
    /// writes of this and any sibling target allocate nothing.
    pub(super) fn prepare(&mut self, world: &mut World) -> Result<(), TweenError> {
        self.read(world).map_err(|_| TweenError::MissingBinding)?;
        let overrides = world
            .get_component_mut::<MaterialOverrides>(self.entity)
            .ok_or(TweenError::MissingBinding)?;
        engine::reserve_entries(overrides, self.rows);
        Ok(())
    }

    fn has_override(&self, world: &World) -> bool {
        let Ok((check, _)) = self.check(world) else {
            return false;
        };
        world
            .get_component::<MaterialOverrides>(self.entity)
            .is_some_and(|overrides| {
                matches!(
                    engine::override_value(&overrides, check, self.key, self.kind),
                    Ok(Some(_))
                )
            })
    }

    pub(super) fn restore_physical_field(&mut self, world: &World) {
        self.restore_override = Some(self.has_override(world));
    }

    pub(super) fn capture_restoration(&mut self, world: &World) {
        if self.restore_override.is_some() {
            self.restore_override = Some(self.has_override(world));
        }
    }
}
