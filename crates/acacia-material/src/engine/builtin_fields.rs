//! Engine-facing reflection over built-in material scalar and color fields,
//! including byte offsets for conflict/range tracking and PBR lobe updates.

use acacia_core::Color;

use crate::lit::LitMaterial;
use crate::material::{
    AlphaMode, MATERIAL_FLAG_ANISOTROPY, MATERIAL_FLAG_CLEARCOAT, MATERIAL_FLAG_SHEEN, MATERIAL_FLAG_SPECULAR,
    MATERIAL_FLAG_TRANSMISSION, MATERIAL_LOBE_FLAGS, Material,
};
use crate::pbr::PbrMaterial;
use crate::stylized::StylizedMaterial;
use crate::unlit::UnlitMaterial;

/// Kind of value held by a built-in material field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinFieldKind {
    Float,
    Rgba,
    Rgb,
    AlphaCutoff,
}

/// Typed value read from or written to a built-in material field.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BuiltinFieldValue {
    Float(f32),
    Rgba(Color),
    Rgb([f32; 3]),
    AlphaCutoff(f32),
}

/// Engine handle to one built-in material field, with byte range metadata.
#[derive(Debug, Clone, Copy)]
pub struct BuiltinMaterialField {
    read: fn(&dyn Material) -> Option<BuiltinFieldValue>,
    write: fn(&mut dyn Material, BuiltinFieldValue) -> Option<()>,
    offset: u64,
    bytes: u64,
    kind: BuiltinFieldKind,
    updates_pbr_lobes: bool,
}

impl BuiltinMaterialField {
    pub fn kind(&self) -> BuiltinFieldKind {
        self.kind
    }

    pub fn byte_range(&self) -> (u64, u64) {
        (self.offset, self.bytes)
    }

    pub fn read(&self, material: &dyn Material) -> Option<BuiltinFieldValue> {
        (self.read)(material)
    }

    pub fn write(&self, material: &mut dyn Material, value: BuiltinFieldValue) -> Option<()> {
        (self.write)(material, value)?;
        if self.updates_pbr_lobes
            && let Some(pbr) = material.as_any_mut().downcast_mut::<PbrMaterial>()
        {
            refresh_pbr_lobe_flags(pbr);
        }
        Some(())
    }
}

trait MaterialFieldCodec: Sized {
    const KIND: BuiltinFieldKind;
    fn read_field(self) -> Option<BuiltinFieldValue>;
    fn decode_field(value: BuiltinFieldValue) -> Option<Self>;
}

impl MaterialFieldCodec for f32 {
    const KIND: BuiltinFieldKind = BuiltinFieldKind::Float;
    fn read_field(self) -> Option<BuiltinFieldValue> {
        Some(BuiltinFieldValue::Float(self))
    }
    fn decode_field(value: BuiltinFieldValue) -> Option<Self> {
        match value {
            BuiltinFieldValue::Float(v) => Some(v),
            _ => None,
        }
    }
}

impl MaterialFieldCodec for Color {
    const KIND: BuiltinFieldKind = BuiltinFieldKind::Rgba;
    fn read_field(self) -> Option<BuiltinFieldValue> {
        Some(BuiltinFieldValue::Rgba(self))
    }
    fn decode_field(value: BuiltinFieldValue) -> Option<Self> {
        match value {
            BuiltinFieldValue::Rgba(c) => Some(c),
            _ => None,
        }
    }
}

impl MaterialFieldCodec for [f32; 3] {
    const KIND: BuiltinFieldKind = BuiltinFieldKind::Rgb;
    fn read_field(self) -> Option<BuiltinFieldValue> {
        Some(BuiltinFieldValue::Rgb(self))
    }
    fn decode_field(value: BuiltinFieldValue) -> Option<Self> {
        match value {
            BuiltinFieldValue::Rgb(c) => Some(c),
            _ => None,
        }
    }
}

impl MaterialFieldCodec for AlphaMode {
    const KIND: BuiltinFieldKind = BuiltinFieldKind::AlphaCutoff;
    fn read_field(self) -> Option<BuiltinFieldValue> {
        match self {
            Self::Cutoff(v) => Some(BuiltinFieldValue::AlphaCutoff(v)),
            _ => None,
        }
    }
    fn decode_field(value: BuiltinFieldValue) -> Option<Self> {
        match value {
            BuiltinFieldValue::AlphaCutoff(v) => Some(Self::Cutoff(v)),
            _ => None,
        }
    }
}

