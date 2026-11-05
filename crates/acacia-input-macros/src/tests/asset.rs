use super::*;

#[test]
fn typed_layout_assets_declare_controls_for_generated_handles() {
    let body = "name = \"ProviderPad\"\ncontrols = [{ name = \"Paddle\", value = \"button\" }]\n";
    let mut layouts = Layouts::builtin();
    assert!(layouts.add(body).is_err());
    assert!(
        layouts
            .add(&format!("type = \"OtherAsset\"\n{body}"))
            .is_err()
    );
    layouts
        .add(&format!("type = \"InputDeviceLayoutAsset\"\n{body}"))
        .unwrap();
    assert!(layouts.declares("ProviderPad/Paddle"));
}
