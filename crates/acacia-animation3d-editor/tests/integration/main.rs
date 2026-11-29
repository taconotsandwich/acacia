extern crate acacia_animation3d_editor;

mod inspection;

#[cfg(all(feature = "host", feature = "graph"))]
mod host;
// The Animation panel in the editor shell, which registers with the shell from
// this crate's `shell` module.
#[cfg(all(feature = "shell", feature = "animation2d", feature = "graph"))]
mod shell;
#[cfg(feature = "world-view")]
mod world_view;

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
        [acacia_animation3d::inspection::ANIMATION3D_INSPECTION_DOMAIN]
    );
}

fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        acacia_animation3d_editor::register(&mut registry);
        #[cfg(feature = "graph")]
        acacia_graph_editor::register(&mut registry);
        #[cfg(feature = "shell")]
        acacia_editor_ui::register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}
