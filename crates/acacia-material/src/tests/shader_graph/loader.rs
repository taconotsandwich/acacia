use super::*;

fn bake(source: &str) -> Vec<u8> {
    let value = toml::from_str::<acacia_binary::Value>(source).expect("fixture parses");
    acacia_binary::binary_value::encode(&value).expect("fixture encodes")
}

fn load(source: &str) -> (Result<ShaderGraphMaterial, AssetError>, LoadContext) {
    let mut context = LoadContext::new(AssetId::new());
    let result = ShaderGraphMaterialLoader.load(&bake(source), &mut context);
    (result, context)
}

#[test]
fn successful_load_records_reflection_and_texture_dependencies() {
    let graph = AssetId::new();
    let texture = AssetId::new();
    let source = format!("graph_asset = \"{graph}\"\n[textures]\nAlbedo = \"{texture}\"\n");

    let (result, context) = load(&source);
    assert!(result.is_ok());
    assert_eq!(
        context.dependencies,
        vec![
            AssetId::subasset(graph, ShaderGraphReflection::SUBASSET_FRAGMENT),
            texture,
        ]
    );
}

#[test]
fn rejected_loads_do_not_record_partial_dependencies() {
    let graph = AssetId::new();
    let invalid = [
        format!("graph_asset = \"{}\"\n", AssetId::NIL),
        format!("graph_asset = \"{graph}\"\n[textures]\nAlbedo = \"{}\"\n", AssetId::NIL),
        format!("graph_asset = \"{graph}\"\nalpha_mode = \"cutoff:NaN\"\n"),
        format!("graph_asset = \"{graph}\"\nalpha_mode = \"cutoff:inf\"\n"),
        format!("graph_asset = \"{graph}\"\n[properties]\nEnabled = true\n"),
    ];

    for source in invalid {
        let (result, context) = load(&source);
        assert!(result.is_err(), "fixture must be rejected: {source}");
        assert!(
            context.dependencies.is_empty(),
            "rejected load recorded dependencies: {source}"
        );
    }
}

#[test]
fn finite_cutoff_has_no_extra_range_policy() {
    assert!(matches!(
        parse_alpha_mode("cutoff:-1"),
        Ok(AlphaMode::Cutoff(value)) if value == -1.0
    ));
}
