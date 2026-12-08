use super::*;
use crate::document::{MaterialExt, MaterialSamplers, MaterialTextures, ModelMaterial, TextureSampler};

#[test]
fn imported_all_lobe_material_has_ten_maps_and_preserves_channels() {
    let mut doc = ModelDocument::default();
    let input: Vec<[u8; 4]> = (0..16)
        .map(|index| [11 + index * 7, 37 + index * 5, 61 + index * 3, 73 + index * 9])
        .collect();
    for pixel in &input {
        let image = RgbaImage::from_pixel(2, 2, Rgba(*pixel));
        let mut bytes = Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        doc.textures.push(ModelTexture {
            source: TextureSource::Embedded {
                bytes: bytes.into_inner(),
                suggested_name: None,
            },
            sampler: None,
            color_space: TextureColorSpace::Linear,
        });
    }
    doc.materials.push(ModelMaterial {
        textures: MaterialTextures {
            albedo: Some(TextureBinding::Texture(0)),
            normal: Some(TextureBinding::Texture(1)),
            metallic_roughness: Some(TextureBinding::Texture(2)),
            occlusion: Some(TextureBinding::Texture(3)),
            emissive: Some(TextureBinding::Texture(4)),
            alpha: Some(TextureBinding::Texture(5)),
            ..Default::default()
        },
        ext: MaterialExt {
            clearcoat_texture: Some(6),
            clearcoat_roughness_texture: Some(7),
            clearcoat_normal_texture: Some(8),
            sheen_color_texture: Some(9),
            sheen_roughness_texture: Some(10),
            specular_color_texture: Some(11),
            specular_texture: Some(12),
            transmission_texture: Some(13),
            thickness_texture: Some(14),
            anisotropy_texture: Some(15),
            ..Default::default()
        },
        ..Default::default()
    });
    let packed = pack_pbr_textures(&mut doc).unwrap();
    assert_eq!(packed.len(), 6);
    let material = &doc.materials[0];
    let texture_ids = (0..doc.textures.len())
        .map(|_| Some(acacia_core::AssetId::new()))
        .collect::<Vec<_>>();
    let rendered = crate::material::write_material(material, &texture_ids).unwrap();
    assert_eq!(rendered.dependencies.len(), 10);
    let expected = [
        (index(&material.textures.albedo).unwrap(), Packing::Base, 0, 5),
        (
            index(&material.textures.metallic_roughness).unwrap(),
            Packing::Orm,
            2,
            3,
        ),
        (material.ext.clearcoat_texture.unwrap(), Packing::Coat, 6, 7),
        (material.ext.sheen_color_texture.unwrap(), Packing::Sheen, 9, 10),
        (material.ext.specular_texture.unwrap(), Packing::Specular, 11, 12),
        (material.ext.transmission_texture.unwrap(), Packing::Volume, 13, 14),
    ];
    for (slot, packing, first, second) in expected {
        let TextureSource::Embedded { bytes, .. } = &doc.textures[slot].source else {
            panic!("packed image");
        };
        let actual = image::load_from_memory(bytes).unwrap().to_rgba8();
        assert_eq!(actual.dimensions(), (2, 2));
        for pixel in actual.pixels() {
            assert_eq!(pixel.0, packing.pixel(input[first], input[second]));
        }
        assert_eq!(doc.textures[slot].color_space, packing.color_space());
    }
}

#[test]
fn secondary_masks_preserve_inactive_lobes_after_packing() {
    let mut bytes = Cursor::new(Vec::new());
    RgbaImage::from_pixel(1, 1, Rgba([83, 127, 191, 229]))
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    let mut doc = ModelDocument {
        textures: vec![ModelTexture {
            source: TextureSource::Embedded {
                bytes: bytes.into_inner(),
                suggested_name: None,
            },
            sampler: None,
            color_space: TextureColorSpace::Linear,
        }],
        materials: vec![ModelMaterial {
            ext: MaterialExt {
                clearcoat_roughness_texture: Some(0),
                sheen_roughness_texture: Some(0),
                thickness_texture: Some(0),
                ..Default::default()
            },
            ..Default::default()
        }],
        ..Default::default()
    };
    pack_pbr_textures(&mut doc).unwrap();
    let ids = vec![Some(acacia_core::AssetId::new()); doc.textures.len()];
    let rendered = crate::material::write_material(&doc.materials[0], &ids).unwrap();
    let value = acacia_binary::binary_value::decode(&rendered.bytes).unwrap();
    assert_eq!(value.get("lobe_flags").and_then(|value| value.as_integer()), Some(0));
}

#[test]
fn an_imported_index_of_refraction_alone_engages_no_lobe() {
    let mut doc = ModelDocument {
        materials: vec![ModelMaterial {
            ext: MaterialExt {
                ior: Some(2.4),
                ..Default::default()
            },
            ..Default::default()
        }],
        ..Default::default()
    };
    pack_pbr_textures(&mut doc).unwrap();
    let rendered = crate::material::write_material(&doc.materials[0], &[]).unwrap();
    let value = acacia_binary::binary_value::decode(&rendered.bytes).unwrap();
    assert_eq!(value.get("lobe_flags").and_then(|value| value.as_integer()), Some(0));
    assert_eq!(
        value.get("ior").and_then(acacia_binary::Value::as_float),
        Some(2.4f32 as f64)
    );
}

#[test]
fn specular_color_texture_sampler_and_sheen_color_factor_work_without_companion_maps() {
    let mut bytes = Cursor::new(Vec::new());
    RgbaImage::from_pixel(1, 1, Rgba([200, 150, 100, 255]))
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    let custom_sampler = TextureSampler {
        wrap_u: acacia_core::TextureWrapMode::Clamp,
        ..Default::default()
    };
    let mut doc = ModelDocument {
        textures: vec![ModelTexture {
            source: TextureSource::Embedded {
                bytes: bytes.into_inner(),
                suggested_name: None,
            },
            sampler: None,
            color_space: TextureColorSpace::Srgb,
        }],
        materials: vec![ModelMaterial {
            ext: MaterialExt {
                specular_color_texture: Some(0),
                sheen_color: Some([0.5, 0.25, 0.1]),
                samplers: MaterialSamplers {
                    specular: Some(custom_sampler),
                    ..Default::default()
                },
                ..Default::default()
            },
            ..Default::default()
        }],
        ..Default::default()
    };

    pack_pbr_textures(&mut doc).unwrap();

    let material = &doc.materials[0];
    assert_eq!(material.ext.samplers.specular, Some(custom_sampler));
    assert_eq!(material.ext.lobe_flags.unwrap_or(0) & (1 << 2), 1 << 2);
}
