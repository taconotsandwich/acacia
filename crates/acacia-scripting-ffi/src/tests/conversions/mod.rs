#[test]
fn conversion_domains_are_split_by_engine_package() {
        let facade = include_str!("../../conversions.rs");
    let facade_exports = facade.split("#[cfg(test)]").next().unwrap();
        let input = include_str!("../../conversions/input.rs");
        let animation = include_str!("../../conversions/animation.rs");

    for module in ["mod input;", "mod animation;"] {
        assert!(
            facade.contains(module),
            "conversions facade must declare `{module}`"
        );
    }
    for token in [
        "pub fn intent_to_ffi_event",
        "pub fn root_motion_mode_to_ffi",
    ] {
        assert!(
            !facade_exports.contains(token),
            "conversions facade must not own `{token}`"
        );
    }
    assert!(input.contains("pub fn intent_to_ffi_event"));
    assert!(animation.contains("pub fn root_motion_mode_to_ffi"));
}