macro_rules! field_entry {
    ($material:ty, $field:ident, $value:ty, $lobes:expr) => {
        BuiltinMaterialField {
            read: |m| m.as_any().downcast_ref::<$material>()?.$field.read_field(),
            write: |m, v| {
                m.as_any_mut().downcast_mut::<$material>()?.$field = <$value>::decode_field(v)?;
                Some(())
            },
            offset: core::mem::offset_of!($material, $field) as u64,
            bytes: core::mem::size_of::<$value>() as u64,
            kind: <$value>::KIND,
            updates_pbr_lobes: $lobes,
        }
    };
}

macro_rules! match_fields {
    (
        $material:ty, $name:expr;
        floats [$($float:ident),*];
        rgba [$($color:ident),*];
        rgb [$($rgb:ident),*];
        lobes [$($lobe:literal),*]
    ) => {{
        const LOBE_FIELDS: &[&str] = &[$($lobe),*];
        let updates_lobes = LOBE_FIELDS.contains(&$name);
        match $name {
            $(stringify!($float) => Some(field_entry!($material, $float, f32, updates_lobes)),)*
            $(stringify!($color) => Some(field_entry!($material, $color, Color, updates_lobes)),)*
            $(stringify!($rgb) => Some(field_entry!($material, $rgb, [f32; 3], updates_lobes)),)*
            "alpha_cutoff" => Some(field_entry!($material, alpha_mode, AlphaMode, false)),
            _ => None,
        }
    }};
}

/// Resolve a named built-in material field for engine animation or tweening.
pub fn resolve(material: &dyn Material, name: &str) -> Option<BuiltinMaterialField> {
    if material.as_any().is::<UnlitMaterial>() {
        match_fields!(UnlitMaterial, name; floats [uv_rotation]; rgba [base_color]; rgb []; lobes [])
    } else if material.as_any().is::<LitMaterial>() {
        match_fields!(LitMaterial, name; floats [shininess]; rgba [base_color]; rgb []; lobes [])
    } else if material.as_any().is::<PbrMaterial>() {
        match_fields!(PbrMaterial, name;
            floats [metallic, roughness, normal_scale, occlusion_strength, emissive_strength, uv_rotation,
                clearcoat, clearcoat_roughness, sheen_roughness, ior, specular, transmission, thickness,
                attenuation_distance, anisotropy_strength, anisotropy_rotation];
            rgba [base_color];
            rgb [emissive_color, sheen_color, specular_color, attenuation_color];
            lobes [
                "clearcoat", "sheen_color", "ior", "specular", "specular_color", "transmission",
                "anisotropy_strength"
            ])
    } else if material.as_any().is::<StylizedMaterial>() {
        match_fields!(StylizedMaterial, name;
            floats [
                shadow_strength, shadow_threshold, shadow_softness, matcap_strength, rim_strength,
                rim_width, outline_width
            ];
            rgba [base_color, shade_color, rim_color, outline_color];
            rgb [];
            lobes [])
    } else {
        None
    }
}

/// Recompute PBR extension lobe flags from the current parameter and texture state.
pub fn refresh_pbr_lobe_flags(material: &mut PbrMaterial) {
    let flags = [
        (
            material.clearcoat > 0.0 || material.clearcoat_texture.is_some(),
            MATERIAL_FLAG_CLEARCOAT,
        ),
        (
            material.sheen_color.iter().any(|v| *v > 0.0) || material.sheen_color_texture.is_some(),
            MATERIAL_FLAG_SHEEN,
        ),
        (
            material.ior != 1.5
                || material.specular != 1.0
                || material.specular_color != [1.0; 3]
                || material.specular_texture.is_some(),
            MATERIAL_FLAG_SPECULAR,
        ),
        (
            material.transmission > 0.0 || material.transmission_texture.is_some(),
            MATERIAL_FLAG_TRANSMISSION,
        ),
        (
            material.anisotropy_strength != 0.0 || material.anisotropy_texture.is_some(),
            MATERIAL_FLAG_ANISOTROPY,
        ),
    ]
    .into_iter()
    .fold(0, |flags, (enabled, bit)| flags | if enabled { bit } else { 0 });
    material.lobe_flags = (material.lobe_flags & !MATERIAL_LOBE_FLAGS) | flags;
}
