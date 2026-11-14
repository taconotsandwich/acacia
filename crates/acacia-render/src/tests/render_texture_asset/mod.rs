use super::*;

#[test]
fn render_texture_assets_reject_invalid_extents_and_non_color_formats() {
    for (width, height, format, valid) in [
        (32, 16, 0, true),
        (32, 16, 1, true),
        (0, 16, 0, false),
        (32, 0, 0, false),
        (32, 16, 2, false),
        (32, 16, 255, false),
    ] {
        let bytes = acacia_binary::binary_value::encode(&Value::Table(Table::from_iter([
            ("width".into(), Value::Integer(width)),
            ("height".into(), Value::Integer(height)),
            ("format".into(), Value::Integer(format)),
        ])))
        .unwrap();
        let mut context = LoadContext::new(AssetId::NIL);
        assert_eq!(
            RenderTextureAssetLoader.load(&bytes, &mut context).is_ok(),
            valid
        );
    }
}
