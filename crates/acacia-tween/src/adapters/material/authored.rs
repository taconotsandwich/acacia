use crate::{TweenError, TweenOutcome, value_ops};
use acacia_ecs::World;
use acacia_material::{
    AuthoredMaterialIdentity, AuthoredMaterialOverrideReservation, AuthoredMaterialOverrideStore, AuthoredMaterialStore,
};
use acacia_render::material::{MaterialProperty, MaterialPropertyKind as PropertyKind, material_property_key};
use acacia_render3d::MaterialId;
use acacia_value::{Value, ValueShape};

#[derive(Debug)]
pub(super) struct AuthoredTarget {
    identity: AuthoredMaterialIdentity,
    signature: u64,
    key: u64,
    property_kind: PropertyKind,
    offset: u64,
    count: usize,
    property_count: usize,
    reservation: Option<AuthoredMaterialOverrideReservation>,
    restore_override: Option<bool>,
}

impl AuthoredTarget {
    pub(super) fn resolve(world: &World, id: MaterialId, name: &str, shape: ValueShape) -> Result<Self, TweenError> {
        let store = world
            .get_resource::<AuthoredMaterialStore>()
            .ok_or(TweenError::MissingBinding)?;
        let asset = store.get(id).ok_or(TweenError::MissingBinding)?;
        let property = asset
            .shader
            .properties
            .iter()
            .find(|p| p.name() == name)
            .ok_or(TweenError::MissingBinding)?;
        let property_kind = match (property.kind, shape) {
            (PropertyKind::Float, ValueShape::Float) => PropertyKind::Float,
            (PropertyKind::Color, ValueShape::Vec4) => PropertyKind::Color,
            (PropertyKind::Vec4, ValueShape::Vec4) => PropertyKind::Vec4,
            (PropertyKind::Vec3, ValueShape::Vec4) => PropertyKind::Vec3,
            _ => return Err(TweenError::TypeMismatch),
        };
        let offset = property.offset;
        if offset % 4 != 0 {
            return Err(TweenError::MissingBinding);
        }
        let (start, bytes) = numeric_range(property).ok_or(TweenError::TypeMismatch)?;
        if start + bytes > u64::from(asset.shader.uniform_size)
            || asset.shader.properties.iter().any(|other| {
                !std::ptr::eq(property, other)
                    && numeric_range(other).is_some_and(|(at, len)| start < at + len && at < start + bytes)
            })
        {
            // Overlapping shader slots cannot hold independent overrides.
            // Reject malformed layouts before playback mutates either value.
            return Err(TweenError::InvalidComposition);
        }
        let signature = asset.binding_signature();
        let key = material_property_key(name);
        // This also rejects colliding property keys and truncated uniform data.
        asset
            .uniform(signature, key, property_kind)
            .map_err(|_| TweenError::MissingBinding)?;
        Ok(Self {
            identity: asset.identity(),
            signature,
            key,
            property_kind,
            offset: offset.into(),
            count: property_kind.uniform_word_count().ok_or(TweenError::TypeMismatch)?,
            property_count: asset.shader.properties.len(),
            reservation: None,
            restore_override: None,
        })
    }

    pub(super) fn prepare(&mut self, world: &mut World, id: MaterialId) -> Result<(), TweenError> {
        self.read(world, id).map_err(|_| TweenError::MissingBinding)?;
        if world.get_resource::<AuthoredMaterialOverrideStore>().is_none() {
            world.insert_resource(AuthoredMaterialOverrideStore::new());
        }
        self.reservation = Some(
            world
                .get_resource_mut::<AuthoredMaterialOverrideStore>()
                .ok_or(TweenError::MissingBinding)?
                .reserve_uniform_capacity(id, self.signature, self.property_count),
        );
        Ok(())
    }

    pub(super) fn range(&self) -> (u64, u64) {
        (self.offset, self.count as u64 * 4)
    }
    pub(super) fn accepts(&self, value: Value) -> bool {
        let valid = match value {
            Value::Float(_) => self.property_kind == PropertyKind::Float,
            Value::Vec4(v) => self.count == 4 || self.count == 3 && v.w == 1.,
            _ => false,
        };
        valid && value_ops::validated(value).is_some()
    }

