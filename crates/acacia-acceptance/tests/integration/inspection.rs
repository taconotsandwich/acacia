use acacia_inspection::InspectionRegistry;
#[cfg(all(feature = "acacia-behavior", feature = "acacia-graph"))]
use acacia_inspection::{InspectionProvider, LINKED_INSPECTION_PROVIDERS};

#[cfg(all(feature = "acacia-behavior", feature = "acacia-graph"))]
mod behavior;

#[cfg(all(feature = "acacia-behavior", feature = "acacia-graph"))]
fn provider(domain: &str) -> Box<dyn InspectionProvider> {
    let _ = acacia_behavior::inspection::behavior_inspection_provider();
    crate::initialize_editor_registry();
    LINKED_INSPECTION_PROVIDERS
        .iter()
        .map(|factory| (factory.0)())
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

#[cfg(all(unix, feature = "acacia-ui", feature = "import-worker-fixtures"))]
mod ui_sessions;

#[test]
fn the_image_links_a_provider_for_each_domain_its_packages_inspect() {
    #[cfg(feature = "acacia-animation2d")]
    let _ = acacia_animation2d::inspection::sprite_inspection_provider();
    #[cfg(feature = "acacia-animation3d")]
    let _ = acacia_animation3d::inspection::animator_inspection_provider();
    #[cfg(feature = "acacia-behavior")]
    let _ = acacia_behavior::inspection::behavior_inspection_provider();
    #[cfg(feature = "acacia-ui")]
    let _ = acacia_ui::inspection::ui_inspection_provider();
    crate::initialize_editor_registry();
    let mut domains = InspectionRegistry::from_linked()
        .domains()
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    domains.sort();
    let mut expected: Vec<&str> = [
        #[cfg(feature = "acacia-animation3d")]
        acacia_animation3d::inspection::ANIMATION3D_INSPECTION_DOMAIN,
        #[cfg(feature = "acacia-animation2d")]
        acacia_core::playback::SPRITE_PLAYBACK_INSPECTION_DOMAIN,
        #[cfg(feature = "acacia-behavior")]
        acacia_behavior::inspection::BEHAVIOR_INSPECTION_DOMAIN,
        #[cfg(feature = "acacia-ui")]
        acacia_ui::inspection::UI_INSPECTION_DOMAIN,
    ]
    .to_vec();
    expected.sort();

    assert_eq!(domains, expected);
}
