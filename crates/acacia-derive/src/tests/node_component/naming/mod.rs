use super::*;

#[test]
fn humanize_splits_camel_case_wire_names() {
    assert_eq!(humanize("Material"), "Material");
    assert_eq!(humanize("SortLayer"), "Sort Layer");
    assert_eq!(humanize("CastsShadows"), "Casts Shadows");
    assert_eq!(humanize("OrderInLayer"), "Order In Layer");
    assert_eq!(humanize("UseAssetPivot"), "Use Asset Pivot");
}

#[test]
fn humanize_splits_trailing_single_letter_axes() {
    assert_eq!(humanize("PivotX"), "Pivot X");
    assert_eq!(humanize("ColorR"), "Color R");
    assert_eq!(humanize("FlipY"), "Flip Y");
}

#[test]
fn humanize_title_cases_snake_case_wire_names() {
    assert_eq!(humanize("render_mode"), "Render Mode");
    assert_eq!(humanize("half_height"), "Half Height");
    assert_eq!(humanize("speed"), "Speed");
}

#[test]
fn dimensioned_component_names_are_their_own_display_names() {
    assert_eq!(component_display_name("MeshRenderer3D"), "MeshRenderer3D");
    assert_eq!(
        component_display_name("ParticleSystem2D"),
        "ParticleSystem2D"
    );
    assert_eq!(component_display_name("ParallaxLayer"), "Parallax Layer");
}
