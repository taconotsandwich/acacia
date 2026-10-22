use std::collections::BTreeSet;
use std::io::Cursor;

use acacia_asset::AssetRegistryError;
use image::{Rgba, RgbaImage};

use crate::document::{
    ColorSpace, MaterialPipeline, ModelDocument, ModelMaterial, ModelTexture, TextureBinding,
    TextureSource,
};

fn index(binding: &Option<TextureBinding>) -> Option<usize> {
    binding
        .as_ref()
        .map(|TextureBinding::Texture(index)| *index)
}

pub(crate) fn pack_pbr_textures(
    doc: &mut ModelDocument,
) -> Result<BTreeSet<usize>, AssetRegistryError> {
    let original_count = doc.textures.len();
    for material_index in 0..doc.materials.len() {
        let material = &doc.materials[material_index];
        if material.pipeline() != MaterialPipeline::Pbr {
            continue;
        }
        let lobe_flags = authored_lobe_flags(material);
        let mut material_samplers = material.ext.samplers;
        let sampler_slots = [
            (
                index(&material.textures.albedo).is_some(),
                material_samplers.base_color,
                0,
            ),
            (
                index(&material.textures.alpha).is_some(),
                material_samplers.alpha,
                0,
            ),
            (
                index(&material.textures.normal).is_some(),
                material_samplers.normal,
                1,
            ),
            (
                index(&material.textures.metallic_roughness).is_some(),
                material_samplers.metallic_roughness,
                2,
            ),
            (
                index(&material.textures.occlusion).is_some(),
                material_samplers.occlusion,
                2,
            ),
            (
                index(&material.textures.emissive).is_some(),
                material_samplers.emissive,
                3,
            ),
            (
                material.ext.clearcoat_texture.is_some(),
                material_samplers.clearcoat,
                2,
            ),
            (
                material.ext.clearcoat_roughness_texture.is_some(),
                material_samplers.clearcoat_roughness,
                2,
            ),
            (
                material.ext.clearcoat_normal_texture.is_some(),
                material_samplers.clearcoat_normal,
                1,
            ),
            (
                material.ext.sheen_color_texture.is_some(),
                material_samplers.sheen_color,
                0,
            ),
            (
                material.ext.sheen_roughness_texture.is_some(),
                material_samplers.sheen_roughness,
                0,
            ),
            (
                material.ext.specular_texture.is_some()
                    || material.ext.specular_color_texture.is_some(),
                material_samplers.specular,
                0,
            ),
            (
                material.ext.transmission_texture.is_some(),
                material_samplers.transmission,
                2,
            ),
            (
                material.ext.thickness_texture.is_some(),
                material_samplers.thickness,
                2,
            ),
            (
                material.ext.anisotropy_texture.is_some(),
                material_samplers.anisotropy,
                2,
            ),
        ];
        let shared: [_; 4] = std::array::from_fn(|group| {
            sampler_slots
                .iter()
                .find(|&&(bound, _, slot_group)| bound && slot_group == group)
                .and_then(|&(_, sampler, _)| sampler)
        });
        if sampler_slots.iter().any(|&(bound, sampler, group)| {
            bound && sampler.unwrap_or_default() != shared[group].unwrap_or_default()
        }) {
            doc.diagnostics.push(format!("material {material_index}: PBR textures share four GPU samplers; using the first bound map in each group"));
        }
        material_samplers.base_color = shared[0];
        material_samplers.sheen_color = shared[0];
        material_samplers.specular = shared[0];
        material_samplers.normal = shared[1];
        material_samplers.clearcoat_normal = shared[1];
        material_samplers.metallic_roughness = shared[2];
        material_samplers.clearcoat = shared[2];
        material_samplers.transmission = shared[2];
        material_samplers.anisotropy = shared[2];
        material_samplers.emissive = shared[3];
        let textures = &material.textures;
        let ext = &material.ext;
        let groups = [
            (
                index(&textures.albedo),
                index(&textures.alpha),
                Packing::Base,
            ),
            (
                index(&textures.metallic_roughness),
                index(&textures.occlusion),
                Packing::Orm,
            ),
            (
                ext.clearcoat_texture,
                ext.clearcoat_roughness_texture,
                Packing::Coat,
            ),
            (
                ext.sheen_color_texture,
                ext.sheen_roughness_texture,
                Packing::Sheen,
            ),
            (
                ext.specular_color_texture,
                ext.specular_texture,
                Packing::Specular,
            ),
            (
                ext.transmission_texture,
                ext.thickness_texture,
                Packing::Volume,
            ),
        ];
        let mut packed = [None; 6];
        for (slot, (first, second, packing)) in groups.into_iter().enumerate() {
            packed[slot] = pack_slot(&mut doc.textures, first, second, packing)?;
        }
        let material = &mut doc.materials[material_index];
        material.ext.lobe_flags = Some(lobe_flags);
        material.ext.samplers = material_samplers;
        material.textures.albedo = packed[0].map(TextureBinding::Texture);
        material.textures.alpha = None;
        material.textures.metallic_roughness = packed[1].map(TextureBinding::Texture);
        material.textures.occlusion = None;
        material.ext.clearcoat_texture = packed[2];
        material.ext.clearcoat_roughness_texture = None;
        material.ext.sheen_color_texture = packed[3];
        material.ext.sheen_roughness_texture = None;
        material.ext.specular_texture = packed[4];
        material.ext.specular_color_texture = None;
        material.ext.transmission_texture = packed[5];
        material.ext.thickness_texture = None;
    }
    Ok((original_count..doc.textures.len()).collect())
}

