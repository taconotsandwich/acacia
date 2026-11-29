#[cfg(feature = "acacia-animation2d")]
extern crate acacia_animation2d_editor;
#[cfg(feature = "acacia-animation3d")]
extern crate acacia_animation3d_editor;
#[cfg(feature = "acacia-behavior")]
extern crate acacia_behavior_editor;

use acacia_editor_runtime::InspectionProviderFactory;

#[cfg(all(feature = "acacia-behavior", feature = "acacia-graph"))]
mod behavior;

#[cfg(all(feature = "acacia-behavior", feature = "acacia-graph"))]
fn provider(domain: &str) -> Box<dyn acacia_editor_runtime::InspectionProvider> {
    crate::initialize_editor_registry();
    acacia_editor_protocol::editor_registry()
        .entries::<InspectionProviderFactory>()
        .iter()
        .map(|provider| (provider.0)())
        .find(|provider| provider.domain() == domain)
        .unwrap_or_else(|| panic!("no provider is linked for {domain}"))
}

#[cfg(all(
    unix,
    feature = "acacia-animation2d",
    feature = "acacia-animation3d",
    feature = "inspection-test-support"
))]
mod animation_sessions;

#[test]
fn the_image_links_a_provider_for_each_domain_its_packages_inspect() {
    crate::initialize_editor_registry();
    let mut domains = acacia_editor_protocol::editor_registry()
        .entries::<InspectionProviderFactory>()
        .iter()
        .map(|provider| (provider.0)().domain().to_owned())
        .collect::<Vec<_>>();
    domains.sort();
    let mut expected: Vec<&str> = [
        #[cfg(feature = "acacia-animation3d")]
        acacia_animation3d::inspection::ANIMATION3D_INSPECTION_DOMAIN,
        #[cfg(feature = "acacia-animation2d")]
        acacia_core::playback::SPRITE_PLAYBACK_INSPECTION_DOMAIN,
        #[cfg(feature = "acacia-behavior")]
        acacia_behavior::inspection::BEHAVIOR_INSPECTION_DOMAIN,
    ]
    .to_vec();
    expected.sort();

    assert_eq!(domains, expected);
}
