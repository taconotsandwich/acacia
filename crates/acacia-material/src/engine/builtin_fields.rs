//! Engine-facing access to the overridable properties of the built-in
//! material kinds by property key: each uniform property read and written
//! as packed words, and the texture slot each texture property fills. The
//! tables are generated from the `[[material_properties]]` table of
//! `crates/acacia-bindgen/api/material.toml`.

use acacia_core::{AlphaMode, Color, MaterialPipelineKind};
use acacia_render3d::{
    MaterialPropertyKey, lit_material_keys, pbr_material_keys, stylized_material_keys, unlit_material_keys,
};

use crate::lit::LitMaterial;
use crate::material::Material;
use crate::pbr::PbrMaterial;
use crate::stylized::StylizedMaterial;
use crate::unlit::UnlitMaterial;

/// One uniform property of a built-in kind, read and written as the words
/// `MaterialPropertyKind::pack_uniform_words` packs, the words past the
/// kind's count zero.
#[derive(Debug, Clone, Copy)]
pub struct BuiltinMaterialField {
    read: fn(&dyn Material) -> Option<[u32; 4]>,
    write: fn(&mut dyn Material, [u32; 4]) -> Option<()>,
}

impl BuiltinMaterialField {
    /// The material's own value; `None` for a material of another kind, or
    /// for `alpha_cutoff` on a material that is not in `Cutoff` mode.
    pub fn read(&self, material: &dyn Material) -> Option<[u32; 4]> {
        (self.read)(material)
    }

    /// Write `words` into the material; `None` for a material of another
    /// kind. It changes a value and never the material's routing: its lobe
    /// flags stay, and `alpha_cutoff` replaces only a `Cutoff` material's
    /// cutoff.
    pub fn write(&self, material: &mut dyn Material, words: [u32; 4]) -> Option<()> {
        (self.write)(material, words)
    }
}

/// The uniform property `key` of the built-in kind `kind`.
pub fn field(kind: MaterialPipelineKind, key: MaterialPropertyKey) -> Option<BuiltinMaterialField> {
    material_fields(kind)
        .iter()
        .find(|(field_key, _)| *field_key == key)
        .map(|&(_, field)| field)
}

/// The texture slot the texture property `key` of the built-in kind `kind`
/// fills, in the order of the kind's texture bindings.
pub fn texture_slot(kind: MaterialPipelineKind, key: MaterialPropertyKey) -> Option<usize> {
    material_textures(kind)
        .iter()
        .find(|(slot_key, _)| *slot_key == key)
        .map(|&(_, slot)| slot)
}

/// A material field's value as packed words.
trait FieldWords: Sized {
    fn to_words(&self) -> [u32; 4];
    fn from_words(words: [u32; 4]) -> Self;
}

impl FieldWords for f32 {
    fn to_words(&self) -> [u32; 4] {
        [self.to_bits(), 0, 0, 0]
    }
    fn from_words(words: [u32; 4]) -> Self {
        f32::from_bits(words[0])
    }
}

impl FieldWords for [f32; 2] {
    fn to_words(&self) -> [u32; 4] {
        [self[0].to_bits(), self[1].to_bits(), 0, 0]
    }
    fn from_words(words: [u32; 4]) -> Self {
        [f32::from_bits(words[0]), f32::from_bits(words[1])]
    }
}

impl FieldWords for [f32; 3] {
    fn to_words(&self) -> [u32; 4] {
        [self[0].to_bits(), self[1].to_bits(), self[2].to_bits(), 0]
    }
    fn from_words(words: [u32; 4]) -> Self {
        [
            f32::from_bits(words[0]),
            f32::from_bits(words[1]),
            f32::from_bits(words[2]),
        ]
    }
}

impl FieldWords for Color {
    fn to_words(&self) -> [u32; 4] {
        [
            self.r().to_bits(),
            self.g().to_bits(),
            self.b().to_bits(),
            self.a().to_bits(),
        ]
    }
    fn from_words(words: [u32; 4]) -> Self {
        acacia_core::engine::color(
            f32::from_bits(words[0]),
            f32::from_bits(words[1]),
            f32::from_bits(words[2]),
            f32::from_bits(words[3]),
        )
    }
}

macro_rules! field_entry {
    ($material:ty, $field:ident, $value:ty) => {
        BuiltinMaterialField {
            read: |m| Some(m.as_any().downcast_ref::<$material>()?.$field.to_words()),
            write: |m, words| {
                m.as_any_mut().downcast_mut::<$material>()?.$field = <$value>::from_words(words);
                Some(())
            },
        }
    };
}

/// One row of the generated field table: the property `$field` of
/// `$material` under `$key`, read and written as its descriptor kind.
/// `alpha_cutoff` is the payload of `AlphaMode::Cutoff`, so it lives in the
/// `alpha_mode` field and exists only in that mode.
macro_rules! builtin_field {
    ($material:ty, $key:path, alpha_cutoff, float) => {
        (
            $key,
            BuiltinMaterialField {
                read: |m| match m.as_any().downcast_ref::<$material>()?.alpha_mode {
                    AlphaMode::Cutoff(cutoff) => Some(cutoff.to_words()),
                    AlphaMode::Opaque | AlphaMode::Blend => None,
                },
                write: |m, words| {
                    if let AlphaMode::Cutoff(cutoff) = &mut m.as_any_mut().downcast_mut::<$material>()?.alpha_mode {
                        *cutoff = f32::from_words(words);
                    }
                    Some(())
                },
            },
        )
    };
    ($material:ty, $key:path, $field:ident, float) => {
        ($key, field_entry!($material, $field, f32))
    };
    ($material:ty, $key:path, $field:ident, vec2) => {
        ($key, field_entry!($material, $field, [f32; 2]))
    };
    ($material:ty, $key:path, $field:ident, vec3) => {
        ($key, field_entry!($material, $field, [f32; 3]))
    };
    ($material:ty, $key:path, $field:ident, color) => {
        ($key, field_entry!($material, $field, Color))
    };
}

include!("../../../../bindings/output/builtin_material_fields.rs");

#[cfg(test)]
#[path = "../tests/engine/builtin_fields/mod.rs"]
mod tests;