    fn has_override(&self, world: &World, id: MaterialId) -> bool {
        world
            .get_resource::<AuthoredMaterialOverrideStore>()
            .is_some_and(|store| {
                store.get(id).is_some_and(|set| {
                    set.binding_signature() == self.signature
                        && set.uniform_words(self.key, self.property_kind).is_some()
                })
            })
    }
    pub(super) fn restore_physical_field(&mut self, world: &World, id: MaterialId) {
        self.restore_override = Some(self.has_override(world, id));
    }
    pub(super) fn capture_restoration(&mut self, world: &World, id: MaterialId) {
        if self.restore_override.is_some() {
            self.restore_override = Some(self.has_override(world, id));
        }
    }

    pub(super) fn read(&self, world: &World, id: MaterialId) -> Result<Value, TweenOutcome> {
        let materials = world
            .get_resource::<AuthoredMaterialStore>()
            .ok_or(TweenOutcome::TargetDestroyed)?;
        let asset = materials.get(id).ok_or(TweenOutcome::TargetDestroyed)?;
        if asset.identity() != self.identity {
            return Err(TweenOutcome::BindingInvalidated);
        }
        let range = self.offset as usize / 4..self.offset as usize / 4 + self.count;
        if asset.uniform_words.get(range.clone()).is_none() {
            return Err(TweenOutcome::BindingInvalidated);
        }
        let overrides = world.get_resource::<AuthoredMaterialOverrideStore>();
        if self
            .reservation
            .as_ref()
            .is_some_and(|r| !overrides.as_ref().is_some_and(|s| s.reservation_is_current(id, r)))
        {
            return Err(TweenOutcome::BindingInvalidated);
        }
        let override_buf;
        let words = if let Some((words, count)) = overrides
            .as_ref()
            .and_then(|s| s.get(id))
            .filter(|s| s.binding_signature() == self.signature)
            .and_then(|s| s.uniform_words(self.key, self.property_kind))
        {
            override_buf = words;
            &override_buf[..count]
        } else {
            asset
                .instance
                .uniform_words
                .get(range)
                .ok_or(TweenOutcome::BindingInvalidated)?
        };
        let mut parts = [0., 0., 0., 1.];
        for (index, word) in words.iter().enumerate() {
            parts[index] = f32::from_bits(*word);
        }
        let value = if self.count == 1 {
            Value::from_f32(parts[0])
        } else {
            Value::Vec4(parts.into())
        };
        value_ops::validated(value).ok_or(TweenOutcome::BindingInvalidated)
    }

    pub(super) fn write(&self, world: &mut World, id: MaterialId, value: Value) -> Result<(), TweenOutcome> {
        self.read(world, id)?;
        world
            .resource_scope::<AuthoredMaterialOverrideStore, _>(|world, mut overrides| {
                if self.restore_override == Some(false) {
                    if overrides
                        .get(id)
                        .is_some_and(|s| s.binding_signature() == self.signature)
                    {
                        overrides
                            .clear_property(id, self.signature, self.key)
                            .map_err(|_| TweenOutcome::BindingInvalidated)?;
                    }
                } else {
                    let words = value_ops::components(&value).map(f32::to_bits);
                    overrides
                        .set_uniform(id, self.signature, self.key, self.property_kind, &words[..self.count])
                        .map_err(|_| TweenOutcome::BindingInvalidated)?;
                }
                world
                    .get_resource_mut::<AuthoredMaterialStore>()
                    .ok_or(TweenOutcome::TargetDestroyed)?
                    .get_mut(id)
                    .ok_or(TweenOutcome::TargetDestroyed)?
                    .apply_overrides(overrides.get(id))
                    .map_err(|_| TweenOutcome::BindingInvalidated)?;
                Ok(())
            })
            .ok_or(TweenOutcome::BindingInvalidated)?
    }
}

fn numeric_range(property: &MaterialProperty) -> Option<(u64, u64)> {
    let words = property.kind.uniform_word_count()?;
    Some((property.offset.into(), (words * 4) as u64))
}
