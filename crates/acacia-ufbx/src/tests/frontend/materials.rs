use acacia_core::engine::ToGlam;
use acacia_core::{Color, MaterialPipelineKind, TextureColorSpace};
use acacia_model_import::{MaterialCore, TextureSource};

use super::*;

const FBX_PREAMBLE: &str = r#"; FBX 7.4.0 project file
FBXHeaderExtension:  {
	FBXHeaderVersion: 1003
	FBXVersion: 7400
}
GlobalSettings:  {
	Version: 1000
	Properties70:  {
		P: "UpAxis", "int", "Integer", "",1
		P: "UpAxisSign", "int", "Integer", "",1
		P: "FrontAxis", "int", "Integer", "",2
		P: "FrontAxisSign", "int", "Integer", "",1
		P: "CoordAxis", "int", "Integer", "",0
		P: "CoordAxisSign", "int", "Integer", "",1
		P: "UnitScaleFactor", "double", "Number", "",1
	}
}
"#;

#[test]
fn material_alpha_mode_threshold_at_0999() {
    let source = format!(
        r#"{FBX_PREAMBLE}
Objects:  {{
	Implementation: 500, "Implementation::Arnold", "" {{
		Properties70:  {{
			P: "RenderAPI", "KString", "", "", "ARNOLD_SHADER_ID"
		}}
	}}
	Material: 400, "Material::OpaqueAtOne", "" {{
		Version: 102
		Properties70:  {{
			P: "opacity", "Number", "", "A",1.0
		}}
	}}
	Material: 401, "Material::OpaqueAtThreshold", "" {{
		Version: 102
		Properties70:  {{
			P: "opacity", "Number", "", "A",0.999
		}}
	}}
	Material: 402, "Material::BlendBelowThreshold", "" {{
		Version: 102
		Properties70:  {{
			P: "opacity", "Number", "", "A",0.5
		}}
	}}
}}
Connections:  {{
	C: "OO",400,500
	C: "OO",401,500
	C: "OO",402,500
}}
"#
    );

    let doc = build_fbx_document(
        source.as_bytes(),
        "alpha-threshold.fbx",
        ModelImportSettings::default(),
        &ExternalTextures::new(),
    )
    .unwrap();

    assert_eq!(doc.materials.len(), 3);
    assert_eq!(doc.materials[0].base_color.a(), 1.0);
    assert_eq!(doc.materials[0].alpha_mode, "opaque");
    assert_eq!(doc.materials[1].base_color.a(), 0.999_f32);
    assert_eq!(doc.materials[1].alpha_mode, "opaque");
    assert_eq!(doc.materials[2].base_color.a(), 0.5);
    assert_eq!(doc.materials[2].alpha_mode, "blend");
}

#[test]
fn material_colors_keep_the_light_of_the_file() {
    let source = format!(
        r#"{FBX_PREAMBLE}
Objects:  {{
	Material: 400, "Material::Tinted", "" {{
		Version: 102
		ShadingModel: "phong"
		Properties70:  {{
			P: "DiffuseColor", "Color", "", "A",0.25,0.5,0
			P: "DiffuseFactor", "Number", "", "A",1
		}}
	}}
	Material: 401, "Material::Bright", "" {{
		Version: 102
		ShadingModel: "phong"
		Properties70:  {{
			P: "DiffuseColor", "Color", "", "A",2,1,0.5
			P: "DiffuseFactor", "Number", "", "A",1
		}}
	}}
	Material: 402, "Material::Plain", "" {{
		Version: 102
	}}
}}
Connections:  {{
}}
"#
    );
    let doc = build_fbx_document(
        source.as_bytes(),
        "colors.fbx",
        ModelImportSettings {
            material_pipeline: MaterialPipelineKind::Stylized,
            ..Default::default()
        },
        &ExternalTextures::new(),
    )
    .unwrap();
    let light = |color: Color, light: [f32; 4]| {
        let decoded = color.to_linear();
        assert!(
            decoded.to_glam().abs_diff_eq(light.into(), 1e-6),
            "{decoded} is not {light:?}"
        );
    };
    let [tinted, bright, plain] = &doc.materials[..] else {
        panic!("{} materials", doc.materials.len());
    };
    light(tinted.base_color, [0.25, 0.5, 0.0, 1.0]);
    light(bright.base_color, [1.0, 1.0, 0.5, 1.0]);
    light(plain.base_color, [0.8, 0.8, 0.8, 1.0]);
    let MaterialCore::Stylized {
        shade_color,
        rim_color,
        outline_color,
        ..
    } = &tinted.core
    else {
        panic!("not stylized: {:?}", tinted.core);
    };
    light(*shade_color, [0.72, 0.68, 0.82, 1.0]);
    light(*rim_color, [0.85, 0.78, 1.0, 1.0]);
    light(*outline_color, [0.025, 0.023, 0.032, 1.0]);
}

