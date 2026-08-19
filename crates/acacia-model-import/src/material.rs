//! Structured material file writer.
//!
//! Builds the unified `.acaciadata` material envelope through `toml_edit`
//! (rather than string formatting), emitting the pipeline-specific core keys
//! plus only those extension keys that are actually set. The variant is
//! encoded in a leading `type = "..."` header for loader dispatch, which is
//! also the catalog type name the sub-asset is published under.
//!
//! The envelope is then baked into the compiled `acacia_binary` value the
//! runtime and the editor load, exactly as `AcaciadataImporter` bakes a
//! hand-authored `.acaciadata` file: an imported material and an authored one
//! with the same content compile to the same bytes, and neither ships as
//! source text.

use acacia_asset::AssetRegistryError;
use acacia_core::AssetId;
use toml_edit::{value, Array, DocumentMut, InlineTable};

use crate::document::{
    MaterialCore, MaterialPipeline, MaterialSamplers, MaterialTextures, ModelMaterial,
    TextureBinding, TextureSampler,
};

/// The rendered material ready to write as a sub-asset.
pub(crate) struct RenderedMaterial {
    pub(crate) extension: &'static str,
    /// The catalog type name, which is also the envelope's `type` header.
    pub(crate) type_name: &'static str,
    /// The compiled artifact: the envelope baked to an `acacia_binary` value.
    pub(crate) bytes: Vec<u8>,
    pub(crate) dependencies: Vec<AssetId>,
}

/// Render `material` to its compiled `.acaciadata` artifact, resolving
/// texture-slot indices through `texture_ids` (parallel to
/// `ModelDocument::textures`).
pub(crate) fn write_material(
    material: &ModelMaterial,
    texture_ids: &[Option<AssetId>],
) -> Result<RenderedMaterial, AssetRegistryError> {
    let type_name = material.pipeline().type_name();

    let mut doc = DocumentMut::new();
    let mut dependencies = Vec::new();
    doc["type"] = value(type_name);

    doc["base_color"] = value(float_array(material.base_color));
    match &material.core {
        MaterialCore::Pbr {
            metallic,
            roughness,
            emissive_color,
        } => {
            doc["metallic"] = value(*metallic as f64);
            doc["roughness"] = value(*roughness as f64);
            doc["emissive_color"] = value(float_array(*emissive_color));
            doc["alpha_mode"] = value(material.alpha_mode.as_str());
            doc["tiling"] = value(float_array(material.tiling));
            doc["offset"] = value(float_array(material.offset));
        }
        MaterialCore::Unlit => {
            doc["alpha_mode"] = value(material.alpha_mode.as_str());
            doc["tiling"] = value(float_array(material.tiling));
            doc["offset"] = value(float_array(material.offset));
        }
        MaterialCore::Stylized {
            shade_color,
            rim_color,
            outline_color,
            shadow_strength,
            shadow_threshold,
            shadow_softness,
            matcap_strength,
            rim_strength,
            rim_width,
            outline_width,
        } => {
            doc["shade_color"] = value(float_array(*shade_color));
            doc["rim_color"] = value(float_array(*rim_color));
            doc["outline_color"] = value(float_array(*outline_color));
            doc["alpha_mode"] = value(material.alpha_mode.as_str());
            doc["tiling"] = value(float_array(material.tiling));
            doc["offset"] = value(float_array(material.offset));
            doc["shadow_strength"] = value(*shadow_strength as f64);
            doc["shadow_threshold"] = value(*shadow_threshold as f64);
            doc["shadow_softness"] = value(*shadow_softness as f64);
            doc["matcap_strength"] = value(*matcap_strength as f64);
            doc["rim_strength"] = value(*rim_strength as f64);
            doc["rim_width"] = value(*rim_width as f64);
            doc["outline_width"] = value(*outline_width as f64);
        }
    }

    write_texture_slots(
        &mut doc,
        &mut dependencies,
        texture_ids,
        &material.textures,
        material.pipeline(),
    );
    write_extensions(&mut doc, &mut dependencies, texture_ids, material);

    dependencies.sort_by_key(|asset_id| asset_id.to_string());
    dependencies.dedup();

    let envelope = doc.to_string();
    let value = toml::from_str::<acacia_binary::Value>(&envelope).map_err(|error| {
        AssetRegistryError::Import(format!("failed to bake the {type_name} envelope: {error}"))
    })?;

    Ok(RenderedMaterial {
        extension: "acaciadata",
        type_name,
        bytes: acacia_binary::binary_value::encode(&value),
        dependencies,
    })
}

