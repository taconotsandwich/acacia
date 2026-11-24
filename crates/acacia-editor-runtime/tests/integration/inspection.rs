//! The domains a running session can be inspected for: one provider for each
//! domain the image's packages inspect, and none for a package it leaves out.

use acacia_editor_runtime::INSPECTION_PROVIDERS;

#[cfg(all(
    feature = "editor-package-acacia-animation2d",
    feature = "editor-package-acacia-animation3d"
))]
mod animation;
#[cfg(all(
    unix,
    feature = "editor-package-acacia-animation2d",
    feature = "editor-package-acacia-animation3d"
))]
mod animation_sessions;
#[cfg(all(
    feature = "editor-package-acacia-behavior",
    feature = "editor-package-acacia-graph"
))]
mod behavior;

/// The provider this image links for `domain`.
#[cfg(any(
    all(
        feature = "editor-package-acacia-animation2d",
        feature = "editor-package-acacia-animation3d"
    ),
    all(
        feature = "editor-package-acacia-behavior",
        feature = "editor-package-acacia-graph"
    )
))]
fn provider(domain: &str) -> Box<dyn acacia_editor_runtime::InspectionProvider> {
    INSPECTION_PROVIDERS
        .iter()
        .map(|provider| provider())
        .find(|provider| provider.domain() == domain)
        .unwrap_or_else(|| panic!("no provider is linked for {domain}"))
}

#[test]
fn the_image_links_a_provider_for_each_domain_its_packages_inspect() {
    let mut domains = INSPECTION_PROVIDERS
        .iter()
        .map(|provider| provider().domain().to_owned())
        .collect::<Vec<_>>();
    domains.sort();
    let mut expected: Vec<&str> = [
        #[cfg(feature = "editor-package-acacia-animation3d")]
        acacia_animation3d::inspection::ANIMATION3D_INSPECTION_DOMAIN,
        #[cfg(feature = "editor-package-acacia-animation2d")]
        acacia_core::playback::SPRITE_PLAYBACK_INSPECTION_DOMAIN,
        #[cfg(feature = "editor-package-acacia-behavior")]
        acacia_behavior::inspection::BEHAVIOR_INSPECTION_DOMAIN,
    ]
    .to_vec();
    expected.sort();

    assert_eq!(domains, expected);
}
