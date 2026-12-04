use super::*;

#[test]
fn the_feature_names_and_describes_motion_blur() {
    let feature = MotionBlurFeature::new();
    assert_eq!(feature.id(), "acacia::motion_blur");
    assert_eq!(feature.name(), "Motion Blur");
    assert!(
        feature.description().to_lowercase().contains("motion blur"),
        "{:?}",
        feature.description()
    );
}