fn write_texture_slots(
    doc: &mut DocumentMut,
    dependencies: &mut Vec<AssetId>,
    texture_ids: &[Option<AssetId>],
    textures: &MaterialTextures,
    pipeline: MaterialPipeline,
) {
    write_slot(
        doc,
        dependencies,
        texture_ids,
        &textures.albedo,
        "albedo_texture",
    );
    match pipeline {
        MaterialPipeline::Pbr => {
            write_slot(
                doc,
                dependencies,
                texture_ids,
                &textures.normal,
                "normal_texture",
            );
            write_slot(
                doc,
                dependencies,
                texture_ids,
                &textures.metallic_roughness,
                "metallic_roughness_texture",
            );
            write_slot(
                doc,
                dependencies,
                texture_ids,
                &textures.occlusion,
                "occlusion_texture",
            );
            write_slot(
                doc,
                dependencies,
                texture_ids,
                &textures.emissive,
                "emissive_texture",
            );
            write_slot(
                doc,
                dependencies,
                texture_ids,
                &textures.alpha,
                "alpha_texture",
            );
        }
        MaterialPipeline::Unlit => {}
        MaterialPipeline::Stylized => {
            write_slot(
                doc,
                dependencies,
                texture_ids,
                &textures.normal,
                "normal_texture",
            );
            write_slot(
                doc,
                dependencies,
                texture_ids,
                &textures.shade,
                "shade_texture",
            );
            write_slot(
                doc,
                dependencies,
                texture_ids,
                &textures.shade_mask,
                "shade_mask_texture",
            );
            write_slot(
                doc,
                dependencies,
                texture_ids,
                &textures.matcap,
                "matcap_texture",
            );
            write_slot(
                doc,
                dependencies,
                texture_ids,
                &textures.matcap_mask,
                "matcap_mask_texture",
            );
        }
    }
}

fn write_extensions(
    doc: &mut DocumentMut,
    dependencies: &mut Vec<AssetId>,
    texture_ids: &[Option<AssetId>],
    material: &ModelMaterial,
) {
    let ext = &material.ext;
    if let Some(double_sided) = ext.double_sided {
        doc["double_sided"] = value(double_sided);
    }
    write_samplers(doc, &ext.samplers);
    if let Some(uv_rotation) = ext.uv_rotation {
        doc["uv_rotation"] = value(uv_rotation as f64);
    }
    if let Some(ior) = ext.ior {
        doc["ior"] = value(ior as f64);
    }
    if let Some(specular) = ext.specular {
        doc["specular"] = value(specular as f64);
    }
    if let Some(color) = ext.specular_color {
        doc["specular_color"] = value(float_array(color));
    }
    write_ext_texture(
        doc,
        dependencies,
        texture_ids,
        ext.specular_texture,
        "specular_texture",
    );
    write_ext_texture(
        doc,
        dependencies,
        texture_ids,
        ext.specular_color_texture,
        "specular_color_texture",
    );
    if let Some(transmission) = ext.transmission {
        doc["transmission"] = value(transmission as f64);
    }
    write_ext_texture(
        doc,
        dependencies,
        texture_ids,
        ext.transmission_texture,
        "transmission_texture",
    );
    if let Some(thickness) = ext.thickness {
        doc["thickness"] = value(thickness as f64);
    }
    write_ext_texture(
        doc,
        dependencies,
        texture_ids,
        ext.thickness_texture,
        "thickness_texture",
    );
    if let Some(color) = ext.attenuation_color {
        doc["attenuation_color"] = value(float_array(color));
    }
    if let Some(distance) = ext.attenuation_distance {
        doc["attenuation_distance"] = value(distance as f64);
    }
    if let Some(clearcoat) = ext.clearcoat {
        doc["clearcoat"] = value(clearcoat as f64);
    }
    if let Some(roughness) = ext.clearcoat_roughness {
        doc["clearcoat_roughness"] = value(roughness as f64);
    }
    write_ext_texture(
        doc,
        dependencies,
        texture_ids,
        ext.clearcoat_texture,
        "clearcoat_texture",
    );
    write_ext_texture(
        doc,
        dependencies,
        texture_ids,
        ext.clearcoat_roughness_texture,
        "clearcoat_roughness_texture",
    );
    write_ext_texture(
        doc,
        dependencies,
        texture_ids,
        ext.clearcoat_normal_texture,
        "clearcoat_normal_texture",
    );
    if let Some(color) = ext.sheen_color {
        doc["sheen_color"] = value(float_array(color));
    }
    if let Some(roughness) = ext.sheen_roughness {
        doc["sheen_roughness"] = value(roughness as f64);
    }
    write_ext_texture(
        doc,
        dependencies,
        texture_ids,
        ext.sheen_color_texture,
        "sheen_color_texture",
    );
    write_ext_texture(
        doc,
        dependencies,
        texture_ids,
        ext.sheen_roughness_texture,
        "sheen_roughness_texture",
    );
    if let Some(strength) = ext.anisotropy_strength {
        doc["anisotropy_strength"] = value(strength as f64);
    }
    if let Some(rotation) = ext.anisotropy_rotation {
        doc["anisotropy_rotation"] = value(rotation as f64);
    }
    write_ext_texture(
        doc,
        dependencies,
        texture_ids,
        ext.anisotropy_texture,
        "anisotropy_texture",
    );
    if let Some(strength) = ext.emissive_strength {
        doc["emissive_strength"] = value(strength as f64);
    }
}

