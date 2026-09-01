use std::collections::HashMap;

use acacia_core::AssetRef;
use acacia_ecs::Resource;
use acacia_image::Texture;
use acacia_render3d::MaterialId;

use crate::MaterialProperty;

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthoredMaterialPropertyKind {
    Float = 0,
    Vec2 = 1,
    Vec3 = 2,
    Vec4 = 3,
    Color = 4,
    Sint = 5,
    Uint = 6,
    Bool = 7,
    Texture2d = 8,
}

impl AuthoredMaterialPropertyKind {
    pub fn from_u8(value: u8) -> Option<Self> {
        Some(match value {
            0 => Self::Float,
            1 => Self::Vec2,
            2 => Self::Vec3,
            3 => Self::Vec4,
            4 => Self::Color,
            5 => Self::Sint,
            6 => Self::Uint,
            7 => Self::Bool,
            8 => Self::Texture2d,
            _ => return None,
        })
    }

    pub fn uniform_word_count(self) -> Option<usize> {
        Some(match self {
            Self::Float | Self::Sint | Self::Uint | Self::Bool => 1,
            Self::Vec2 => 2,
            Self::Vec3 => 3,
            Self::Vec4 | Self::Color => 4,
            Self::Texture2d => return None,
        })
    }

    pub fn matches(self, property: &MaterialProperty) -> bool {
        matches!(
            (self, property),
            (Self::Float, MaterialProperty::Float { .. })
                | (Self::Vec2, MaterialProperty::Vec2 { .. })
                | (Self::Vec3, MaterialProperty::Vec3 { .. })
                | (Self::Vec4, MaterialProperty::Vec4 { .. })
                | (Self::Color, MaterialProperty::Color { .. })
                | (Self::Sint, MaterialProperty::Sint { .. })
                | (Self::Uint, MaterialProperty::Uint { .. })
                | (Self::Bool, MaterialProperty::Bool { .. })
                | (Self::Texture2d, MaterialProperty::Texture2d { .. })
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum AuthoredMaterialOverrideValue {
    Uniform {
        kind: AuthoredMaterialPropertyKind,
        words: Vec<u32>,
    },
    Texture2d(AssetRef<Texture>),
}

#[derive(Clone, Debug)]
pub struct AuthoredMaterialOverrideSet {
    binding_signature: u64,
    revision: u64,
    values: HashMap<u64, AuthoredMaterialOverrideValue>,
}

impl AuthoredMaterialOverrideSet {
    pub fn binding_signature(&self) -> u64 {
        self.binding_signature
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn uniform(&self, property_key: u64, kind: AuthoredMaterialPropertyKind) -> Option<&[u32]> {
        match self.values.get(&property_key)? {
            AuthoredMaterialOverrideValue::Uniform {
                kind: stored_kind,
                words,
            } if *stored_kind == kind => Some(words),
            _ => None,
        }
    }

    pub fn texture(&self, property_key: u64) -> Option<AssetRef<Texture>> {
        match self.values.get(&property_key)? {
            AuthoredMaterialOverrideValue::Texture2d(texture) => Some(*texture),
            _ => None,
        }
    }

    pub(crate) fn values(&self) -> impl Iterator<Item = (u64, &AuthoredMaterialOverrideValue)> {
        self.values.iter().map(|(key, value)| (*key, value))
    }
}

#[derive(Default)]
pub struct AuthoredMaterialOverrideStore {
    entries: HashMap<MaterialId, AuthoredMaterialOverrideSet>,
    next_revision: u64,
}

impl Resource for AuthoredMaterialOverrideStore {}

impl AuthoredMaterialOverrideStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, material: MaterialId) -> Option<&AuthoredMaterialOverrideSet> {
        self.entries.get(&material)
    }

    pub fn set_uniform(
        &mut self,
        material: MaterialId,
        binding_signature: u64,
        property_key: u64,
        kind: AuthoredMaterialPropertyKind,
        words: &[u32],
    ) -> Result<bool, &'static str> {
        let Some(expected_words) = kind.uniform_word_count() else {
            return Err("texture properties must use the texture override API");
        };
        if words.len() != expected_words {
            return Err("uniform property word count does not match its value kind");
        }
        Ok(self.set(
            material,
            binding_signature,
            property_key,
            AuthoredMaterialOverrideValue::Uniform {
                kind,
                words: words.to_vec(),
            },
        ))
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
            AuthoredMaterialOverrideValue::Texture2d(texture),
        ))
    }

    pub fn clear(
        &mut self,
        material: MaterialId,
        binding_signature: u64,
    ) -> Result<bool, &'static str> {
        let Some(current) = self.entries.get(&material) else {
            return Ok(false);
        };
        if current.binding_signature != binding_signature {
            return Err("material binding signature does not match existing overrides");
        }
        Ok(self.entries.remove(&material).is_some())
    }

    fn set(
        &mut self,
        material: MaterialId,
        binding_signature: u64,
        property_key: u64,
        value: AuthoredMaterialOverrideValue,
    ) -> bool {
        if self
            .entries
            .get(&material)
            .is_some_and(|entry| entry.binding_signature != binding_signature)
        {
            self.entries.remove(&material);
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
            });
        entry.revision = revision;
        entry.values.insert(property_key, value);
        true
    }
}