#[test]
fn stylized_pipeline_defaults_double_sided_while_pbr_preserves_flag() {
    let source = format!(
        r#"{FBX_PREAMBLE}
Objects:  {{
	Material: 400, "Material::SingleSided", "" {{
		Version: 102
		ShadingModel: "phong"
	}}
	Material: 401, "Material::ExplicitDouble", "" {{
		Version: 102
		Properties70:  {{
			P: "3dsMax|ClassIDa", "int", "Integer", "",943849874
			P: "3dsMax|ClassIDb", "int", "Integer", "",1174294043
			P: "3dsMax|main|DoubleSided", "int", "Integer", "",1
		}}
	}}
}}
Connections:  {{
}}
"#
    );

    let stylized = build_fbx_document(
        source.as_bytes(),
        "stylized-double-sided.fbx",
        ModelImportSettings {
            material_pipeline: MaterialPipelineKind::Stylized,
            ..Default::default()
        },
        &ExternalTextures::new(),
    )
    .unwrap();
    assert_eq!(stylized.materials[0].ext.double_sided, Some(true));
    assert_eq!(stylized.materials[1].ext.double_sided, Some(true));

    let pbr = build_fbx_document(
        source.as_bytes(),
        "pbr-double-sided.fbx",
        ModelImportSettings::default(),
        &ExternalTextures::new(),
    )
    .unwrap();
    assert_eq!(pbr.materials[0].ext.double_sided, None);
    assert_eq!(pbr.materials[1].ext.double_sided, Some(true));
}

