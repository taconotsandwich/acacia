use super::*;

#[test]
fn pbr_lighting_is_shadowed_where_the_shadow_maps_fit() {
    // Forward PBR samples ten material textures: with the four shadow maps,
    // the three environment textures, ambient occlusion, LTC table and
    // contact mask that is twenty.
    assert_eq!(
        LightingVariant::choose(true, 19, 10),
        LightingVariant::Unshadowed
    );
    assert_eq!(
        LightingVariant::choose(true, 20, 10),
        LightingVariant::Shadowed
    );
    assert_eq!(
        LightingVariant::choose(true, 16, 6),
        LightingVariant::Shadowed
    );
}

#[test]
fn pbr_lighting_is_unshadowed_without_shadow_map_support() {
    assert_eq!(
        LightingVariant::choose(false, 128, 0),
        LightingVariant::Unshadowed
    );
}

#[test]
fn each_variant_declares_its_bindings() {
    let bindings = |variant| {
        layout_entries(variant)
            .iter()
            .map(|entry| entry.binding)
            .collect::<Vec<_>>()
    };
    assert_eq!(bindings(LightingVariant::Lights), [0, 1, 2, 3, 20]);
    assert_eq!(
        bindings(LightingVariant::Unshadowed),
        [0, 1, 2, 3, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 22]
    );
    assert_eq!(
        bindings(LightingVariant::Shadowed),
        (0..=22).collect::<Vec<_>>()
    );
}