fn write_samplers(doc: &mut DocumentMut, samplers: &MaterialSamplers) {
    write_sampler(doc, "base_color_sampler", samplers.base_color);
    write_sampler(doc, "normal_sampler", samplers.normal);
    write_sampler(
        doc,
        "metallic_roughness_sampler",
        samplers.metallic_roughness,
    );
    write_sampler(doc, "occlusion_sampler", samplers.occlusion);
    write_sampler(doc, "emissive_sampler", samplers.emissive);
    write_sampler(doc, "alpha_sampler", samplers.alpha);
    write_sampler(doc, "clearcoat_sampler", samplers.clearcoat);
    write_sampler(
        doc,
        "clearcoat_roughness_sampler",
        samplers.clearcoat_roughness,
    );
    write_sampler(doc, "clearcoat_normal_sampler", samplers.clearcoat_normal);
    write_sampler(doc, "sheen_color_sampler", samplers.sheen_color);
    write_sampler(doc, "sheen_roughness_sampler", samplers.sheen_roughness);
    write_sampler(doc, "specular_sampler", samplers.specular);
    write_sampler(doc, "transmission_sampler", samplers.transmission);
    write_sampler(doc, "thickness_sampler", samplers.thickness);
    write_sampler(doc, "anisotropy_sampler", samplers.anisotropy);
}

fn write_sampler(doc: &mut DocumentMut, key: &str, sampler: Option<TextureSampler>) {
    let Some(sampler) = sampler else {
        return;
    };
    let mut table = InlineTable::new();
    table.insert("wrap_u", sampler.wrap_u.as_str().into());
    table.insert("wrap_v", sampler.wrap_v.as_str().into());
    table.insert("mag", sampler.mag.as_str().into());
    table.insert("min", sampler.min.as_str().into());
    table.insert("mip", sampler.mip.as_str().into());
    doc[key] = value(table);
}

fn write_slot(
    doc: &mut DocumentMut,
    dependencies: &mut Vec<AssetId>,
    texture_ids: &[Option<AssetId>],
    binding: &Option<TextureBinding>,
    field: &str,
) {
    match binding {
        Some(TextureBinding::Texture(index)) => {
            if let Some(Some(asset_id)) = texture_ids.get(*index) {
                doc[field] = value(asset_id.to_string());
                dependencies.push(*asset_id);
            }
        }
        None => {}
    }
}

fn write_ext_texture(
    doc: &mut DocumentMut,
    dependencies: &mut Vec<AssetId>,
    texture_ids: &[Option<AssetId>],
    index: Option<usize>,
    field: &str,
) {
    let Some(index) = index else {
        return;
    };
    if let Some(Some(asset_id)) = texture_ids.get(index) {
        doc[field] = value(asset_id.to_string());
        dependencies.push(*asset_id);
    }
}

