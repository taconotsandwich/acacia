//! Hand-authored inspector field descriptors for editable material assets.
//!
//! The editor inspects `.acaciadata` material source files (TOML) directly so a
//! material's parameters can be edited in place. Each descriptor maps one
//! user-meaningful TOML key onto an inspector row (label + editor widget kind)
//! and is keyed off the file's `type = "..."` header:
//!
//! * `acacia.material.unlit`
//! * `acacia.material.pbr`
//! * `acacia.material.stylized`
//!
//! SOURCE OF TRUTH: `crates/acacia-material/src/loader.rs`. The `MaterialDef`,
//! `PbrMaterialDef`, and `StylizedMaterialDef` structs there define the real
//! schema (field names, defaults, and the `parse_alpha_mode` grammar). These
//! descriptors are a *hand-mirrored copy* so editor-core does not have to pull
//! in the heavy `acacia-material` crate. That decoupling means a field added to
//! the loader will silently not appear in the inspector until mirrored here —
//! this drift risk is accepted deliberately. Keep this file in sync by hand when
//! the loader changes.

use acacia_api_desc::{DescriptorKey, DescriptorRef, FieldType};

/// TOML `type` header for the unlit material variant.
pub const MATERIAL_TYPE_UNLIT: &str = "acacia.material.unlitmaterial";
/// TOML `type` header for the PBR material variant.
pub const MATERIAL_TYPE_PBR: &str = "acacia.material.pbrmaterial";
/// TOML `type` header for the stylized material variant.
pub const MATERIAL_TYPE_STYLIZED: &str = "acacia.material.stylizedmaterial";

/// One editable material field: the TOML key it reads/writes (also its inspector
/// `field_key`), the human label, and the value type that drives both the editor
/// widget and value parsing/validation.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialFieldDescriptor {
    /// The TOML key in the `.acaciadata` document. Doubles as the inspector
    /// row's `field_key`, so the write path can recover the key verbatim.
    pub key: &'static str,
    /// Inspector row label.
    pub label: &'static str,
    /// The field's value type (parsing + widget kind).
    pub ty: FieldType,
}

impl MaterialFieldDescriptor {
    const fn new(key: &'static str, label: &'static str, ty: FieldType) -> Self {
        Self { key, label, ty }
    }
}

/// `alpha_mode` is a free-form string whose legal values are defined by
/// `parse_alpha_mode` in the loader: `opaque`, `blend`, or `cutoff:<float>`.
/// Modeled as a plain string row; the write path validates the grammar.
fn alpha_mode_field() -> MaterialFieldDescriptor {
    MaterialFieldDescriptor::new("alpha_mode", "Alpha Mode", FieldType::String)
}

/// Texture references are asset-id strings (or absent). The descriptor carries
/// the canonical `Texture` catalog key so the inspector picker is strictly
/// filtered to texture assets; an empty value clears the key.
fn texture_field(key: &'static str, label: &'static str) -> MaterialFieldDescriptor {
    MaterialFieldDescriptor::new(
        key,
        label,
        FieldType::AssetRef {
            asset_type: Some(DescriptorRef::new(
                DescriptorKey::new("acacia.image.texture").expect("Texture catalog key is valid"),
            )),
        },
    )
}

fn unlit_fields() -> Vec<MaterialFieldDescriptor> {
    vec![
        MaterialFieldDescriptor::new("base_color", "Base Color", FieldType::Color),
        alpha_mode_field(),
        texture_field("albedo_texture", "Albedo Texture"),
        MaterialFieldDescriptor::new("tiling", "Tiling", FieldType::Vec2),
        MaterialFieldDescriptor::new("offset", "Offset", FieldType::Vec2),
    ]
}

fn pbr_fields() -> Vec<MaterialFieldDescriptor> {
    vec![
        MaterialFieldDescriptor::new("base_color", "Base Color", FieldType::Color),
        MaterialFieldDescriptor::new("metallic", "Metallic", FieldType::F32),
        MaterialFieldDescriptor::new("roughness", "Roughness", FieldType::F32),
        alpha_mode_field(),
        texture_field("albedo_texture", "Albedo Texture"),
        texture_field("normal_texture", "Normal Texture"),
        texture_field("metallic_roughness_texture", "Metallic/Roughness Texture"),
        texture_field("occlusion_texture", "Occlusion Texture"),
        texture_field("emissive_texture", "Emissive Texture"),
        texture_field("alpha_texture", "Alpha Texture"),
        MaterialFieldDescriptor::new("emissive_color", "Emissive Color", FieldType::Color),
        MaterialFieldDescriptor::new("normal_scale", "Normal Scale", FieldType::F32),
        MaterialFieldDescriptor::new("occlusion_strength", "Occlusion Strength", FieldType::F32),
        MaterialFieldDescriptor::new("emissive_strength", "Emissive Strength", FieldType::F32),
        MaterialFieldDescriptor::new("tiling", "Tiling", FieldType::Vec2),
        MaterialFieldDescriptor::new("offset", "Offset", FieldType::Vec2),
    ]
}

