use crate::{TweenError, TweenOutcome, TweenValue, TweenValueKind};
use acacia_ecs::World;
use acacia_material::{
    AuthoredMaterialIdentity, AuthoredMaterialOverrideReservation, AuthoredMaterialOverrideStore,
    AuthoredMaterialPropertyKind as PropertyKind, AuthoredMaterialStore, MaterialProperty,
    material_property_key,
};
use acacia_render3d::MaterialId;
use std::sync::atomic::{AtomicBool, Ordering};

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
    restore_override: Option<AtomicBool>,
}

impl AuthoredTarget {
    pub(super) fn resolve(
        world: &World,
        id: MaterialId,
        name: &str,
        kind: TweenValueKind,
    ) -> Result<Self, TweenError> {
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
        let (property_kind, offset) = match property {
            MaterialProperty::Float { offset, .. } if kind == TweenValueKind::Scalar => {
                (PropertyKind::Float, *offset)
            }
            MaterialProperty::Color { offset, .. } if kind == TweenValueKind::Vector4 => {
                (PropertyKind::Color, *offset)
            }
            MaterialProperty::Vec4 { offset, .. } if kind == TweenValueKind::Vector4 => {
                (PropertyKind::Vec4, *offset)
            }
            MaterialProperty::Vec3 { offset, .. } if kind == TweenValueKind::Vector4 => {
                (PropertyKind::Vec3, *offset)
            }
            _ => return Err(TweenError::TypeMismatch),
        };
        if offset % 4 != 0 {
            return Err(TweenError::MissingBinding);
        }
        let (start, bytes) = numeric_range(property).ok_or(TweenError::TypeMismatch)?;
        if start + bytes > u64::from(asset.shader.uniform_size)
            || asset.shader.properties.iter().any(|other| {
                !std::ptr::eq(property, other)
                    && numeric_range(other)
                        .is_some_and(|(at, len)| start < at + len && at < start + bytes)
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
            count: property_kind
                .uniform_word_count()
                .ok_or(TweenError::TypeMismatch)?,
            property_count: asset.shader.properties.len(),
            reservation: None,
            restore_override: None,
        })
    }

    pub(super) fn prepare(&mut self, world: &mut World, id: MaterialId) -> Result<(), TweenError> {
        self.read(world, id)
            .map_err(|_| TweenError::MissingBinding)?;
        if world
            .get_resource::<AuthoredMaterialOverrideStore>()
            .is_none()
        {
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
    pub(super) fn accepts(&self, value: TweenValue) -> bool {
        value.validated().is_some()
            && match value {
                TweenValue::F32(_) => self.property_kind == PropertyKind::Float,
                TweenValue::Vec4(v) => self.count == 4 || self.count == 3 && v.w == 1.,
                _ => false,
            }
    }

    fn has_override(&self, world: &World, id: MaterialId) -> bool {
        world
            .get_resource::<AuthoredMaterialOverrideStore>()
            .is_some_and(|store| {
                store.get(id).is_some_and(|set| {
                    set.binding_signature() == self.signature
                        && set.uniform(self.key, self.property_kind).is_some()
                })
            })
    }
    pub(super) fn restore_physical_field(&mut self, world: &World, id: MaterialId) {
        self.restore_override = Some(AtomicBool::new(self.has_override(world, id)));
    }
    pub(super) fn capture_restoration(&self, world: &World, id: MaterialId) {
        if let Some(saved) = &self.restore_override {
            saved.store(self.has_override(world, id), Ordering::Relaxed);
        }
    }

    pub(super) fn read(&self, world: &World, id: MaterialId) -> Result<TweenValue, TweenOutcome> {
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
        if self.reservation.as_ref().is_some_and(|r| {
            !overrides
                .as_ref()
                .is_some_and(|s| s.reservation_is_current(id, r))
        }) {
            return Err(TweenOutcome::BindingInvalidated);
        }
        let words = overrides
            .as_ref()
            .and_then(|s| s.get(id))
            .filter(|s| s.binding_signature() == self.signature)
            .and_then(|s| s.uniform(self.key, self.property_kind))
            .or_else(|| asset.instance.uniform_words.get(range))
            .ok_or(TweenOutcome::BindingInvalidated)?;
        let mut parts = [0., 0., 0., 1.];
        for (index, word) in words.iter().enumerate() {
            parts[index] = f32::from_bits(*word);
        }
        let value = if self.count == 1 {
            TweenValue::F32(parts[0])
        } else {
            TweenValue::Vec4(parts.into())
        };
        value.validated().ok_or(TweenOutcome::BindingInvalidated)
    }

    pub(super) fn write(
        &self,
        world: &mut World,
        id: MaterialId,
        value: TweenValue,
    ) -> Result<(), TweenOutcome> {
        self.read(world, id)?;
        world
            .resource_scope::<AuthoredMaterialOverrideStore, _>(|world, overrides| {
                if self
                    .restore_override
                    .as_ref()
                    .is_some_and(|saved| !saved.load(Ordering::Relaxed))
                {
                    if overrides
                        .get(id)
                        .is_some_and(|s| s.binding_signature() == self.signature)
                    {
                        overrides
                            .clear_property(id, self.signature, self.key)
                            .map_err(|_| TweenOutcome::BindingInvalidated)?;
                    }
                } else {
                    let words = value.components().map(f32::to_bits);
                    overrides
                        .set_uniform(
                            id,
                            self.signature,
                            self.key,
                            self.property_kind,
                            &words[..self.count],
                        )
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
    let (offset, bytes) = match property {
        MaterialProperty::Float { offset, .. }
        | MaterialProperty::Sint { offset, .. }
        | MaterialProperty::Uint { offset, .. }
        | MaterialProperty::Bool { offset, .. } => (*offset, 4),
        MaterialProperty::Vec2 { offset, .. } => (*offset, 8),
        MaterialProperty::Vec3 { offset, .. } => (*offset, 12),
        MaterialProperty::Vec4 { offset, .. } | MaterialProperty::Color { offset, .. } => {
            (*offset, 16)
        }
        MaterialProperty::Texture2d { .. } => return None,
    };
    Some((offset.into(), bytes))
}
