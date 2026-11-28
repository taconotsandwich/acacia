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
    acacia_editor_runtime::INSPECTION_PROVIDERS
        .iter()
        .map(|provider| provider())
        .find(|provider| provider.domain() == domain)
        .unwrap_or_else(|| panic!("no provider is linked for {domain}"))
}

#[test]
fn the_image_links_its_package_inspection_provider() {
    let domains = acacia_editor_runtime::INSPECTION_PROVIDERS
        .iter()
        .map(|provider| provider().domain().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(
        domains,
        [acacia_animation3d::inspection::ANIMATION3D_INSPECTION_DOMAIN]
    );
}