fn stylized_fields() -> Vec<MaterialFieldDescriptor> {
    vec![
        MaterialFieldDescriptor::new("base_color", "Base Color", FieldType::Color),
        MaterialFieldDescriptor::new("shade_color", "Shade Color", FieldType::Color),
        MaterialFieldDescriptor::new("rim_color", "Rim Color", FieldType::Color),
        MaterialFieldDescriptor::new("outline_color", "Outline Color", FieldType::Color),
        alpha_mode_field(),
        texture_field("albedo_texture", "Albedo Texture"),
        texture_field("normal_texture", "Normal Texture"),
        texture_field("shade_texture", "Shade Texture"),
        texture_field("shade_mask_texture", "Shade Mask Texture"),
        texture_field("matcap_texture", "Matcap Texture"),
        texture_field("matcap_mask_texture", "Matcap Mask Texture"),
        MaterialFieldDescriptor::new("tiling", "Tiling", FieldType::Vec2),
        MaterialFieldDescriptor::new("offset", "Offset", FieldType::Vec2),
        MaterialFieldDescriptor::new("shadow_strength", "Shadow Strength", FieldType::F32),
        MaterialFieldDescriptor::new("shadow_threshold", "Shadow Threshold", FieldType::F32),
        MaterialFieldDescriptor::new("shadow_softness", "Shadow Softness", FieldType::F32),
        MaterialFieldDescriptor::new("matcap_strength", "Matcap Strength", FieldType::F32),
        MaterialFieldDescriptor::new("rim_strength", "Rim Strength", FieldType::F32),
        MaterialFieldDescriptor::new("rim_width", "Rim Width", FieldType::F32),
        MaterialFieldDescriptor::new("outline_width", "Outline Width", FieldType::F32),
        MaterialFieldDescriptor::new("double_sided", "Double Sided", FieldType::Bool),
    ]
}

/// Editable field descriptors for the material whose `type` header is
/// `material_type`, or `None` if the header is not a known material variant.
pub fn material_fields(material_type: &str) -> Option<Vec<MaterialFieldDescriptor>> {
    match material_type {
        MATERIAL_TYPE_UNLIT => Some(unlit_fields()),
        MATERIAL_TYPE_PBR => Some(pbr_fields()),
        MATERIAL_TYPE_STYLIZED => Some(stylized_fields()),
        _ => None,
    }
}

/// Whether `material_type` names a known editable material variant.
pub fn is_material_type(material_type: &str) -> bool {
    matches!(
        material_type,
        MATERIAL_TYPE_UNLIT | MATERIAL_TYPE_PBR | MATERIAL_TYPE_STYLIZED
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(material_type: &str) -> Vec<&'static str> {
        material_fields(material_type)
            .unwrap()
            .into_iter()
            .map(|field| field.key)
            .collect()
    }

    #[test]
    fn unlit_descriptor_mirrors_loader() {
        // Every user-meaningful key on `MaterialDef` (loader.rs).
        assert_eq!(
            keys(MATERIAL_TYPE_UNLIT),
            vec![
                "base_color",
                "alpha_mode",
                "albedo_texture",
                "tiling",
                "offset"
            ],
        );
    }

    #[test]
    fn pbr_descriptor_mirrors_loader() {
        // Every user-meaningful key on `PbrMaterialDef` (loader.rs).
        assert_eq!(
            keys(MATERIAL_TYPE_PBR),
            vec![
                "base_color",
                "metallic",
                "roughness",
                "alpha_mode",
                "albedo_texture",
                "normal_texture",
                "metallic_roughness_texture",
                "occlusion_texture",
                "emissive_texture",
                "alpha_texture",
                "emissive_color",
                "normal_scale",
                "occlusion_strength",
                "emissive_strength",
                "tiling",
                "offset",
            ],
        );
    }

    #[test]
    fn stylized_descriptor_mirrors_loader() {
        // Every user-meaningful key on `StylizedMaterialDef` (loader.rs).
        assert_eq!(
            keys(MATERIAL_TYPE_STYLIZED),
            vec![
                "base_color",
                "shade_color",
                "rim_color",
                "outline_color",
                "alpha_mode",
                "albedo_texture",
                "normal_texture",
                "shade_texture",
                "shade_mask_texture",
                "matcap_texture",
                "matcap_mask_texture",
                "tiling",
                "offset",
                "shadow_strength",
                "shadow_threshold",
                "shadow_softness",
                "matcap_strength",
                "rim_strength",
                "rim_width",
                "outline_width",
                "double_sided",
            ],
        );
    }

    #[test]
    fn unknown_material_type_has_no_fields() {
        assert!(material_fields("acacia.material.bogus").is_none());
        assert!(material_fields("").is_none());
        assert!(!is_material_type("acacia.material.bogus"));
        assert!(is_material_type(MATERIAL_TYPE_PBR));
    }

    #[test]
    fn color_and_vec_fields_use_expected_types() {
        let fields = material_fields(MATERIAL_TYPE_PBR).unwrap();
        let by_key = |key: &str| fields.iter().find(|field| field.key == key).unwrap();
        assert_eq!(by_key("base_color").ty, FieldType::Color);
        assert_eq!(by_key("metallic").ty, FieldType::F32);
        assert_eq!(by_key("tiling").ty, FieldType::Vec2);
        assert_eq!(by_key("alpha_mode").ty, FieldType::String);
        match &by_key("albedo_texture").ty {
            FieldType::AssetRef {
                asset_type: Some(asset_type),
            } => assert_eq!(asset_type.key.as_str(), "acacia.image.texture"),
            other => panic!("expected typed Texture AssetRef, got {other:?}"),
        }
        for key in [
            "normal_texture",
            "metallic_roughness_texture",
            "occlusion_texture",
            "emissive_texture",
            "alpha_texture",
        ] {
            match &by_key(key).ty {
                FieldType::AssetRef {
                    asset_type: Some(asset_type),
                } => assert_eq!(asset_type.key.as_str(), "acacia.image.texture"),
                other => panic!("expected typed Texture AssetRef for {key}, got {other:?}"),
            }
        }
    }
}
