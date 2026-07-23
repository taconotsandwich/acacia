impl<'a> Builder<'a> {
    fn read_material_uv_transform(
        &mut self,
        material_name: &str,
        slot: &str,
        map: &MaterialMap,
    ) -> Option<MaterialUvTransform> {
        let texture = map.texture.as_ref()?;
        match decompose_texture_uv_transform(texture.as_ref()) {
            Ok(transform) => Some(transform),
            Err(reason) => {
                self.doc.diagnostics.push(format!(
                    "material '{material_name}': FBX UV transform on the {slot} texture cannot \
                     be represented by Acacia's shared tiling/rotation/offset: {reason}"
                ));
                None
            }
        }
    }

    fn diagnose_uv_transform_divergence(
        &mut self,
        material_name: &str,
        shared_slot: &str,
        base: MaterialUvTransform,
        slots: &[(&str, Option<MaterialUvTransform>)],
    ) {
        for (slot, transform) in slots {
            let Some(transform) = transform else {
                continue;
            };
            if *slot != shared_slot && !transform.approx_eq(base) {
                self.doc.diagnostics.push(format!(
                    "material '{material_name}': FBX UV transform on the {slot} texture differs \
                     from the selected {shared_slot} texture; Acacia applies the {shared_slot} \
                     transform to all material slots"
                ));
            }
        }
    }

    fn resolve_slot(
        &mut self,
        override_id: Option<AssetId>,
        map: &MaterialMap,
        color_space: ColorSpace,
    ) -> (Option<TextureBinding>, Option<TextureSampler>) {
        if let Some(id) = override_id {
            return (Some(self.bind_resolved(id)), None);
        }
        self.bind_map_texture(map, color_space)
    }

    fn resolve_index(
        &mut self,
        map: &MaterialMap,
        color_space: ColorSpace,
    ) -> (Option<usize>, Option<TextureSampler>) {
        let (binding, sampler) = self.bind_map_texture(map, color_space);
        match binding {
            Some(TextureBinding::Texture(index)) => (Some(index), sampler),
            _ => (None, None),
        }
    }

    fn bind_map_texture(
        &mut self,
        map: &MaterialMap,
        color_space: ColorSpace,
    ) -> (Option<TextureBinding>, Option<TextureSampler>) {
        let settings = self.settings;
        let Some(tex_ref) = map.texture.as_ref() else {
            return (None, None);
        };
        let texture: &Texture = tex_ref.as_ref();
        let sampler = texture_sampler(texture);
        let reference = texture_reference(texture);
        if let Some(id) = settings.texture_asset_id(&reference) {
            let index = self.intern_resolved(id);
            self.doc.textures[index].sampler = Some(sampler);
            return (Some(TextureBinding::Texture(index)), Some(sampler));
        }
        let effective = effective_color_space(settings, color_space);
        let element_id = texture.element.element_id;
        // ufbx embeds texture bytes for FBX; for OBJ the importer resolves and
        // reads the external image itself and supplies the bytes here.
        if !texture.content.is_empty() {
            let index = self.intern_embedded(
                element_id,
                texture.content.to_vec(),
                file_name(&reference),
                effective,
            );
            self.doc.textures[index].sampler = Some(sampler);
            return (Some(TextureBinding::Texture(index)), Some(sampler));
        }
        if let Some(external) = self.external_textures.get(&element_id) {
            let bytes = external.bytes.clone();
            let suggested_name = external.suggested_name.clone();
            let index = self.intern_embedded(element_id, bytes, suggested_name, effective);
            self.doc.textures[index].sampler = Some(sampler);
            return (Some(TextureBinding::Texture(index)), Some(sampler));
        }
        self.error.get_or_insert_with(|| {
            format!(
                "texture {} has no loaded bytes or resolved asset reference",
                texture.element.element_id
            )
        });
        (None, None)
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
            self.doc.diagnostics.push(format!(
                "material '{material_name}': extension texture samplers differ across the shared \
                 specular/transmission/thickness/anisotropy GPU sampler binding; using the \
                 {selected_slot} sampler for {}",
                divergent.join(", ")
            ));
        }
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
            source: TextureSource::Asset { asset_id: id },
            sampler: None,
            color_space: ColorSpace::Srgb,
        });
        self.texture_by_asset.insert(id, index);
        index
    }

    fn intern_embedded(
        &mut self,
        element_id: u32,
        bytes: Vec<u8>,
        suggested_name: Option<String>,
        color_space: ColorSpace,
    ) -> usize {
        if let Some(&index) = self.texture_by_embedded.get(&element_id) {
            return index;
        }
        let index = self.doc.textures.len();
        self.doc.textures.push(ModelTexture {
            source: TextureSource::Embedded {
                bytes,
                suggested_name,
            },
            sampler: None,
            color_space,
        });
        self.texture_by_embedded.insert(element_id, index);
        index
    }
}

    // -- Skeleton --------------------------------------------------------
