#[cfg(feature = "acacia-animation2d")]
extern crate acacia_animation2d_editor;
#[cfg(feature = "acacia-animation3d")]
extern crate acacia_animation3d_editor;
#[cfg(feature = "acacia-behavior")]
extern crate acacia_behavior_editor;

use acacia_editor_runtime::INSPECTION_PROVIDERS;

#[cfg(all(feature = "acacia-behavior", feature = "acacia-graph"))]
mod behavior;

#[cfg(all(feature = "acacia-behavior", feature = "acacia-graph"))]
fn provider(domain: &str) -> Box<dyn acacia_editor_runtime::InspectionProvider> {
    INSPECTION_PROVIDERS
        .iter()
        .map(|provider| provider())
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
    let mut domains = INSPECTION_PROVIDERS
        .iter()
        .map(|provider| provider().domain().to_owned())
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
