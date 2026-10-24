use super::*;

#[test]
fn pbr_lighting_is_shadowed_where_the_shadow_maps_fit() {
    // Forward PBR samples ten material textures: with the four shadow maps,
    // the two environment textures, ambient occlusion, LTC table and
    // contact mask that is nineteen.
    assert_eq!(
        LightingVariant::choose(true, 18, 10),
        LightingVariant::Unshadowed
    );
    assert_eq!(
        LightingVariant::choose(true, 19, 10),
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
    assert_eq!(bindings(LightingVariant::Lights), [0, 1, 2, 3, 15, 20]);
    assert_eq!(
        bindings(LightingVariant::Unshadowed),
        [0, 1, 2, 3, 10, 11, 12, 13, 14, 16, 17, 18, 19, 15, 20, 22]
    );
    assert_eq!(
        bindings(LightingVariant::Shadowed),
        (0..=14)
            .chain([16, 17, 18, 19, 15, 20, 21, 22])
            .collect::<Vec<_>>()
    );
}
