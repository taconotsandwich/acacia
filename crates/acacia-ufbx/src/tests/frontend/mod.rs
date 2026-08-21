#[cfg(test)]
mod tests {
    use super::*;
    use acacia_asset::{
        hash_bytes, ImportActionIdentity, ImportAnalyzeRequest, ImportExecuteRequest,
        ImportPrimaryInput, ImporterActionIdentity, ImporterImplementation,
    };
    use acacia_model_import::{ModelImportSettings, SamplerFilter};

    fn execute_request(source: &str) -> ImportExecuteRequest {
        let asset_id = AssetId::new();
        let asset_root = std::env::temp_dir();
        let source_path = asset_root.join(source);
        let source_key =
            acacia_asset::AssetKey::project(format!("assets/{source}")).unwrap();
        let request = ImportAnalyzeRequest::new(
            asset_id,
            source_key.clone(),
            source_path.to_string_lossy().into_owned(),
            asset_root.to_string_lossy().into_owned(),
            acacia_asset::ImporterSettings::empty(),
            acacia_asset::ImportTarget::default(),
            [(source_key, asset_id)].into_iter().collect(),
        )
        .unwrap();
        let identity = ImportActionIdentity::new(
            ImportPrimaryInput::new(
                request.asset_id(),
                request.source_key().clone(),
                hash_bytes(source.as_bytes()),
            )
            .unwrap(),
            Vec::new(),
            Vec::new(),
            request.settings().clone(),
            request.target().clone(),
            ImporterActionIdentity::new(
                "ufbx-test",
                "test",
                "test",
                "acacia-ufbx",
                "acacia-test-engine",
                ImporterImplementation::BuiltIn,
            )
            .unwrap(),
        )
        .unwrap();
        ImportExecuteRequest::new(
            identity,
            request.source_path(),
            std::env::temp_dir().to_string_lossy(),
            request.asset_root(),
        )
        .unwrap()
    }

    #[test]
    fn ufbx_wrap_modes_map_to_model_sampler_with_linear_filtering() {
        let sampler = texture_sampler_from_wrap(WrapMode::Clamp, WrapMode::Repeat);

        assert_eq!(sampler.wrap_u, SamplerWrap::Clamp);
        assert_eq!(sampler.wrap_v, SamplerWrap::Repeat);
        assert_eq!(sampler.mag, SamplerFilter::Linear);
        assert_eq!(sampler.min, SamplerFilter::Linear);
        assert_eq!(sampler.mip, SamplerFilter::Linear);
    }

    #[test]
    fn orthographic_camera_uses_ufbx_projection_plane_size() {
        let (aspect, orthographic_size) =
            resolve_camera_frame(CameraProjection::Orthographic, 16.0 / 9.0, 12.0, 8.0, 20.0);

        assert_eq!(aspect, 1.5);
        assert_eq!(orthographic_size, 8.0);
    }

    #[test]
    fn texture_only_anisotropy_is_preserved_without_authored_scalar() {
        assert!(should_import_anisotropy(false, true));
        assert!(should_import_anisotropy(true, false));
        assert!(!should_import_anisotropy(false, false));
    }

    #[test]
    fn transmission_semantics_are_limited_to_physical_shader_types() {
        use ufbx::ShaderType;

        for shader_type in [
            ShaderType::OslStandardSurface,
            ShaderType::ArnoldStandardSurface,
            ShaderType::E3DsMaxPhysicalMaterial,
            ShaderType::OpenpbrMaterial,
        ] {
            assert!(shader_type_has_transmission_semantics(shader_type));
        }

        for shader_type in [
            ShaderType::Unknown,
            ShaderType::FbxLambert,
            ShaderType::FbxPhong,
        ] {
            assert!(!shader_type_has_transmission_semantics(shader_type));
        }
    }

    #[test]
    fn uv_to_texture_matrix_decomposes_to_shared_material_transform() {
        let rotation = 0.3_f64;
        let (sine, cosine) = rotation.sin_cos();
        let matrix = ufbx::Matrix {
            m00: cosine * 2.0,
            m10: sine * 2.0,
            m01: -sine * -3.0,
            m11: cosine * -3.0,
            m22: 1.0,
            m03: 0.25,
            m13: -0.5,
            ..Default::default()
        };

        let transform = decompose_uv_to_texture_matrix(matrix).expect("decompose UV transform");
        assert!(transform.approx_eq(MaterialUvTransform {
            tiling: [2.0, -3.0],
            offset: [0.25, -0.5],
            rotation: 0.3,
        }));
    }

    #[test]
    fn sheared_uv_to_texture_matrix_is_rejected() {
        let matrix = ufbx::Matrix {
            m00: 1.0,
            m01: 0.5,
            m11: 1.0,
            m22: 1.0,
            ..Default::default()
        };

        assert_eq!(
            decompose_uv_to_texture_matrix(matrix).expect_err("reject shear"),
            "the 2D transform contains shear outside rotation-times-axis-scale form"
        );
    }

    #[test]
    fn third_axis_uv_to_texture_matrix_is_rejected() {
        let matrix = ufbx::Matrix {
            m00: 1.0,
            m11: 1.0,
            m20: 0.25,
            m22: 1.0,
            ..Default::default()
        };

        assert_eq!(
            decompose_uv_to_texture_matrix(matrix).expect_err("reject third-axis rotation"),
            "the transform rotates the UV plane into the third axis"
        );
    }

