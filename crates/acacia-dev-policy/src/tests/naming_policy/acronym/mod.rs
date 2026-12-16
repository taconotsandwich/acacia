use super::*;

#[test]
fn splits_words_plurals_and_dimensions() {
    for good in [
        "Gpu", "Vca", "Http", "Url", "Hdr", "Rgba", "UIWidget", "IK", "GC", "IO", "View2DUI", "View3D", "Guid",
    ] {
        assert_eq!(correction(good), None, "{good}");
    }
    for (bad, expected) in [
        ("AsyncGPUReadback", "Gpu"),
        ("GetAllVCAs", "Vca"),
        ("HelpURLAttribute", "Url"),
        ("HTTP", "Http"),
        ("HDR", "Hdr"),
        ("RGBA8", "Rgba"),
        ("UiPanel", "UI"),
        ("Ik", "IK"),
        ("Gc", "GC"),
        ("Io", "IO"),
    ] {
        assert_eq!(correction(bad).unwrap().1, expected);
    }
}

#[test]
fn checks_public_types_and_variants_only() {
    let file = syn::parse_file("mod m { pub enum GPU { Io, Hdr } struct URL; pub const RGBA: u8 = 0; }").unwrap();
    let mut violations = Vec::new();
    check_items("src/lib.rs", &file.items, &mut violations);
    assert_eq!(violations.len(), 2);
    assert_eq!(violations[0].subject, "GPU");
    assert_eq!(violations[1].subject, "GPU::Io");
}
