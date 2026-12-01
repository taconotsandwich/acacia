use std::collections::HashMap;
use std::sync::{Arc, Weak};

use acacia_core::AssetRef;
use acacia_ecs::Resource;
use acacia_image::Texture;
use acacia_render3d::MaterialId;
use acacia_value::Value;

use acacia_render::material::MaterialPropertyKind;

#[derive(Clone, Debug)]
pub struct AuthoredMaterialOverrideSet {
    binding_signature: u64,
    revision: u64,
    values: HashMap<u64, (MaterialPropertyKind, Value)>,
    reservation: Weak<()>,
}

impl AuthoredMaterialOverrideSet {
    pub fn binding_signature(&self) -> u64 {
        self.binding_signature
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn value(&self, property_key: u64, kind: MaterialPropertyKind) -> Option<&Value> {
        match self.values.get(&property_key)? {
            (stored_kind, value) if *stored_kind == kind => Some(value),
            _ => None,
        }
    }

    pub fn uniform_words(&self, property_key: u64, kind: MaterialPropertyKind) -> Option<([u32; 4], usize)> {
        let value = self.value(property_key, kind)?;
        kind.pack_uniform_words(value).ok()
    }

    pub fn texture(&self, property_key: u64) -> Option<AssetRef<Texture>> {
        match self.values.get(&property_key)? {
            (MaterialPropertyKind::Texture, Value::Asset(id)) => Some(AssetRef::new(*id)),
            _ => None,
        }
    }

    pub(crate) fn values(&self) -> impl Iterator<Item = (u64, MaterialPropertyKind, &Value)> {
        self.values.iter().map(|(key, (kind, value))| (*key, *kind, value))
    }
}

#[derive(Default)]
pub struct AuthoredMaterialOverrideStore {
    entries: HashMap<MaterialId, AuthoredMaterialOverrideSet>,
    next_revision: u64,
}

/// Retains prepared override capacity while an animation or preview uses it.
#[derive(Clone, Debug)]
pub struct AuthoredMaterialOverrideReservation(Arc<()>);

impl Resource for AuthoredMaterialOverrideStore {}

impl AuthoredMaterialOverrideStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, material: MaterialId) -> Option<&AuthoredMaterialOverrideSet> {
        self.entries.get(&material).filter(|entry| !entry.values.is_empty())
    }

    /// Reserve storage without changing any effective material property.
    pub fn reserve_uniform_capacity(
        &mut self,
        material: MaterialId,
        binding_signature: u64,
        property_count: usize,
    ) -> AuthoredMaterialOverrideReservation {
        self.entries
            .retain(|_, entry| !entry.values.is_empty() || entry.reservation.strong_count() != 0);
        let entry = self
            .entries
            .entry(material)
            .or_insert_with(|| AuthoredMaterialOverrideSet {
                binding_signature,
                revision: 0,
                values: HashMap::new(),
                reservation: Weak::new(),
            });
        entry.values.reserve(property_count.saturating_sub(entry.values.len()));
        let reservation = entry.reservation.upgrade().unwrap_or_else(|| {
            let reservation = Arc::new(());
            entry.reservation = Arc::downgrade(&reservation);
            reservation
        });
        AuthoredMaterialOverrideReservation(reservation)
    }

    pub fn reservation_is_current(
        &self,
        material: MaterialId,
        reservation: &AuthoredMaterialOverrideReservation,
    ) -> bool {
        self.entries
            .get(&material)
            .is_some_and(|entry| entry.reservation.ptr_eq(&Arc::downgrade(&reservation.0)))
    }

    pub fn set_uniform(
        &mut self,
        material: MaterialId,
        binding_signature: u64,
        property_key: u64,
        kind: MaterialPropertyKind,
        words: &[u32],
    ) -> Result<bool, &'static str> {
        let value = kind.unpack_uniform_words(words)?;
        Ok(self.set(material, binding_signature, property_key, (kind, value)))
    }

    pub fn set_value(
        &mut self,
        material: MaterialId,
        binding_signature: u64,
        property_key: u64,
        kind: MaterialPropertyKind,
        value: Value,
    ) -> Result<bool, &'static str> {
        if kind == MaterialPropertyKind::Texture {
            return Err("texture properties must use the texture override API");
        }
        if value.shape() != kind.shape() {
            return Err("override value does not match its value kind");
        }
        Ok(self.set(material, binding_signature, property_key, (kind, value)))
    }

    pub fn set_texture(
        &mut self,
        material: MaterialId,
        binding_signature: u64,
        property_key: u64,
        texture: AssetRef<Texture>,
    ) -> Result<bool, &'static str> {
        Ok(self.set(
            material,
            binding_signature,
            property_key,
            (MaterialPropertyKind::Texture, Value::Asset(texture.id())),
        ))
    }

    pub fn clear(&mut self, material: MaterialId, binding_signature: u64) -> Result<bool, &'static str> {
        let Some(current) = self.entries.get_mut(&material) else {
            return Ok(false);
        };
        if current.binding_signature != binding_signature {
            return Err("material binding signature does not match existing overrides");
        }
        let changed = !current.values.is_empty();
        if current.reservation.strong_count() == 0 {
            self.entries.remove(&material);
        } else {
            current.values.clear();
        }
        Ok(changed)
    }

    /// Remove one override while preserving unrelated animated properties.
    pub fn clear_property(
        &mut self,
        material: MaterialId,
        binding_signature: u64,
        property_key: u64,
    ) -> Result<bool, &'static str> {
        let Some(entry) = self.entries.get_mut(&material) else {
            return Ok(false);
        };
        if entry.binding_signature != binding_signature {
            return Err("material binding signature does not match existing overrides");
        }
        if entry.values.remove(&property_key).is_none() {
            return Ok(false);
        }
        self.next_revision = self.next_revision.wrapping_add(1).max(1);
        entry.revision = self.next_revision;
        if entry.values.is_empty() && entry.reservation.strong_count() == 0 {
            self.entries.remove(&material);
        }
        Ok(true)
    }

    fn set(
        &mut self,
        material: MaterialId,
        binding_signature: u64,
        property_key: u64,
        value: (MaterialPropertyKind, Value),
    ) -> bool {
        if self
            .entries
            .get(&material)
            .is_some_and(|entry| entry.binding_signature != binding_signature)
        {
            let entry = self.entries.get_mut(&material).expect("existing override set");
            entry.values.clear();
            entry.binding_signature = binding_signature;
        }
        if self
            .entries
            .get(&material)
            .and_then(|entry| entry.values.get(&property_key))
            == Some(&value)
        {
            return false;
        }

        self.next_revision = self.next_revision.wrapping_add(1).max(1);
        let revision = self.next_revision;
        let entry = self
            .entries
            .entry(material)
            .or_insert_with(|| AuthoredMaterialOverrideSet {
                binding_signature,
                revision,
                values: HashMap::new(),
                reservation: Weak::new(),
            });
        entry.revision = revision;
        entry.values.insert(property_key, value);
        true
    }
}
