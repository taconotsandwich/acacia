use super::*;

#[test]
fn new_options_leave_the_renderers_shadows() {
    let shadows = Shadows::default();

    assert_eq!(shadows.quality(), None);
    assert_eq!(shadows.atlas_size(), None);
    assert_eq!(shadows.cascade_count(), None);
    assert_eq!(shadows.filter(), None);
}

#[test]
fn the_options_read_back_what_was_set() {
    let mut shadows = Shadows::default();
    shadows.set_quality(Some(ShadowQuality::Ultra));
    shadows.set_atlas_size(Some(1)).unwrap();
    shadows.set_cascade_count(Some(MAX_CASCADES as u32)).unwrap();
    shadows.set_filter(Some(ShadowFilter::Pcss));

    assert_eq!(shadows.quality(), Some(ShadowQuality::Ultra));
    assert_eq!(shadows.atlas_size(), Some(1));
    assert_eq!(shadows.cascade_count(), Some(4));
    assert_eq!(shadows.filter(), Some(ShadowFilter::Pcss));

    shadows.set_cascade_count(Some(1)).unwrap();
    assert_eq!(shadows.cascade_count(), Some(1));
    shadows.set_quality(None);
    shadows.set_atlas_size(None).unwrap();
    shadows.set_cascade_count(None).unwrap();
    shadows.set_filter(None);
    assert_eq!(shadows, Shadows::default());
}

#[test]
fn a_size_or_count_the_shadow_maps_cannot_have_is_refused_and_changes_nothing() {
    let mut shadows = Shadows::default();
    shadows.set_atlas_size(Some(2048)).unwrap();
    shadows.set_cascade_count(Some(2)).unwrap();

    assert_eq!(
        shadows.set_atlas_size(Some(0)),
        Err(ShadowsError::InvalidAtlasSize { atlas_size: 0 })
    );
    for count in [0, 5, u32::MAX] {
        assert_eq!(
            shadows.set_cascade_count(Some(count)),
            Err(ShadowsError::InvalidCascadeCount { cascade_count: count }),
            "{count}"
        );
    }

    assert_eq!(shadows.atlas_size(), Some(2048));
    assert_eq!(shadows.cascade_count(), Some(2));
}
