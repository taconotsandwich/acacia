use acacia_binary::Value;

use super::*;

fn descriptor_with_pass(tag_line: &str) -> MaterialShaderDescriptor {
    let source = format!(
        r#"
type = "acacia.material.materialshader"
schema = {MATERIAL_SHADER_SCHEMA}
shader = "11111111-1111-1111-1111-111111111111"

[[passes]]
name = "main"
{tag_line}
vertex_entry = "vs_main"
fragment_entry = "fs_main"
"#
    );
    let value = toml::from_str::<Value>(&source).unwrap();
    acacia_binary::from_value(value).unwrap()
}

fn pass_table(value: &Value, list: &str) -> acacia_binary::Table {
    let Value::Table(root) = value else {
        panic!("expected a table, got {value:?}");
    };
    let Some(Value::Array(passes)) = root.get(list) else {
        panic!("expected a '{list}' array in {root:?}");
    };
    let Value::Table(pass) = &passes[0] else {
        panic!("expected a pass table, got {:?}", passes[0]);
    };
    pass.clone()
}

#[test]
fn built_in_tags_keep_their_saved_names() {
    let names: Vec<&str> = MaterialPassTag::BUILT_IN.iter().map(MaterialPassTag::name).collect();
    assert_eq!(names, ["opaque", "transparent", "shadow", "depth_only", "ui", "sprite"]);
    assert!(MaterialPassTag::BUILT_IN.iter().all(MaterialPassTag::is_built_in));
}

#[test]
fn every_built_in_tag_round_trips_through_a_descriptor_by_name() {
    for tag in MaterialPassTag::BUILT_IN {
        let descriptor = descriptor_with_pass(&format!("phase = \"{tag}\""));
        assert_eq!(descriptor.render.explicit_passes().unwrap()[0].tag, tag);

        let saved = acacia_binary::to_value(&descriptor).unwrap();
        assert_eq!(
            pass_table(&saved, "passes").get("phase"),
            Some(&Value::String(tag.name().to_owned()))
        );
        let reloaded: MaterialShaderDescriptor = acacia_binary::from_value(saved).unwrap();
        assert_eq!(reloaded, descriptor);

        let json = serde_json::to_value(&descriptor).unwrap();
        assert_eq!(json["passes"][0]["phase"], tag.name());
    }
}

#[test]
fn a_baked_pass_carries_its_tag_name() {
    let pass = MaterialPass {
        name: "outline".to_owned(),
        tag: MaterialPassTag::new("outline"),
        vertex_entry: "vs_outline".to_owned(),
        fragment_entry: Some("fs_outline".to_owned()),
        cull: MaterialCullMode::Front,
        front_face: acacia_core::FrontFace::default(),
        depth_compare: acacia_core::CompareFunction::LessEqual,
        depth_write: true,
        blend: MaterialBlendMode::Opaque,
    };
    let baked = acacia_binary::to_value(&pass).unwrap();
    let Value::Table(table) = &baked else {
        panic!("expected a table, got {baked:?}");
    };
    assert_eq!(table.get("tag"), Some(&Value::String("outline".to_owned())));
    let bytes = acacia_binary::binary_value::encode(&baked).unwrap();
    let decoded: MaterialPass =
        acacia_binary::from_value(acacia_binary::binary_value::decode(&bytes).unwrap()).unwrap();
    assert_eq!(decoded, pass);
}

#[test]
fn an_untagged_pass_is_the_default_forward_pass() {
    let descriptor = descriptor_with_pass("");
    assert_eq!(
        descriptor.render.explicit_passes().unwrap()[0].tag,
        MaterialPassTag::OPAQUE
    );
    assert_eq!(MaterialPassTag::default(), MaterialPassTag::OPAQUE);
}

#[test]
fn a_custom_tag_is_kept_by_name() {
    let descriptor = descriptor_with_pass("phase = \"outline\"");
    let tag = &descriptor.render.explicit_passes().unwrap()[0].tag;
    assert_eq!(tag, &MaterialPassTag::new("outline"));
    assert_eq!(tag.name(), "outline");
    assert_eq!(tag.to_string(), "outline");
    assert!(!tag.is_built_in());
}

