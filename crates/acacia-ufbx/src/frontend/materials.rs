fn shader_type_has_transmission_semantics(shader_type: ufbx::ShaderType) -> bool {
    match shader_type {
        ufbx::ShaderType::OslStandardSurface
        | ufbx::ShaderType::ArnoldStandardSurface
        | ufbx::ShaderType::E3DsMaxPhysicalMaterial
        | ufbx::ShaderType::OpenpbrMaterial => true,
        ufbx::ShaderType::Unknown
        | ufbx::ShaderType::FbxLambert
        | ufbx::ShaderType::FbxPhong
        | ufbx::ShaderType::E3DsMaxPbrMetalRough
        | ufbx::ShaderType::E3DsMaxPbrSpecGloss
        | ufbx::ShaderType::GltfMaterial
        | ufbx::ShaderType::ShaderfxGraph
        | ufbx::ShaderType::BlenderPhong
        | ufbx::ShaderType::WavefrontMtl => false,
    }
}

impl<'a> Builder<'a> {
    fn build_materials(&mut self) {
        if !self.settings.import_materials {
            return;
        }
        let scene = self.scene;
        let mut materials: Vec<&Material> = (&scene.materials).into_iter().collect();
        materials.sort_by_key(|m| m.element.element_id);
        for material in materials {
            let model = self.material_to_model(material);
            let index = self.doc.materials.len();
            self.material_index
                .insert(material.element.element_id, index);
            self.doc.materials.push(model);
        }
    }