#[test]
fn specular_source_matching_and_sampler_mismatch_diagnostics() {
    let source = format!(
        r#"{FBX_PREAMBLE}
Objects:  {{
	Material: 400, "Material::SameSource", "" {{
		Version: 102
		ShadingModel: "phong"
	}}
	Material: 401, "Material::FactorOnly", "" {{
		Version: 102
		ShadingModel: "phong"
	}}
	Material: 402, "Material::ColorOnly", "" {{
		Version: 102
		ShadingModel: "phong"
	}}
	Material: 403, "Material::DifferentSamplers", "" {{
		Version: 102
		ShadingModel: "phong"
	}}
	Material: 404, "Material::SameSamplerDifferentSources", "" {{
		Version: 102
		ShadingModel: "phong"
	}}
	Texture: 600, "Texture::SharedSpec", "" {{
		Type: "TextureVideoClip"
		Properties70:  {{
			P: "WrapModeU", "enum", "", "",1
			P: "WrapModeV", "enum", "", "",0
		}}
		FileName: "textures/shared.png"
		RelativeFilename: "textures/shared.png"
	}}
	Texture: 601, "Texture::FactorClamp", "" {{
		Type: "TextureVideoClip"
		Properties70:  {{
			P: "WrapModeU", "enum", "", "",1
			P: "WrapModeV", "enum", "", "",0
		}}
		FileName: "textures/factor.png"
		RelativeFilename: "textures/factor.png"
	}}
	Texture: 602, "Texture::ColorRepeat", "" {{
		Type: "TextureVideoClip"
		Properties70:  {{
			P: "WrapModeU", "enum", "", "",0
			P: "WrapModeV", "enum", "", "",0
		}}
		FileName: "textures/color-repeat.png"
		RelativeFilename: "textures/color-repeat.png"
	}}
	Texture: 603, "Texture::ColorClamp", "" {{
		Type: "TextureVideoClip"
		Properties70:  {{
			P: "WrapModeU", "enum", "", "",1
			P: "WrapModeV", "enum", "", "",0
		}}
		FileName: "textures/color-clamp.png"
		RelativeFilename: "textures/color-clamp.png"
	}}
}}
Connections:  {{
	C: "OP",600,400, "SpecularFactor"
	C: "OP",600,400, "SpecularColor"
	C: "OP",601,401, "SpecularFactor"
	C: "OP",602,402, "SpecularColor"
	C: "OP",601,403, "SpecularFactor"
	C: "OP",602,403, "SpecularColor"
	C: "OP",601,404, "SpecularFactor"
	C: "OP",603,404, "SpecularColor"
}}
"#
    );

    let scene = crate::load_scene(source.as_bytes(), 1.0, None, None, "fbx-test").unwrap();
    let ctx = execute_request("specular-matching.fbx");
    let settings = ResolvedModelImportSettings::resolve(&ModelImportSettings::default(), &ctx).unwrap();
    let doc = build_document(&scene, &settings, "fbx-test", &external_textures_for_scene(&scene)).unwrap();

    let same = &doc.materials[0];
    let same_idx = same.ext.specular_texture.expect("SameSource specular texture");
    assert_eq!(same.ext.specular_color_texture, Some(same_idx));
    assert_eq!(doc.textures[same_idx].color_space, TextureColorSpace::Srgb);

    let factor_only = &doc.materials[1];
    let factor_idx = factor_only.ext.specular_texture.expect("FactorOnly specular texture");
    assert_eq!(factor_only.ext.specular_color_texture, None);
    assert_eq!(doc.textures[factor_idx].color_space, TextureColorSpace::Linear);

    let color_only = &doc.materials[2];
    assert_eq!(color_only.ext.specular_texture, None);
    assert!(color_only.ext.specular_color_texture.is_some());

    let diff_samplers = &doc.materials[3];
    let diff_factor = diff_samplers.ext.specular_texture.unwrap();
    let diff_color = diff_samplers.ext.specular_color_texture.unwrap();
    assert_ne!(diff_factor, diff_color);
    assert_eq!(doc.textures[diff_factor].color_space, TextureColorSpace::Linear);
    assert_eq!(doc.textures[diff_color].color_space, TextureColorSpace::Srgb);
    assert!(doc.diagnostics.iter().any(|line| {
        line.contains("DifferentSamplers")
            && line.contains("FBX specular factor and color textures use different samplers")
    }));

    let same_sampler_diff_src = &doc.materials[4];
    assert_ne!(
        same_sampler_diff_src.ext.specular_texture,
        same_sampler_diff_src.ext.specular_color_texture
    );
    assert!(
        doc.diagnostics
            .iter()
            .any(|line| { line.contains("SameSamplerDifferentSources") && line.contains("distinct source textures") })
    );

    for name in ["SameSource", "FactorOnly", "ColorOnly", "SameSamplerDifferentSources"] {
        assert!(
            !doc.diagnostics
                .iter()
                .any(|line| line.contains(name) && line.contains("use different samplers")),
            "unexpected sampler mismatch diagnostic for {name}: {:?}",
            doc.diagnostics
        );
    }
}