#[test]
fn only_transparent_ui_and_sprite_tags_default_depth_writes_off() {
    assert!(!MaterialPassTag::TRANSPARENT.default_depth_write());
    assert!(!MaterialPassTag::UI.default_depth_write());
    assert!(!MaterialPassTag::SPRITE.default_depth_write());
    assert!(MaterialPassTag::OPAQUE.default_depth_write());
    assert!(MaterialPassTag::SHADOW.default_depth_write());
    assert!(MaterialPassTag::DEPTH_ONLY.default_depth_write());
    assert!(MaterialPassTag::new("outline").default_depth_write());
}

/// A registry whose render packages describe the renderer settings of
/// `kinds`, the camera kinds the game so draws.
fn describing(kinds: &[crate::CameraSourceKind]) -> crate::config::RenderFeatureConstructorRegistry {
    let mut registry = crate::config::RenderFeatureConstructorRegistry::new();
    for kind in kinds {
        let schema = acacia_core::SettingSchema::new(format!("{kind:?}RendererAsset"), Vec::new()).unwrap();
        registry.register_renderer_settings(*kind, schema);
    }
    registry
}

const BOTH: &[crate::CameraSourceKind] = &[crate::CameraSourceKind::Camera3D, crate::CameraSourceKind::Camera2D];

#[test]
fn every_renderer_accepts_the_built_in_tags_without_a_diagnostic() {
    let renderers = acacia_loader::RendererManifest::default();
    let features = describing(BOTH);
    assert!(material_pass_tag_diagnostics(&renderers, &features, &MaterialPassTag::BUILT_IN).is_empty());
}

#[test]
fn every_renderer_skips_a_custom_tag_and_the_build_reports_it_undrawn() {
    let baked = acacia_core::AssetId::new();
    let other = acacia_core::AssetId::new();
    let renderers = acacia_loader::RendererManifest {
        renderers: vec![
            acacia_loader::BakedRenderer {
                id: baked,
                pipeline: crate::AcaciaRendererConfig {
                    asset_type: Some("acacia.render.renderer3d".to_string()),
                    rendering_path: None,
                    settings: acacia_binary::Table::new(),
                    features: Vec::new(),
                    drawn_pass_tags: Vec::new(),
                }
                .to_binary()
                .unwrap(),
            },
            acacia_loader::BakedRenderer {
                id: other,
                pipeline: Vec::new(),
            },
        ],
        defaults: vec![baked],
        quality_levels: Vec::new(),
    };
    let features = describing(BOTH);
    let outline = MaterialPassTag::new("outline");
    let tags = [MaterialPassTag::OPAQUE, outline.clone()];

    let diagnostics = material_pass_tag_diagnostics(&renderers, &features, &tags);

    assert_eq!(
        diagnostics,
        [
            MaterialPassTagDiagnostic::Skipped {
                renderer: baked,
                tag: outline.clone(),
            },
            MaterialPassTagDiagnostic::Skipped {
                renderer: other,
                tag: outline.clone(),
            },
            MaterialPassTagDiagnostic::SkippedByDefault {
                camera: crate::CameraSourceKind::Camera2D,
                tag: outline.clone(),
            },
            MaterialPassTagDiagnostic::Undrawn { tag: outline },
        ]
    );
    assert_eq!(
        diagnostics[0].to_string(),
        format!("renderer {baked} skips the material passes tagged 'outline': it draws only the built-in tags")
    );
    assert_eq!(
        diagnostics[2].to_string(),
        "the default Camera2D renderer skips the material passes tagged 'outline': it draws only the built-in tags"
    );
    assert_eq!(
        diagnostics[3].to_string(),
        "no renderer in the project draws the material passes tagged 'outline'"
    );
}

