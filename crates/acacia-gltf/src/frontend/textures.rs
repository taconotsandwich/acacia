use acacia_core::{AssetId, TextureColorSpace};
use acacia_model_import::{ModelTexture, TextureBinding, TextureSampler, TextureSource, effective_color_space};

use super::helpers::{color_space_name, gltf_sampler_to_model, raw_texture_info_transform};
use super::{Builder, IDENTITY_MATERIAL_UV_TRANSFORM, MaterialUvTransform};

impl<'a> Builder<'a> {
    pub(super) fn diagnose_material_uv_sets(&mut self, name: &str, material: &gltf::Material<'a>) {
        let coord = |info: gltf::texture::Info<'a>| {
            info.texture_transform()
                .and_then(|transform| transform.tex_coord())
                .unwrap_or_else(|| info.tex_coord())
        };
        let pbr = material.pbr_metallic_roughness();
        let mut sets = Vec::new();
        sets.extend(pbr.base_color_texture().map(coord));
        sets.extend(pbr.metallic_roughness_texture().map(coord));
        sets.extend(material.emissive_texture().map(coord));
        if let Some(info) = material.normal_texture() {
            sets.push(
                info.extension_value("KHR_texture_transform")
                    .and_then(|value| value.get("texCoord"))
                    .and_then(|value| value.as_u64())
                    .map_or(info.tex_coord(), |value| value as u32),
            );
        }
        if let Some(info) = material.occlusion_texture() {
            sets.push(
                info.extension_value("KHR_texture_transform")
                    .and_then(|value| value.get("texCoord"))
                    .and_then(|value| value.as_u64())
                    .map_or(info.tex_coord(), |value| value as u32),
            );
        }
        if let Some(specular) = material.specular() {
            sets.extend(specular.specular_texture().map(coord));
            sets.extend(specular.specular_color_texture().map(coord));
        }
        sets.extend(
            material
                .transmission()
                .and_then(|value| value.transmission_texture())
                .map(coord),
        );
        sets.extend(material.volume().and_then(|value| value.thickness_texture()).map(coord));
        for (extension, slots) in [
            (
                "KHR_materials_clearcoat",
                &[
                    "clearcoatTexture",
                    "clearcoatRoughnessTexture",
                    "clearcoatNormalTexture",
                ][..],
            ),
            (
                "KHR_materials_sheen",
                &["sheenColorTexture", "sheenRoughnessTexture"][..],
            ),
            ("KHR_materials_anisotropy", &["anisotropyTexture"][..]),
        ] {
            for slot in slots {
                if let Some(info) = material.extension_value(extension).and_then(|value| value.get(slot)) {
                    let transform = info
                        .get("extensions")
                        .and_then(|value| value.get("KHR_texture_transform"));
                    sets.push(
                        transform
                            .and_then(|value| value.get("texCoord"))
                            .or_else(|| info.get("texCoord"))
                            .and_then(|value| value.as_u64())
                            .unwrap_or(0) as u32,
                    );
                }
            }
        }
        if sets.iter().any(|&set| set != 0) {
            self.diagnostics.push(format!(
                "material '{name}': packed PBR textures use mismatched or unsupported UV sets; all slots use UV set 0"
            ));
        }
    }

    pub(super) fn diagnose_texture_transform(
        &mut self,
        material_name: &str,
        selected_slot: &str,
        selected: Option<MaterialUvTransform>,
        slots: &[(&str, bool, Option<MaterialUvTransform>)],
    ) {
        let selected = selected.unwrap_or(IDENTITY_MATERIAL_UV_TRANSFORM);
        for (slot, present, transform) in slots {
            if !*present || *slot == selected_slot {
                continue;
            }
            let transform = (*transform).unwrap_or(IDENTITY_MATERIAL_UV_TRANSFORM);
            if transform == selected {
                continue;
            }
            let source = if selected_slot == "base-color" {
                "the base-color slot".to_string()
            } else {
                format!("the {selected_slot} slot selected because no base-color texture is authored")
            };
            self.diagnostics.push(format!(
                "material '{material_name}': KHR_texture_transform on the {slot} slot differs \
                 from {source}; Acacia applies a single transform per material"
            ));
        }
    }

    pub(super) fn diagnose_extension_texture_transforms(
        &mut self,
        material_name: &str,
        material: &gltf::Material<'a>,
        shared_uv_transform: MaterialUvTransform,
    ) {
        let typed_slots = [
            (
                "KHR_materials_specular.specularTexture",
                material.specular().and_then(|specular| specular.specular_texture()),
            ),
            (
                "KHR_materials_specular.specularColorTexture",
                material
                    .specular()
                    .and_then(|specular| specular.specular_color_texture()),
            ),
            (
                "KHR_materials_transmission.transmissionTexture",
                material
                    .transmission()
                    .and_then(|transmission| transmission.transmission_texture()),
            ),
            (
                "KHR_materials_volume.thicknessTexture",
                material.volume().and_then(|volume| volume.thickness_texture()),
            ),
        ];
        for (slot, info) in typed_slots {
            let Some(info) = info else {
                continue;
            };
            let transform = info
                .texture_transform()
                .map(|transform| (transform.offset(), transform.rotation(), transform.scale()))
                .unwrap_or(IDENTITY_MATERIAL_UV_TRANSFORM);
            if transform == shared_uv_transform {
                continue;
            }
            self.diagnostics.push(format!(
                "material '{material_name}': {slot} uses a UV transform that differs from \
                 Acacia's selected shared material transform; extension texture slots cannot be \
                 transformed independently"
            ));
        }

        for (extension, slots) in [
            (
                "KHR_materials_clearcoat",
                &[
                    "clearcoatTexture",
                    "clearcoatRoughnessTexture",
                    "clearcoatNormalTexture",
                ][..],
            ),
            (
                "KHR_materials_sheen",
                &["sheenColorTexture", "sheenRoughnessTexture"][..],
            ),
            ("KHR_materials_anisotropy", &["anisotropyTexture"][..]),
        ] {
            let Some(value) = material.extension_value(extension) else {
                continue;
            };
            for slot in slots {
                let Some(texture_info) = value.get(slot) else {
                    continue;
                };
                let transform = raw_texture_info_transform(texture_info).unwrap_or(IDENTITY_MATERIAL_UV_TRANSFORM);
                if transform == shared_uv_transform {
                    continue;
                }
                self.diagnostics.push(format!(
                    "material '{material_name}': {extension}.{slot} uses a UV transform that \
                     differs from Acacia's selected shared material transform; extension texture \
                     slots cannot be transformed independently"
                ));
            }
        }
    }

    // -- Textures --------------------------------------------------------

    pub(super) fn resolve_slot(
        &mut self,
        override_id: Option<AssetId>,
        texture: Option<gltf::Texture<'a>>,
        color_space: TextureColorSpace,
    ) -> (Option<TextureBinding>, Option<TextureSampler>) {
        if let Some(bound) = self.doc.bind_override_slot(&mut self.texture_by_asset, override_id) {
            return bound;
        }
        if let Some(texture) = texture {
            let sampler = gltf_sampler_to_model(&texture.sampler());
            if let Some(binding) = self.intern_texture(&texture, color_space) {
                return (Some(binding), Some(sampler));
            }
        }
        (None, None)
    }

    pub(super) fn intern_info_with_sampler(
        &mut self,
        info: Option<gltf::texture::Info<'a>>,
        color_space: TextureColorSpace,
    ) -> (Option<usize>, Option<TextureSampler>) {
        let Some(texture) = info.map(|info| info.texture()) else {
            return (None, None);
        };
        let sampler = gltf_sampler_to_model(&texture.sampler());
        let index = match self.intern_texture(&texture, color_space) {
            Some(TextureBinding::Texture(index)) => Some(index),
            _ => None,
        };
        (index, index.map(|_| sampler))
    }

    pub(super) fn intern_texture_at_with_sampler(
        &mut self,
        index: Option<usize>,
        color_space: TextureColorSpace,
    ) -> (Option<usize>, Option<TextureSampler>) {
        let Some(index) = index else {
            return (None, None);
        };
        let document = self.document;
        let Some(texture) = document.textures().nth(index) else {
            return (None, None);
        };
        let sampler = gltf_sampler_to_model(&texture.sampler());
        let index = match self.intern_texture(&texture, color_space) {
            Some(TextureBinding::Texture(index)) => Some(index),
            _ => None,
        };
        (index, index.map(|_| sampler))
    }

    fn intern_texture(
        &mut self,
        texture: &gltf::Texture<'a>,
        color_space: TextureColorSpace,
    ) -> Option<TextureBinding> {
        let image_index = texture.source().index();
        let resolved = self.images.get(image_index);

        // A configured texture override binds the project asset instead of
        // embedding the source bytes.
        if let Some(image) = resolved
            && !image.reference.is_empty()
            && let Some(id) = self.settings.texture_asset_id(&image.reference)
        {
            return Some(TextureBinding::Texture(
                self.doc.intern_resolved(&mut self.texture_by_asset, id),
            ));
        }

        let effective = effective_color_space(self.settings, color_space);
        let texture_index = texture.index();
        if let Some(&(doc_index, existing)) = self.texture_by_gltf.get(&texture_index) {
            if existing != effective {
                self.diagnostics.push(format!(
                    "texture {texture_index} is sampled in both {} and {} color spaces; \
                     keeping {}",
                    color_space_name(existing),
                    color_space_name(effective),
                    color_space_name(existing),
                ));
            }
            return Some(TextureBinding::Texture(doc_index));
        }

        let Some(image) = resolved else {
            self.error.get_or_insert_with(|| {
                format!("glTF texture {texture_index} references image {image_index} which is out of range")
            });
            return None;
        };
        if image.bytes.is_empty() {
            self.error
                .get_or_insert_with(|| format!("glTF texture {texture_index} references empty image {image_index}"));
            return None;
        }

        let sampler = gltf_sampler_to_model(&texture.sampler());
        let doc_index = self.doc.textures.len();
        self.doc.textures.push(ModelTexture {
            source: TextureSource::Embedded {
                bytes: image.bytes.clone(),
                suggested_name: image.suggested_name.clone(),
            },
            sampler: Some(sampler),
            color_space: effective,
        });
        self.texture_by_gltf.insert(texture_index, (doc_index, effective));
        Some(TextureBinding::Texture(doc_index))
    }
}

// -- Skeleton --------------------------------------------------------
