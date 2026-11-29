extern crate acacia_animation2d_editor;

mod inspection;

fn provider(domain: &str) -> Box<dyn acacia_editor_runtime::InspectionProvider> {
    initialize_editor_registry();
    acacia_editor_protocol::editor_registry()
        .entries::<acacia_editor_runtime::InspectionProviderFactory>()
        .iter()
        .map(|provider| (provider.0)())
        .find(|provider| provider.domain() == domain)
        .unwrap_or_else(|| panic!("no provider is linked for {domain}"))
}

#[test]
fn the_image_links_its_package_inspection_provider() {
    initialize_editor_registry();
    let domains = acacia_editor_protocol::editor_registry()
        .entries::<acacia_editor_runtime::InspectionProviderFactory>()
        .iter()
        .map(|provider| (provider.0)().domain().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(
        domains,
        [acacia_core::playback::SPRITE_PLAYBACK_INSPECTION_DOMAIN]
    );
}

fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        acacia_animation2d_editor::register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}