#[test]
fn embedded_fbx_video_texture_is_loaded_and_external_fallback_is_preserved() {
    let embedded_source = format!(
        r#"{FBX_PREAMBLE}
Objects:  {{
	Material: 400, "Material::Embedded", "" {{
		Version: 102
		ShadingModel: "phong"
	}}
	Texture: 600, "Texture::Embedded", "" {{
		Type: "TextureVideoClip"
		FileName: "textures/embedded.png"
		RelativeFilename: "textures/embedded.png"
	}}
	Video: 700, "Video::Embedded", "Clip" {{
		Type: "Clip"
		Content: ,"AQID"
	}}
}}
Connections:  {{
	C: "OO",700,600
	C: "OP",600,400, "DiffuseColor"
}}
"#
    );

    let embedded_doc = build_fbx_document(
        embedded_source.as_bytes(),
        "embedded-video.fbx",
        ModelImportSettings::default(),
        &ExternalTextures::new(),
    )
    .unwrap();
    assert_eq!(embedded_doc.textures.len(), 1);
    match &embedded_doc.textures[0].source {
        TextureSource::Embedded { bytes, suggested_name } => {
            assert_eq!(bytes, &[1, 2, 3]);
            assert_eq!(suggested_name.as_deref(), Some("embedded.png"));
        }
        other => panic!("expected embedded video bytes, got {other:?}"),
    }

    let external_scene = crate::load_scene(
        include_bytes!("../../../tests/fixtures/textured.fbx"),
        1.0,
        None,
        None,
        "fbx-test",
    )
    .unwrap();
    let texture_id = external_scene
        .textures
        .iter()
        .next()
        .expect("fixture texture")
        .element
        .element_id;
    let mut external = ExternalTextures::new();
    external.insert(
        texture_id,
        ExternalTexture {
            bytes: vec![9, 8, 7],
            suggested_name: Some("wood.png".to_string()),
        },
    );
    let external_ctx = execute_request("external-fallback.fbx");
    let settings = ResolvedModelImportSettings::resolve(&ModelImportSettings::default(), &external_ctx).unwrap();
    let external_doc = build_document(&external_scene, &settings, "fbx-test", &external).unwrap();
    match &external_doc.textures[0].source {
        TextureSource::Embedded { bytes, suggested_name } => {
            assert_eq!(bytes, &[9, 8, 7]);
            assert_eq!(suggested_name.as_deref(), Some("wood.png"));
        }
        other => panic!("expected external fallback bytes, got {other:?}"),
    }
}