#[test]
fn only_the_defaults_of_drawn_camera_kinds_skip_a_custom_tag() {
    let renderers = acacia_loader::RendererManifest::default();
    let outline = MaterialPassTag::new("outline");
    let only_2d = material_pass_tag_diagnostics(
        &renderers,
        &describing(&[crate::CameraSourceKind::Camera2D]),
        [&outline],
    );
    assert_eq!(
        only_2d,
        [
            MaterialPassTagDiagnostic::SkippedByDefault {
                camera: crate::CameraSourceKind::Camera2D,
                tag: outline.clone(),
            },
            MaterialPassTagDiagnostic::Undrawn { tag: outline.clone() },
        ]
    );
    let only_3d = material_pass_tag_diagnostics(&renderers, &describing(&[]), [&outline]);
    assert_eq!(
        only_3d,
        [
            MaterialPassTagDiagnostic::SkippedByDefault {
                camera: crate::CameraSourceKind::Camera3D,
                tag: outline.clone(),
            },
            MaterialPassTagDiagnostic::Undrawn { tag: outline },
        ]
    );
}

#[test]
fn baked_renderer_drawn_pass_tags_satisfy_custom_tags_and_clear_undrawn() {
    let baked = acacia_core::AssetId::new();
    let outline = MaterialPassTag::new("outline");
    let cel = MaterialPassTag::new("cel_rim");
    let renderers = acacia_loader::RendererManifest {
        renderers: vec![acacia_loader::BakedRenderer {
            id: baked,
            pipeline: crate::AcaciaRendererConfig {
                asset_type: Some("acacia.render.renderer3d".to_string()),
                rendering_path: None,
                settings: acacia_binary::Table::new(),
                features: Vec::new(),
                drawn_pass_tags: vec![outline.clone()],
            }
            .to_binary()
            .unwrap(),
        }],
        defaults: vec![baked],
        quality_levels: Vec::new(),
    };
    let features = describing(&[crate::CameraSourceKind::Camera3D]);

    let diagnostics = material_pass_tag_diagnostics(&renderers, &features, [&outline, &cel]);
    assert_eq!(
        diagnostics,
        [
            MaterialPassTagDiagnostic::Skipped {
                renderer: baked,
                tag: cel.clone(),
            },
            MaterialPassTagDiagnostic::Undrawn { tag: cel },
        ]
    );
}

#[test]
fn feature_descriptor_and_registry_drawn_pass_tags_suppress_diagnostics() {
    let baked = acacia_core::AssetId::new();
    let outline = MaterialPassTag::new("outline");
    let highlight = MaterialPassTag::new("highlight");
    let renderers = acacia_loader::RendererManifest {
        renderers: vec![acacia_loader::BakedRenderer {
            id: baked,
            pipeline: crate::AcaciaRendererConfig {
                asset_type: Some("acacia.render.renderer3d".to_string()),
                rendering_path: None,
                settings: acacia_binary::Table::new(),
                features: vec![
                    crate::config::AcaciaRenderFeatureConfig {
                        id: "game::outline".to_string(),
                        enabled: true,
                        settings: acacia_binary::Table::new(),
                        event: None,
                        order: None,
                    },
                    crate::config::AcaciaRenderFeatureConfig {
                        id: "game::highlight".to_string(),
                        enabled: false,
                        settings: acacia_binary::Table::new(),
                        event: None,
                        order: None,
                    },
                ],
                drawn_pass_tags: Vec::new(),
            }
            .to_binary()
            .unwrap(),
        }],
        defaults: vec![baked],
        quality_levels: Vec::new(),
    };

    let mut features = describing(BOTH);
    features.register(
        crate::config::RenderFeatureDescriptor::new("game::outline", "OutlineFeatureAsset")
            .with_drawn_pass_tags([outline.clone()]),
        |_| Err("diagnostic test constructs nothing".into()),
    );
    features.register(
        crate::config::RenderFeatureDescriptor::new("game::highlight", "HighlightFeatureAsset")
            .with_drawn_pass_tags([highlight.clone()]),
        |_| Err("diagnostic test constructs nothing".into()),
    );
    features.register_drawn_pass_tags(crate::CameraSourceKind::Camera2D, [outline.clone()]);

    let diagnostics = material_pass_tag_diagnostics(&renderers, &features, [&outline, &highlight]);
    assert_eq!(
        diagnostics,
        [
            MaterialPassTagDiagnostic::Skipped {
                renderer: baked,
                tag: highlight.clone(),
            },
            MaterialPassTagDiagnostic::SkippedByDefault {
                camera: crate::CameraSourceKind::Camera2D,
                tag: highlight.clone(),
            },
            MaterialPassTagDiagnostic::Undrawn { tag: highlight },
        ]
    );
}