    fn material_to_model(&mut self, material: &Material) -> ModelMaterial {
        let settings = self.settings;
        let name = clean_str(material.element.name.as_ref());
        let over = settings.material_settings(&name).cloned();
        let pbr = &material.pbr;

        let mut base_color = if pbr.base_color.has_value {
            let c = pbr.base_color.value_vec4;
            [c.x as f32, c.y as f32, c.z as f32, 1.0]
        } else {
            [0.8, 0.8, 0.8, 1.0]
        };
        base_color[3] = if pbr.opacity.has_value {
            (pbr.opacity.value_vec4.x as f32).clamp(0.0, 1.0)
        } else {
            1.0
        };
        if let Some(color) = over.as_ref().map(|o| o.base_color) {
            base_color = color;
        }

        let default_alpha_mode = if base_color[3] < 0.999 {
            "blend"
        } else {
            "opaque"
        };
        let alpha_mode = over
            .as_ref()
            .map(|o| o.alpha_mode.clone())
            .unwrap_or_else(|| default_alpha_mode.to_string());
        let uv_slots = [
            ("base_color", &pbr.base_color),
            ("normal", &pbr.normal_map),
            ("metallic_roughness", &pbr.metalness),
            ("occlusion", &pbr.ambient_occlusion),
            ("emissive", &pbr.emission_color),
            ("alpha", &pbr.opacity),
            ("specular_factor", &pbr.specular_factor),
            ("specular_color", &pbr.specular_color),
            ("transmission", &pbr.transmission_factor),
            ("clearcoat", &pbr.coat_factor),
            ("clearcoat_roughness", &pbr.coat_roughness),
            ("clearcoat_normal", &pbr.coat_normal),
            ("sheen_color", &pbr.sheen_color),
            ("sheen_roughness", &pbr.sheen_roughness),
            ("anisotropy", &pbr.specular_anisotropy),
        ];
        let uv_transforms: Vec<_> = uv_slots
            .iter()
            .map(|(slot, map)| (*slot, self.read_material_uv_transform(&name, slot, map)))
            .collect();
        let (shared_uv_slot, base_uv) = uv_transforms
            .iter()
            .find_map(|(slot, transform)| (*transform).map(|transform| (*slot, transform)))
            .unwrap_or(("base_color", MaterialUvTransform::default()));
        let tiling = over
            .as_ref()
            .map(|o| o.tiling)
            .unwrap_or(base_uv.tiling);
        let offset = over
            .as_ref()
            .map(|o| o.offset)
            .unwrap_or(base_uv.offset);
        self.diagnose_uv_transform_divergence(&name, shared_uv_slot, base_uv, &uv_transforms);

        let core = match settings.pipeline {
            MaterialPipeline::Pbr => {
                let metallic = over.as_ref().map(|o| o.metallic).unwrap_or_else(|| {
                    if pbr.metalness.has_value {
                        (pbr.metalness.value_vec4.x as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    }
                });
                let roughness = over.as_ref().map(|o| o.roughness).unwrap_or_else(|| {
                    if pbr.roughness.has_value {
                        (pbr.roughness.value_vec4.x as f32).clamp(0.04, 1.0)
                    } else {
                        0.5
                    }
                });
                let emissive_color =
                    over.as_ref()
                        .map(|o| o.emissive_color)
                        .unwrap_or_else(|| {
                            if pbr.emission_color.has_value {
                                let c = pbr.emission_color.value_vec4;
                                [c.x as f32, c.y as f32, c.z as f32]
                            } else {
                                [0.0, 0.0, 0.0]
                            }
                        });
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
            &pbr.base_color,
            ColorSpace::Srgb,
        );
        textures.albedo = albedo;
        samplers.base_color = albedo_sampler;
        match settings.pipeline {
            MaterialPipeline::Pbr => {
                let (normal, normal_sampler) = self.resolve_slot(
                    over.as_ref().and_then(|o| o.normal_texture),
                    &pbr.normal_map,
                    ColorSpace::Linear,
                );
                textures.normal = normal;
                samplers.normal = normal_sampler;
                let (metallic_roughness, metallic_roughness_sampler) = self.resolve_slot(
                    over.as_ref().and_then(|o| o.metallic_roughness_texture),
                    &pbr.metalness,
                    ColorSpace::Linear,
                );
                textures.metallic_roughness = metallic_roughness;
                samplers.metallic_roughness = metallic_roughness_sampler;
                let (occlusion, occlusion_sampler) = self.resolve_slot(
                    over.as_ref().and_then(|o| o.occlusion_texture),
                    &pbr.ambient_occlusion,
                    ColorSpace::Linear,
                );
                textures.occlusion = occlusion;
                samplers.occlusion = occlusion_sampler;
                let (emissive, emissive_sampler) = self.resolve_slot(
                    over.as_ref().and_then(|o| o.emissive_texture),
                    &pbr.emission_color,
                    ColorSpace::Srgb,
                );
                textures.emissive = emissive;
                samplers.emissive = emissive_sampler;
                let (alpha, alpha_sampler) = self.resolve_slot(
                    over.as_ref().and_then(|o| o.alpha_texture),
                    &pbr.opacity,
                    ColorSpace::Linear,
                );
                textures.alpha = alpha;
                samplers.alpha = alpha_sampler;
            }
            MaterialPipeline::Unlit => {}
            MaterialPipeline::Stylized => {
                let (normal, normal_sampler) = self.resolve_slot(
                    over.as_ref().and_then(|o| o.normal_texture),
                    &pbr.normal_map,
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
            ..MaterialExt::default()
        };
        if base_uv.rotation != 0.0 {
            ext.uv_rotation = Some(base_uv.rotation);
        }
        ext.double_sided = match settings.pipeline {
            MaterialPipeline::Stylized => {
                Some(over.as_ref().is_none_or(|o| o.double_sided))
            }
            _ => over.as_ref().map(|o| o.double_sided).or(material
                .features
                .double_sided
                .enabled
                .then_some(true)),
        };

        if let MaterialPipeline::Pbr = settings.pipeline {
            // PBR always carries an emissive strength, matching the previous
            // importer which wrote the key unconditionally.
            ext.emissive_strength = Some(
                over.as_ref()
                    .map(|o| o.emissive_strength)
                    .unwrap_or_else(|| {
                        if pbr.emission_factor.has_value {
                            (pbr.emission_factor.value_vec4.x as f32).max(0.0)
                        } else {
                            1.0
                        }
                    }),
            );

            let features = &material.features;
            if features.ior.enabled && pbr.specular_ior.has_value {
                ext.ior = Some(pbr.specular_ior.value_vec4.x as f32);
            }
            if features.specular.enabled {
                if pbr.specular_factor.has_value {
                    ext.specular = Some(pbr.specular_factor.value_vec4.x as f32);
                }
                if pbr.specular_color.has_value {
                    let color = pbr.specular_color.value_vec4;
                    ext.specular_color = Some([color.x as f32, color.y as f32, color.z as f32]);
                }
                let factor_source = material_map_texture_id(&pbr.specular_factor);
                let color_source = material_map_texture_id(&pbr.specular_color);
                let same_source = factor_source.is_some() && factor_source == color_source;
                let (factor_texture, factor_sampler, color_texture, color_sampler) = if same_source
                {
                    let factor_sampler = pbr
                        .specular_factor
                        .texture
                        .as_ref()
                        .map(|texture| texture_sampler(texture.as_ref()));
                    let (combined, color_sampler) =
                        self.resolve_index(&pbr.specular_color, ColorSpace::Srgb);
                    let factor_sampler = combined.and(factor_sampler);
                    (combined, factor_sampler, combined, color_sampler)
                } else {
                    let (factor_texture, factor_sampler) =
                        self.resolve_index(&pbr.specular_factor, ColorSpace::Linear);
                    let (color_texture, color_sampler) =
                        self.resolve_index(&pbr.specular_color, ColorSpace::Srgb);
                    (factor_texture, factor_sampler, color_texture, color_sampler)
                };
                ext.specular_texture = factor_texture;
                ext.specular_color_texture = color_texture;
                ext.samplers.specular = if color_texture.is_some() {
                    color_sampler
                } else {
                    factor_sampler
                };
                if factor_texture.is_some()
                    && color_texture.is_some()
                    && factor_sampler != color_sampler
                {
                    self.doc.diagnostics.push(format!(
                        "material '{name}': FBX specular factor and color textures use different \
                         samplers; Acacia's combined specular slot uses the color texture sampler"
                    ));
                }
                if factor_source
                    .zip(color_source)
                    .is_some_and(|(factor, color)| factor != color)
                {
                    self.doc.diagnostics.push(format!(
                        "material '{name}': FBX specular factor and color maps reference distinct \
                         source textures; Acacia's combined specular slot uses the color map's \
                         RGB and ignores the factor map's alpha"
                    ));
                }
            }
            let has_transmission_semantics =
                shader_type_has_transmission_semantics(material.shader_type);
            if has_transmission_semantics
                && features.transmission.enabled
                && pbr.transmission_factor.has_value
            {
                ext.transmission = Some(pbr.transmission_factor.value_vec4.x as f32);
                let (texture, sampler) =
                    self.resolve_index(&pbr.transmission_factor, ColorSpace::Linear);
                ext.transmission_texture = texture;
                ext.samplers.transmission = sampler;
                if pbr.transmission_color.has_value {
                    let c = pbr.transmission_color.value_vec4;
                    ext.attenuation_color = Some([c.x as f32, c.y as f32, c.z as f32]);
                }
                if pbr.transmission_depth.has_value {
                    ext.attenuation_distance = Some(pbr.transmission_depth.value_vec4.x as f32);
                }
            } else if !has_transmission_semantics
                && pbr.transmission_factor.has_value
                && pbr.transmission_factor.value_vec4.x != 0.0
            {
                self.doc.diagnostics.push(format!(
                    "material '{name}': legacy FBX transparency value was not imported as a \
                     transmission lobe"
                ));
            }
            if features.coat.enabled && pbr.coat_factor.has_value {
                ext.clearcoat = Some(pbr.coat_factor.value_vec4.x as f32);
                let (texture, sampler) = self.resolve_index(&pbr.coat_factor, ColorSpace::Linear);
                ext.clearcoat_texture = texture;
                ext.samplers.clearcoat = sampler;
                if pbr.coat_roughness.has_value {
                    ext.clearcoat_roughness = Some(pbr.coat_roughness.value_vec4.x as f32);
                }
                let (texture, sampler) =
                    self.resolve_index(&pbr.coat_roughness, ColorSpace::Linear);
                ext.clearcoat_roughness_texture = texture;
                ext.samplers.clearcoat_roughness = sampler;
                let (texture, sampler) = self.resolve_index(&pbr.coat_normal, ColorSpace::Linear);
                ext.clearcoat_normal_texture = texture;
                ext.samplers.clearcoat_normal = sampler;
            }
            if features.sheen.enabled && pbr.sheen_color.has_value {
                let c = pbr.sheen_color.value_vec4;
                ext.sheen_color = Some([c.x as f32, c.y as f32, c.z as f32]);
                let (texture, sampler) = self.resolve_index(&pbr.sheen_color, ColorSpace::Srgb);
                ext.sheen_color_texture = texture;
                ext.samplers.sheen_color = sampler;
                if pbr.sheen_roughness.has_value {
                    ext.sheen_roughness = Some(pbr.sheen_roughness.value_vec4.x as f32);
                }
                let (texture, sampler) =
                    self.resolve_index(&pbr.sheen_roughness, ColorSpace::Linear);
                ext.sheen_roughness_texture = texture;
                ext.samplers.sheen_roughness = sampler;
            }
            let (anisotropy_texture, anisotropy_sampler) =
                self.resolve_index(&pbr.specular_anisotropy, ColorSpace::Linear);
            if should_import_anisotropy(
                pbr.specular_anisotropy.has_value,
                anisotropy_texture.is_some(),
            ) {
                ext.anisotropy_strength = Some(if pbr.specular_anisotropy.has_value {
                    pbr.specular_anisotropy.value_vec4.x as f32
                } else {
                    0.0
                });
                if pbr.specular_rotation.has_value {
                    ext.anisotropy_rotation = Some(pbr.specular_rotation.value_vec4.x as f32);
                }
                ext.anisotropy_texture = anisotropy_texture;
                ext.samplers.anisotropy = anisotropy_sampler;
            }

            self.diagnose_shared_extension_samplers(&name, &ext.samplers);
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
}

    // -- Textures --------------------------------------------------------