#[test]
fn shared_extension_samplers_diagnostic_fires_only_when_samplers_differ() {
    let source = format!(
        r#"{FBX_PREAMBLE}
Objects:  {{
	Implementation: 500, "Implementation::Arnold", "" {{
		Properties70:  {{
			P: "RenderAPI", "KString", "", "", "ARNOLD_SHADER_ID"
		}}
	}}
	Material: 400, "Material::DivergentExt", "" {{
		Version: 102
		Properties70:  {{
			P: "specular", "Number", "", "A",1.0
			P: "transmission", "Number", "", "A",0.5
			P: "specularAnisotropy", "Number", "", "A",0.5
		}}
	}}
	Material: 401, "Material::MatchingExt", "" {{
		Version: 102
		Properties70:  {{
			P: "specular", "Number", "", "A",1.0
			P: "transmission", "Number", "", "A",0.5
		}}
	}}
	Texture: 600, "Texture::ClampSpec", "" {{
		Type: "TextureVideoClip"
		Properties70:  {{
			P: "WrapModeU", "enum", "", "",1
			P: "WrapModeV", "enum", "", "",0
		}}
		FileName: "textures/spec.png"
		RelativeFilename: "textures/spec.png"
	}}
	Texture: 601, "Texture::RepeatTrans", "" {{
		Type: "TextureVideoClip"
		Properties70:  {{
			P: "WrapModeU", "enum", "", "",0
			P: "WrapModeV", "enum", "", "",0
		}}
		FileName: "textures/trans.png"
		RelativeFilename: "textures/trans.png"
	}}
	Texture: 602, "Texture::ClampTrans", "" {{
		Type: "TextureVideoClip"
		Properties70:  {{
			P: "WrapModeU", "enum", "", "",1
			P: "WrapModeV", "enum", "", "",0
		}}
		FileName: "textures/trans-clamp.png"
		RelativeFilename: "textures/trans-clamp.png"
	}}
}}
Connections:  {{
	C: "OO",400,500
	C: "OO",401,500
	C: "OP",600,400, "specularColor"
	C: "OP",601,400, "transmission"
	C: "OP",601,400, "specularAnisotropy"
	C: "OP",600,401, "specularColor"
	C: "OP",602,401, "transmission"
}}
"#
    );

    let scene = crate::load_scene(source.as_bytes(), 1.0, None, None, "fbx-test").unwrap();
    let ctx = execute_request("shared-extension-samplers.fbx");
    let settings = ResolvedModelImportSettings::resolve(&ModelImportSettings::default(), &ctx).unwrap();
    let doc = build_document(&scene, &settings, "fbx-test", &external_textures_for_scene(&scene)).unwrap();

    let expected = concat!(
        "material 'DivergentExt': extension texture samplers differ across the shared ",
        "specular/transmission/thickness/anisotropy GPU sampler binding; using the ",
        "specular sampler for transmission, anisotropy"
    );
    assert!(
        doc.diagnostics.iter().any(|line| line == expected),
        "expected divergent extension sampler diagnostic, got: {:?}",
        doc.diagnostics
    );
    assert!(
        !doc.diagnostics
            .iter()
            .any(|line| line.contains("MatchingExt") && line.contains("extension texture samplers differ")),
        "unexpected extension sampler diagnostic for MatchingExt: {:?}",
        doc.diagnostics
    );
}

#[test]
fn uv_transform_divergence_diagnostic_detects_offset_or_rotation_differences() {
    let source = include_str!("../../../tests/fixtures/textured.fbx")
        .replace(
            "\n}\n\nConnections:  {",
            r#"
	Texture: 601, "Texture::Normal", "" {
		Type: "TextureVideoClip"
		Version: 202
		TextureName: "Texture::Normal"
		Properties70:  {
			P: "UVSet", "KString", "", "", "map1"
			P: "WrapModeU", "enum", "", "",1
			P: "WrapModeV", "enum", "", "",0
			P: "Translation", "Vector3D", "Vector", "",0.6,0.5,0
			P: "Rotation", "Vector3D", "Vector", "",0,0,30
			P: "Scaling", "Vector3D", "Vector", "",2,2,1
		}
		FileName: "textures/normal.png"
		RelativeFilename: "textures/normal.png"
	}
}

Connections:  {"#,
        )
        .replace(
            "\tC: \"OP\",600,400, \"DiffuseColor\"\n",
            "\tC: \"OP\",600,400, \"DiffuseColor\"\n\tC: \"OP\",601,400, \"NormalMap\"\n",
        );

    let scene = crate::load_scene(source.as_bytes(), 1.0, None, None, "fbx-test").unwrap();
    let ctx = execute_request("uv-offset-divergence.fbx");
    let settings = ResolvedModelImportSettings::resolve(&ModelImportSettings::default(), &ctx).unwrap();
    let doc = build_document(&scene, &settings, "fbx-test", &external_textures_for_scene(&scene)).unwrap();

    assert!(
        doc.diagnostics.iter().any(|line| {
            line.contains("CubeTextured")
                && line.contains("normal texture differs from the selected base_color texture")
        }),
        "expected UV transform divergence diagnostic when rotation matches and offset differs, got: {:?}",
        doc.diagnostics
    );

    let base = MaterialUVTransform {
        tiling: [2.0, 2.0],
        offset: [0.1, 0.2],
        rotation: 0.5,
    };
    assert!(!base.approx_eq(MaterialUVTransform { rotation: 0.8, ..base }));
}