fn authored_lobe_flags(material: &ModelMaterial) -> u32 {
    let ext = &material.ext;
    let active = [
        ext.clearcoat.unwrap_or(0.0) > 0.0 || ext.clearcoat_texture.is_some(),
        ext.sheen_color
            .unwrap_or([0.0; 3])
            .iter()
            .any(|&value| value > 0.0)
            || ext.sheen_color_texture.is_some(),
        ext.transmission.unwrap_or(0.0) > 0.0 || ext.transmission_texture.is_some(),
        ext.ior.unwrap_or(1.5).max(1.0) != 1.5
            || ext.specular.unwrap_or(1.0).clamp(0.0, 1.0) != 1.0
            || ext
                .specular_color
                .unwrap_or([1.0; 3])
                .map(|value| value.max(0.0))
                != [1.0; 3]
            || ext.specular_texture.is_some()
            || ext.specular_color_texture.is_some(),
        ext.anisotropy_strength.unwrap_or(0.0).clamp(-1.0, 1.0) != 0.0
            || ext.anisotropy_texture.is_some(),
    ];
    active
        .into_iter()
        .enumerate()
        .fold(0, |flags, (index, active)| {
            flags | (u32::from(active) << (index + 1))
        })
}

#[derive(Clone, Copy)]
enum Packing {
    Base,
    Orm,
    Coat,
    Sheen,
    Specular,
    Volume,
}

impl Packing {
    fn pixel(self, first: [u8; 4], second: [u8; 4]) -> [u8; 4] {
        match self {
            Self::Base => [
                first[0],
                first[1],
                first[2],
                ((u32::from(first[3]) * u32::from(second[0]) + 127) / 255) as u8,
            ],
            Self::Orm => [second[0], first[1], first[2], 255],
            Self::Coat | Self::Volume => [first[0], second[1], 255, 255],
            Self::Sheen | Self::Specular => [first[0], first[1], first[2], second[3]],
        }
    }

    fn color_space(self) -> ColorSpace {
        match self {
            Self::Base | Self::Sheen | Self::Specular => ColorSpace::Srgb,
            Self::Orm | Self::Coat | Self::Volume => ColorSpace::Linear,
        }
    }
}

fn pack_slot(
    textures: &mut Vec<ModelTexture>,
    first: Option<usize>,
    second: Option<usize>,
    packing: Packing,
) -> Result<Option<usize>, AssetRegistryError> {
    if first.is_none() && second.is_none() {
        return Ok(None);
    }
    if first == second
        && !matches!(packing, Packing::Base)
        && first.is_some_and(|index| {
            matches!(
                textures.get(index).map(|texture| &texture.source),
                Some(TextureSource::Asset { .. })
            )
        })
    {
        return Ok(first);
    }
    if second.is_none()
        && first.is_some_and(|index| {
            matches!(
                textures.get(index).map(|texture| &texture.source),
                Some(TextureSource::Asset { .. })
            )
        })
    {
        return Ok(first);
    }
    if matches!(packing, Packing::Base) && second.is_none() {
        return Ok(first);
    }
    let decode = |index: Option<usize>| -> Result<Option<RgbaImage>, AssetRegistryError> {
        let Some(index) = index else {
            return Ok(None);
        };
        let source = &textures
            .get(index)
            .ok_or_else(|| {
                AssetRegistryError::Import(format!("PBR texture index {index} is out of range"))
            })?
            .source;
        match source {
            TextureSource::Embedded { bytes, .. } => image::load_from_memory(bytes)
                .map(|image| Some(image.to_rgba8()))
                .map_err(|error| AssetRegistryError::Import(format!("PBR texture decode: {error}"))),
            TextureSource::Asset { .. } => Err(AssetRegistryError::Import(
                "PBR channel packing requires source pixels; assign one prepacked texture instead of separate asset overrides".into(),
            )),
        }
    };
    let first_image = decode(first)?;
    let second_image = decode(second)?;
    let (width, height) = first_image
        .iter()
        .chain(second_image.iter())
        .fold((1, 1), |(width, height), image| {
            (width.max(image.width()), height.max(image.height()))
        });
    let resize = |image: Option<RgbaImage>| {
        image.map(|image| {
            image::imageops::resize(&image, width, height, image::imageops::FilterType::Triangle)
        })
    };
    let first_image = resize(first_image);
    let second_image = resize(second_image);
    let pixels = RgbaImage::from_fn(width, height, |x, y| {
        let sample = |image: &Option<RgbaImage>| {
            image
                .as_ref()
                .map_or([255; 4], |image| image.get_pixel(x, y).0)
        };
        Rgba(packing.pixel(sample(&first_image), sample(&second_image)))
    });
    let mut bytes = Cursor::new(Vec::new());
    pixels
        .write_to(&mut bytes, image::ImageFormat::Png)
        .map_err(|error| AssetRegistryError::Import(format!("PBR texture encode: {error}")))?;
    let index = textures.len();
    textures.push(ModelTexture {
        source: TextureSource::Embedded {
            bytes: bytes.into_inner(),
            suggested_name: Some("packed.png".into()),
        },
        sampler: None,
        color_space: packing.color_space(),
    });
    Ok(Some(index))
}

#[cfg(test)]
#[path = "tests/packing/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/packing/import_tests/mod.rs"]
mod import_tests;