    #[test]
    fn fbx_wrap_sampler_is_stored_on_texture_and_material_slot() {
        let scene = ufbx::load_memory(
            include_bytes!("../../../tests/fixtures/textured.fbx"),
            ufbx::LoadOpts {
                generate_missing_normals: true,
                ..Default::default()
            },
        )
        .expect("load textured fixture");
        let ctx = execute_request("textured.fbx");
        let settings =
            ResolvedModelImportSettings::resolve(&ModelImportSettings::default(), &ctx)
            .expect("resolve settings");
        let mut external = ExternalTextures::new();
        let texture_id = scene
            .textures
            .iter()
            .next()
            .expect("fixture texture")
            .element
            .element_id;
        external.insert(
            texture_id,
            ExternalTexture {
                bytes: vec![1],
                suggested_name: Some("wood.png".to_string()),
            },
        );

        let document =
            build_document(&scene, &settings, "fbx-test", &external).unwrap();
        let texture_sampler = document.textures[0].sampler.expect("texture sampler");
        let material = &document.materials[0];
        let material_sampler = material
            .ext
            .samplers
            .base_color
            .expect("material slot sampler");

        assert_eq!(texture_sampler, material_sampler);
        assert_eq!(material_sampler.wrap_u, SamplerWrap::Clamp);
        assert_eq!(material_sampler.wrap_v, SamplerWrap::Repeat);
        assert_eq!(material_sampler.mag, SamplerFilter::Linear);
        assert_eq!(material_sampler.min, SamplerFilter::Linear);
        assert_eq!(material_sampler.mip, SamplerFilter::Linear);
        assert_eq!(material.ext.specular, Some(0.6));
        assert_eq!(material.ext.specular_color, Some([0.9, 0.8, 0.7]));
        assert!(material.ext.specular_texture.is_some());
        assert!(material.ext.specular_color_texture.is_some());
        assert_eq!(material.ext.samplers.specular, Some(material_sampler));
        assert!(!document
            .diagnostics
            .iter()
            .any(|line| line.contains("distinct source textures")));
        assert!((material.tiling[0] - 0.5).abs() < 1.0e-5);
        assert!((material.tiling[1] - 0.5).abs() < 1.0e-5);
        assert!((material.offset[0] - -0.23325318).abs() < 1.0e-5);
        assert!((material.offset[1] - -0.15400635).abs() < 1.0e-5);
        assert!(
            (material.ext.uv_rotation.expect("UV rotation") - -std::f32::consts::FRAC_PI_6).abs()
                < 1.0e-5
        );
    }

    #[test]
    fn first_non_base_texture_supplies_shared_uv_transform() {
        let source = include_str!("../../../tests/fixtures/textured.fbx").replace(
            "C: \"OP\",600,400, \"DiffuseColor\"",
            "C: \"OP\",600,400, \"NormalMap\"",
        );
        let scene = ufbx::load_memory(
            source.as_bytes(),
            ufbx::LoadOpts {
                generate_missing_normals: true,
                ..Default::default()
            },
        )
        .expect("load normal-only textured fixture");
        let ctx = execute_request("normal-textured.fbx");
        let settings =
            ResolvedModelImportSettings::resolve(&ModelImportSettings::default(), &ctx)
            .expect("resolve settings");
        let mut external = ExternalTextures::new();
        let texture_id = scene
            .textures
            .iter()
            .next()
            .expect("fixture texture")
            .element
            .element_id;
        external.insert(
            texture_id,
            ExternalTexture {
                bytes: vec![1],
                suggested_name: Some("normal.png".to_string()),
            },
        );

        let document =
            build_document(&scene, &settings, "fbx-test", &external).unwrap();
        let material = &document.materials[0];

        assert!(material.textures.albedo.is_none());
        assert!(material.textures.normal.is_some());
        assert!((material.tiling[0] - 0.5).abs() < 1.0e-5);
        assert!((material.tiling[1] - 0.5).abs() < 1.0e-5);
        assert!((material.offset[0] - -0.23325318).abs() < 1.0e-5);
        assert!((material.offset[1] - -0.15400635).abs() < 1.0e-5);
        assert!(
            (material.ext.uv_rotation.expect("UV rotation") - -std::f32::consts::FRAC_PI_6).abs()
                < 1.0e-5
        );
    }

    #[test]
    fn distinct_fbx_specular_sources_report_combined_slot_data_loss() {
        let source = include_str!("../../../tests/fixtures/textured.fbx").replace(
            "\n}\n\nConnections:  {",
            r#"
	Texture: 601, "Texture::SpecularColor", "" {
		Type: "TextureVideoClip"
		Version: 202
		TextureName: "Texture::SpecularColor"
		FileName: "textures/specular-color.png"
		RelativeFilename: "textures/specular-color.png"
		Texture_Alpha_Source: "None"
		Cropping: 0,0,0,0
	}
}

Connections:  {"#,
        );
        let source = source.replace(
            "C: \"OP\",600,400, \"SpecularColor\"",
            "C: \"OP\",601,400, \"SpecularColor\"",
        );
        let scene = ufbx::load_memory(
            source.as_bytes(),
            ufbx::LoadOpts {
                generate_missing_normals: true,
                ..Default::default()
            },
        )
        .expect("load distinct-specular fixture");
        let ctx = execute_request("distinct-specular.fbx");
        let settings =
            ResolvedModelImportSettings::resolve(&ModelImportSettings::default(), &ctx)
            .expect("resolve settings");
        let mut external = ExternalTextures::new();
        for texture in &scene.textures {
            external.insert(
                texture.element.element_id,
                ExternalTexture {
                    bytes: vec![1],
                    suggested_name: file_name(&texture_reference(texture)),
                },
            );
        }

        let document =
            build_document(&scene, &settings, "fbx-test", &external).unwrap();

        assert!(document.diagnostics.iter().any(|line| {
            line.contains("CubeTextured")
                && line.contains("distinct source textures")
                && line.contains("ignores the factor map's alpha")
        }));
    }
}