fn float_array<const N: usize>(values: [f32; N]) -> Array {
    values.iter().map(|component| *component as f64).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{
        MaterialExt, MaterialSamplers, SamplerFilter, SamplerWrap, TextureSampler,
    };

    /// Decode a compiled material artifact the way every loader does. A
    /// material the importer wrote as source text fails here, as it fails in
    /// the runtime.
    fn decode_artifact(bytes: &[u8]) -> acacia_binary::Table {
        let value = acacia_binary::binary_value::decode(bytes)
            .expect("the material artifact is a baked acacia_binary value");
        match value {
            acacia_binary::Value::Table(table) => table,
            other => panic!("a material envelope decodes to a table, got {other:?}"),
        }
    }

    fn material_with_core(core: MaterialCore) -> ModelMaterial {
        ModelMaterial {
            base_color: [1.0, 1.0, 1.0, 1.0],
            alpha_mode: "opaque".to_string(),
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            core,
            textures: MaterialTextures::default(),
            ext: MaterialExt::default(),
        }
    }

    /// A material sub-asset carries one type name: it is the `type` header of
    /// the `.acaciadata` envelope and the catalog type name the asset is
    /// published under. The runtime hydrates materials by the catalog name and
    /// the editor dispatches on the header, so a material whose two names
    /// differ loads as neither and never reaches `MaterialStore`.
    #[test]
    fn catalog_type_name_is_the_envelope_type_header() {
        let cores = [
            MaterialCore::Pbr {
                metallic: 0.0,
                roughness: 0.5,
                emissive_color: [0.0, 0.0, 0.0],
            },
            MaterialCore::Unlit,
            MaterialCore::Stylized {
                shade_color: [0.5, 0.5, 0.5, 1.0],
                rim_color: [1.0, 1.0, 1.0, 1.0],
                outline_color: [0.0, 0.0, 0.0, 1.0],
                shadow_strength: 1.0,
                shadow_threshold: 0.5,
                shadow_softness: 0.1,
                matcap_strength: 0.0,
                rim_strength: 0.0,
                rim_width: 1.0,
                outline_width: 0.0,
            },
        ];

        for core in cores {
            let material = material_with_core(core);
            let pipeline = material.pipeline();
            let rendered = write_material(&material, &[]).expect("the material renders");
            let parsed = decode_artifact(&rendered.bytes);
            assert_eq!(
                parsed.get("type").and_then(|v| v.as_str()),
                Some(rendered.type_name),
                "{pipeline:?} publishes a catalog type name its envelope header does not match"
            );
        }
    }

    #[test]
    fn writes_extensions_only_when_set_and_samplers_inline() {
        let texture_id = AssetId::new();
        let material = ModelMaterial {
            base_color: [0.8, 0.8, 0.8, 1.0],
            alpha_mode: "opaque".to_string(),
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            core: MaterialCore::Pbr {
                metallic: 0.0,
                roughness: 0.5,
                emissive_color: [0.0, 0.0, 0.0],
            },
            textures: MaterialTextures {
                albedo: Some(TextureBinding::Texture(0)),
                ..MaterialTextures::default()
            },
            ext: MaterialExt {
                ior: Some(1.45),
                clearcoat: Some(0.8),
                emissive_strength: Some(2.0),
                samplers: MaterialSamplers {
                    base_color: Some(TextureSampler {
                        wrap_u: SamplerWrap::Clamp,
                        wrap_v: SamplerWrap::Mirror,
                        mag: SamplerFilter::Nearest,
                        min: SamplerFilter::Linear,
                        mip: SamplerFilter::Nearest,
                    }),
                    clearcoat: Some(TextureSampler {
                        wrap_u: SamplerWrap::Mirror,
                        wrap_v: SamplerWrap::Clamp,
                        mag: SamplerFilter::Linear,
                        min: SamplerFilter::Nearest,
                        mip: SamplerFilter::Linear,
                    }),
                    ..MaterialSamplers::default()
                },
                ..MaterialExt::default()
            },
        };

        let rendered =
            write_material(&material, &[Some(texture_id)]).expect("the material renders");
        assert_eq!(rendered.type_name, "acacia.material.pbrmaterial");
        assert_eq!(rendered.extension, "acaciadata");
        assert_eq!(rendered.dependencies, vec![texture_id]);

        let parsed = decode_artifact(&rendered.bytes);
        assert_eq!(
            parsed.get("type").and_then(|v| v.as_str()),
            Some("acacia.material.pbrmaterial")
        );
        assert_eq!(
            parsed.get("albedo_texture").and_then(|v| v.as_str()),
            Some(texture_id.to_string().as_str())
        );
        assert!(parsed.contains_key("ior"));
        assert!(parsed.contains_key("clearcoat"));
        assert!(parsed.contains_key("emissive_strength"));
        // Unset extension keys must be absent.
        assert!(!parsed.contains_key("transmission"));
        assert!(!parsed.contains_key("sheen_color"));
        assert!(!parsed.contains_key("double_sided"));

        // The sampler is an inline table with the loader's field spellings.
        let sampler = parsed
            .get("base_color_sampler")
            .and_then(|v| v.as_table())
            .expect("base_color_sampler inline table");
        assert_eq!(
            sampler.get("wrap_u").and_then(|v| v.as_str()),
            Some("clamp")
        );
        assert_eq!(
            sampler.get("wrap_v").and_then(|v| v.as_str()),
            Some("mirror")
        );
        assert_eq!(sampler.get("mag").and_then(|v| v.as_str()), Some("nearest"));
        assert_eq!(sampler.get("min").and_then(|v| v.as_str()), Some("linear"));

        let clearcoat_sampler = parsed
            .get("clearcoat_sampler")
            .and_then(|v| v.as_table())
            .expect("clearcoat_sampler inline table");
        assert_eq!(
            clearcoat_sampler.get("wrap_u").and_then(|v| v.as_str()),
            Some("mirror")
        );
        assert_eq!(
            clearcoat_sampler.get("min").and_then(|v| v.as_str()),
            Some("nearest")
        );
    }
}
