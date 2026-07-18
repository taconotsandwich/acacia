impl<'a> Builder<'a> {
    fn diagnose_texture_transform(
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
                format!(
                    "the {selected_slot} slot selected because no base-color texture is authored"
                )
            };
            self.diagnostics.push(format!(
                "material '{material_name}': KHR_texture_transform on the {slot} slot differs \
                 from {source}; Acacia applies a single transform per material"
            ));
        }
    }

    fn diagnose_extension_texture_transforms(
        &mut self,
        material_name: &str,
        material: &gltf::Material<'a>,
        shared_uv_transform: MaterialUvTransform,
    ) {
        let typed_slots = [
            (
                "KHR_materials_specular.specularTexture",
                material
                    .specular()
                    .and_then(|specular| specular.specular_texture()),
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
                material
                    .volume()
                    .and_then(|volume| volume.thickness_texture()),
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
                let transform = raw_texture_info_transform(texture_info)
                    .unwrap_or(IDENTITY_MATERIAL_UV_TRANSFORM);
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

    fn resolve_slot(
        &mut self,
        override_id: Option<AssetId>,
        texture: Option<gltf::Texture<'a>>,
        color_space: ColorSpace,
    ) -> (Option<TextureBinding>, Option<TextureSampler>) {
        if let Some(id) = override_id {
            return (Some(self.bind_resolved(id)), None);
        }
        if let Some(texture) = texture {
            let sampler = gltf_sampler_to_model(&texture.sampler());
            if let Some(binding) = self.intern_texture(&texture, color_space) {
                return (Some(binding), Some(sampler));
            }
        }
        (None, None)
    }

    fn intern_info_with_sampler(
        &mut self,
        info: Option<gltf::texture::Info<'a>>,
        color_space: ColorSpace,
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

    fn intern_texture_at_with_sampler(
        &mut self,
        index: Option<usize>,
        color_space: ColorSpace,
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

    fn diagnose_shared_extension_samplers(
        &mut self,
        material_name: &str,
        samplers: &MaterialSamplers,
    ) {
        let shared = [
            ("specular", samplers.specular),
            ("transmission", samplers.transmission),
            ("thickness", samplers.thickness),
            ("anisotropy", samplers.anisotropy),
        ];
        let Some((selected_slot, selected)) = shared
            .iter()
            .find_map(|(slot, sampler)| sampler.map(|sampler| (*slot, sampler)))
        else {
            return;
        };
        let divergent = shared
            .iter()
            .filter_map(|(slot, sampler)| {
                sampler
                    .filter(|sampler| *sampler != selected)
                    .map(|_| *slot)
            })
            .collect::<Vec<_>>();
        if !divergent.is_empty() {
            self.diagnostics.push(format!(
                "material '{material_name}': extension texture samplers differ across the shared \
                 specular/transmission/thickness/anisotropy GPU sampler binding; using the \
                 {selected_slot} sampler for {}",
                divergent.join(", ")
            ));
        }
    }

    fn intern_texture(
        &mut self,
        texture: &gltf::Texture<'a>,
        color_space: ColorSpace,
    ) -> Option<TextureBinding> {
        let image_index = texture.source().index();
        let resolved = self.images.get(image_index);

        // A sidecar `[textures]` override wins: bind the project asset instead
        // of embedding the source bytes.
        if let Some(image) = resolved {
            if !image.reference.is_empty() {
                if let Some(id) = self.settings.texture_asset_id(&image.reference) {
                    return Some(TextureBinding::Texture(self.intern_resolved(id)));
                }
            }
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
            self.diagnostics.push(format!(
                "texture {texture_index} references image {image_index} which is out of range; \
                 the slot is left unbound"
            ));
            return None;
        };
        if !image.resolved || image.bytes.is_empty() {
            self.diagnostics.push(format!(
                "texture {texture_index} references image {image_index} which could not be \
                 resolved; the slot is left unbound"
            ));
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
        self.texture_by_gltf
            .insert(texture_index, (doc_index, effective));
        Some(TextureBinding::Texture(doc_index))
    }

    fn bind_resolved(&mut self, id: AssetId) -> TextureBinding {
        TextureBinding::Texture(self.intern_resolved(id))
    }

    fn intern_resolved(&mut self, id: AssetId) -> usize {
        if let Some(&index) = self.texture_by_asset.get(&id) {
            return index;
        }
        let index = self.doc.textures.len();
        self.doc.textures.push(ModelTexture {
            source: TextureSource::External {
                path: String::new(),
                asset_id: Some(id),
            },
            sampler: None,
            color_space: ColorSpace::Srgb,
        });
        self.texture_by_asset.insert(id, index);
        index
    }
}

    // -- Skeleton --------------------------------------------------------
