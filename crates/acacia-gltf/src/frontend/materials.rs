impl<'a> Builder<'a> {
    fn build_materials(&mut self) {
        if !self.settings.import_materials {
            return;
        }
        let document = self.document;
        let materials: Vec<gltf::Material<'a>> = document.materials().collect();
        for material in &materials {
            if let Some(index) = material.index() {
                let model = self.material_to_model(material);
                let doc_index = self.doc.materials.len();
                self.material_index.insert(index, doc_index);
                self.doc.materials.push(model);
            }
        }
    }

    fn material_slot_for(&mut self, material: &gltf::Material<'a>) -> Option<usize> {
        if !self.settings.import_materials {
            return None;
        }
        match material.index() {
            Some(index) => self.material_index.get(&index).copied(),
            None => {
                if let Some(existing) = self.default_material {
                    return Some(existing);
                }
                let model = self.material_to_model(material);
                let doc_index = self.doc.materials.len();
                self.doc.materials.push(model);
                self.default_material = Some(doc_index);
                Some(doc_index)
            }
        }
    }

    fn material_to_model(&mut self, material: &gltf::Material<'a>) -> ModelMaterial {
        let name = material_name(material);
        let over = self.settings.material_settings(&name).cloned();
        let pbr = material.pbr_metallic_roughness();

        let base_color = over
            .as_ref()
            .map(|o| o.base_color)
            .unwrap_or_else(|| pbr.base_color_factor());
        let alpha_mode = over
            .as_ref()
            .map(|o| o.alpha_mode.clone())
            .unwrap_or_else(|| gltf_alpha_mode(material));

        let base_texture = pbr.base_color_texture();
        let base_transform = base_texture
            .as_ref()
            .and_then(|info| info.texture_transform())
            .map(|tt| (tt.offset(), tt.rotation(), tt.scale()));
        let normal_texture = material.normal_texture();
        let metallic_roughness_texture = pbr.metallic_roughness_texture();
        let occlusion_texture = material.occlusion_texture();
        let emissive_texture = material.emissive_texture();
        let core_transforms = [
            (
                "normal",
                normal_texture.is_some()
                    || over
                        .as_ref()
                        .and_then(|settings| settings.normal_texture)
                        .is_some(),
                normal_texture.as_ref().and_then(|info| {
                    info.extension_value("KHR_texture_transform")
                        .map(parse_raw_texture_transform)
                }),
            ),
            (
                "metallic_roughness",
                metallic_roughness_texture.is_some()
                    || over
                        .as_ref()
                        .and_then(|settings| settings.metallic_roughness_texture)
                        .is_some(),
                metallic_roughness_texture
                    .as_ref()
                    .and_then(|info| info.texture_transform())
                    .map(|tt| (tt.offset(), tt.rotation(), tt.scale())),
            ),
            (
                "occlusion",
                occlusion_texture.is_some()
                    || over
                        .as_ref()
                        .and_then(|settings| settings.occlusion_texture)
                        .is_some(),
                occlusion_texture.as_ref().and_then(|info| {
                    info.extension_value("KHR_texture_transform")
                        .map(parse_raw_texture_transform)
                }),
            ),
            (
                "emissive",
                emissive_texture.is_some()
                    || over
                        .as_ref()
                        .and_then(|settings| settings.emissive_texture)
                        .is_some(),
                emissive_texture
                    .as_ref()
                    .and_then(|info| info.texture_transform())
                    .map(|tt| (tt.offset(), tt.rotation(), tt.scale())),
            ),
        ];
        let has_base_texture = base_texture.is_some()
            || over
                .as_ref()
                .and_then(|settings| settings.albedo_texture)
                .is_some();
        let (transform_source, selected_transform) = if has_base_texture {
            ("base-color", base_transform)
        } else {
            core_transforms
                .iter()
                .find(|(_, present, _)| *present)
                .map(|(slot, _, transform)| (*slot, *transform))
                .unwrap_or(("base-color", None))
        };
        let shared_uv_transform = selected_transform.unwrap_or(IDENTITY_MATERIAL_UV_TRANSFORM);
        let (tt_offset, tt_rotation, tt_scale) = shared_uv_transform;
        self.diagnose_texture_transform(
            &name,
            transform_source,
            selected_transform,
            &core_transforms,
        );
        let tiling = over.as_ref().map(|o| o.tiling).unwrap_or(tt_scale);
        let offset = over.as_ref().map(|o| o.offset).unwrap_or(tt_offset);

        let pipeline = self.effective_pipeline(material);

        let core = match pipeline {
            MaterialPipeline::Pbr => {
                let metallic = over
                    .as_ref()
                    .map(|o| o.metallic)
                    .unwrap_or_else(|| pbr.metallic_factor())
                    .clamp(0.0, 1.0);
                let roughness = over
                    .as_ref()
                    .map(|o| o.roughness)
                    .unwrap_or_else(|| pbr.roughness_factor())
                    .clamp(0.04, 1.0);
                let emissive_color = over
                    .as_ref()
                    .map(|o| o.emissive_color)
                    .unwrap_or_else(|| material.emissive_factor());
                MaterialCore::Pbr {
                    metallic,
                    roughness,
                    emissive_color,
                }
            }
            MaterialPipeline::Unlit => MaterialCore::Unlit,
            MaterialPipeline::Stylized => {
                let o = over.as_ref();
                MaterialCore::Stylized {
                    shade_color: o
                        .map(|o| o.shade_color)
                        .unwrap_or([0.72, 0.68, 0.82, 1.0]),
                    rim_color: o
                        .map(|o| o.rim_color)
                        .unwrap_or([0.85, 0.78, 1.0, 1.0]),
                    outline_color: o
                        .map(|o| o.outline_color)
                        .unwrap_or([0.025, 0.023, 0.032, 1.0]),
                    shadow_strength: o.map(|o| o.shadow_strength).unwrap_or(0.45),
                    shadow_threshold: o.map(|o| o.shadow_threshold).unwrap_or(0.55),
                    shadow_softness: o.map(|o| o.shadow_softness).unwrap_or(0.08),
                    matcap_strength: o.map(|o| o.matcap_strength).unwrap_or(0.0),
                    rim_strength: o.map(|o| o.rim_strength).unwrap_or(0.08),
                    rim_width: o.map(|o| o.rim_width).unwrap_or(1.8),
                    outline_width: o.map(|o| o.outline_width).unwrap_or(0.0),
                }
            }
        };

        let mut textures = MaterialTextures::default();
        let mut samplers = MaterialSamplers::default();

        let (albedo, albedo_sampler) = self.resolve_slot(
            over.as_ref().and_then(|o| o.albedo_texture),
            pbr.base_color_texture().map(|info| info.texture()),
            ColorSpace::Srgb,
        );
        textures.albedo = albedo;
        samplers.base_color = albedo_sampler;

        match pipeline {
            MaterialPipeline::Pbr => {
                let (normal, normal_sampler) = self.resolve_slot(
                    over.as_ref().and_then(|o| o.normal_texture),
                    material.normal_texture().map(|n| n.texture()),
                    ColorSpace::Linear,
                );
                textures.normal = normal;
                samplers.normal = normal_sampler;

                let (mr, mr_sampler) = self.resolve_slot(
                    over.as_ref().and_then(|o| o.metallic_roughness_texture),
                    pbr.metallic_roughness_texture().map(|info| info.texture()),
                    ColorSpace::Linear,
                );
                textures.metallic_roughness = mr;
                samplers.metallic_roughness = mr_sampler;

                let (occlusion, occlusion_sampler) = self.resolve_slot(
                    over.as_ref().and_then(|o| o.occlusion_texture),
                    material.occlusion_texture().map(|o| o.texture()),
                    ColorSpace::Linear,
                );
                textures.occlusion = occlusion;
                samplers.occlusion = occlusion_sampler;

                let (emissive, emissive_sampler) = self.resolve_slot(
                    over.as_ref().and_then(|o| o.emissive_texture),
                    material.emissive_texture().map(|info| info.texture()),
                    ColorSpace::Srgb,
                );
                textures.emissive = emissive;
                samplers.emissive = emissive_sampler;

                let (alpha, alpha_sampler) = self.resolve_slot(
                    over.as_ref().and_then(|o| o.alpha_texture),
                    None,
                    ColorSpace::Linear,
                );
                textures.alpha = alpha;
                samplers.alpha = alpha_sampler;
            }
            MaterialPipeline::Unlit => {}
            MaterialPipeline::Stylized => {
                let (normal, normal_sampler) = self.resolve_slot(
                    over.as_ref().and_then(|o| o.normal_texture),
                    material.normal_texture().map(|n| n.texture()),
                    ColorSpace::Linear,
                );
                textures.normal = normal;
                samplers.normal = normal_sampler;
                textures.shade = over
                    .as_ref()
                    .and_then(|o| o.shade_texture)
                    .map(|id| self.doc.bind_resolved(&mut self.texture_by_asset, id));
                textures.shade_mask = over
                    .as_ref()
                    .and_then(|o| o.shade_mask_texture)
                    .map(|id| self.doc.bind_resolved(&mut self.texture_by_asset, id));
                textures.matcap = over
                    .as_ref()
                    .and_then(|o| o.matcap_texture)
                    .map(|id| self.doc.bind_resolved(&mut self.texture_by_asset, id));
                textures.matcap_mask = over
                    .as_ref()
                    .and_then(|o| o.matcap_mask_texture)
                    .map(|id| self.doc.bind_resolved(&mut self.texture_by_asset, id));
                textures.rim_mask = over
                    .as_ref()
                    .and_then(|o| o.rim_mask_texture)
                    .map(|id| self.doc.bind_resolved(&mut self.texture_by_asset, id));
                textures.outline_mask = over
                    .as_ref()
                    .and_then(|o| o.outline_mask_texture)
                    .map(|id| self.doc.bind_resolved(&mut self.texture_by_asset, id));
            }
        }

        let mut ext = MaterialExt {
            samplers,
            double_sided: match pipeline {
                MaterialPipeline::Stylized => {
                    Some(over.as_ref().is_none_or(|o| o.double_sided))
                }
                _ => over.as_ref().map(|o| o.double_sided).or_else(|| {
                    material.double_sided().then_some(true)
                }),
            },
            ..Default::default()
        };
        if tt_rotation != 0.0 {
            ext.uv_rotation = Some(tt_rotation);
        }

        if let MaterialPipeline::Pbr = pipeline {
            ext.emissive_strength = Some(
                over.as_ref()
                    .map(|o| o.emissive_strength)
                    .unwrap_or_else(|| material.emissive_strength().unwrap_or(1.0)),
            );
            self.apply_pbr_extensions(&name, material, shared_uv_transform, &mut ext);
        }

        ModelMaterial {
            base_color,
            alpha_mode,
            tiling,
            offset,
            core,
            textures,
            ext,
        }
    }

    fn effective_pipeline(&self, material: &gltf::Material<'a>) -> MaterialPipeline {
        match self.settings.pipeline {
            MaterialPipeline::Stylized => MaterialPipeline::Stylized,
            MaterialPipeline::Unlit => MaterialPipeline::Unlit,
            MaterialPipeline::Pbr => {
                if material.unlit() {
                    MaterialPipeline::Unlit
                } else {
                    MaterialPipeline::Pbr
                }
            }
        }
    }

    /// Read the typed KHR PBR extensions (ior/specular/transmission/volume) and
    /// the raw-JSON clearcoat/sheen/anisotropy extensions into [`MaterialExt`].
    fn apply_pbr_extensions(
        &mut self,
        material_name: &str,
        material: &gltf::Material<'a>,
        shared_uv_transform: MaterialUvTransform,
        ext: &mut MaterialExt,
    ) {
        if let Some(ior) = material.ior() {
            ext.ior = Some(ior);
        }
        if let Some(specular) = material.specular() {
            ext.specular = Some(specular.specular_factor());
            ext.specular_color = Some(specular.specular_color_factor());
            let factor_info = specular.specular_texture();
            let color_info = specular.specular_color_texture();
            let factor_source = factor_info.as_ref().map(|info| info.texture().index());
            let color_source = color_info.as_ref().map(|info| info.texture().index());
            let same_source = factor_source.is_some() && factor_source == color_source;
            let (specular_texture, specular_sampler, color_texture, color_sampler) = if same_source
            {
                let factor_sampler = factor_info
                    .as_ref()
                    .map(|info| gltf_sampler_to_model(&info.texture().sampler()));
                let (combined, color_sampler) =
                    self.intern_info_with_sampler(color_info, ColorSpace::Srgb);
                let factor_sampler = combined.and(factor_sampler);
                (combined, factor_sampler, combined, color_sampler)
            } else {
                let (factor_texture, factor_sampler) =
                    self.intern_info_with_sampler(factor_info, ColorSpace::Linear);
                let (color_texture, color_sampler) =
                    self.intern_info_with_sampler(color_info, ColorSpace::Srgb);
                (factor_texture, factor_sampler, color_texture, color_sampler)
            };
            ext.specular_texture = specular_texture;
            ext.specular_color_texture = color_texture;
            // The renderer has one combined specular map. The material loader
            // prefers the color texture when both source maps are present, so
            // carry the sampler for that same chosen texture.
            ext.samplers.specular = if color_texture.is_some() {
                color_sampler
            } else {
                specular_sampler
            };
            if specular_texture.is_some()
                && color_texture.is_some()
                && specular_sampler != color_sampler
            {
                self.diagnostics.push(format!(
                    "material '{material_name}': KHR_materials_specular factor and color textures \
                     use different samplers; Acacia's combined specular slot uses the color \
                     texture sampler"
                ));
            }
            if factor_source
                .zip(color_source)
                .is_some_and(|(factor, color)| factor != color)
            {
                self.diagnostics.push(format!(
                    "material '{material_name}': KHR_materials_specular factor and color maps \
                     reference distinct source textures; Acacia's combined specular slot uses \
                     the color map's RGB and ignores the factor map's alpha"
                ));
            }
        }
        if let Some(transmission) = material.transmission() {
            ext.transmission = Some(transmission.transmission_factor());
            let (texture, sampler) = self
                .intern_info_with_sampler(transmission.transmission_texture(), ColorSpace::Linear);
            ext.transmission_texture = texture;
            ext.samplers.transmission = sampler;
        }
        if let Some(volume) = material.volume() {
            ext.thickness = Some(volume.thickness_factor());
            let (texture, sampler) =
                self.intern_info_with_sampler(volume.thickness_texture(), ColorSpace::Linear);
            ext.thickness_texture = texture;
            ext.samplers.thickness = sampler;
            ext.attenuation_color = Some(volume.attenuation_color());
            ext.attenuation_distance = Some(volume.attenuation_distance());
        }

        // Clearcoat / sheen / anisotropy are not enabled as typed features in
        // the gltf crate, so they are read from the raw extension JSON.
        if let Some(cc) = material
            .extension_value("KHR_materials_clearcoat")
            .map(parse_clearcoat)
        {
            ext.clearcoat = Some(cc.factor);
            ext.clearcoat_roughness = Some(cc.roughness);
            let (texture, sampler) =
                self.intern_texture_at_with_sampler(cc.texture, ColorSpace::Linear);
            ext.clearcoat_texture = texture;
            ext.samplers.clearcoat = sampler;
            let (texture, sampler) =
                self.intern_texture_at_with_sampler(cc.roughness_texture, ColorSpace::Linear);
            ext.clearcoat_roughness_texture = texture;
            ext.samplers.clearcoat_roughness = sampler;
            let (texture, sampler) =
                self.intern_texture_at_with_sampler(cc.normal_texture, ColorSpace::Linear);
            ext.clearcoat_normal_texture = texture;
            ext.samplers.clearcoat_normal = sampler;
        }
        if let Some(sheen) = material
            .extension_value("KHR_materials_sheen")
            .map(parse_sheen)
        {
            ext.sheen_color = Some(sheen.color);
            ext.sheen_roughness = Some(sheen.roughness);
            let (texture, sampler) =
                self.intern_texture_at_with_sampler(sheen.color_texture, ColorSpace::Srgb);
            ext.sheen_color_texture = texture;
            ext.samplers.sheen_color = sampler;
            let (texture, sampler) =
                self.intern_texture_at_with_sampler(sheen.roughness_texture, ColorSpace::Linear);
            ext.sheen_roughness_texture = texture;
            ext.samplers.sheen_roughness = sampler;
        }
        if let Some(aniso) = material
            .extension_value("KHR_materials_anisotropy")
            .map(parse_anisotropy)
        {
            let (texture, sampler) =
                self.intern_texture_at_with_sampler(aniso.texture, ColorSpace::Linear);
            if aniso.strength != 0.0 || texture.is_some() {
                ext.anisotropy_strength = Some(aniso.strength);
                ext.anisotropy_rotation = Some(aniso.rotation);
                ext.anisotropy_texture = texture;
                ext.samplers.anisotropy = sampler;
            }
        }

        self.diagnose_shared_extension_samplers(material_name, &ext.samplers);
        self.diagnose_extension_texture_transforms(material_name, material, shared_uv_transform);
    }
}
