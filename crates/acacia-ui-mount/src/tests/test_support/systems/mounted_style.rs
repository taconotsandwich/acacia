// -----------------------------------------------------------------------
// Runtime style overrides in the cascade a mount resolves
// -----------------------------------------------------------------------

/// The identifier of one canonical longhand, by CSS name.
pub fn mounted_longhand(css_name: &str) -> acacia_ui_api::UiPropertyId {
    crate::longhand_id(css_name).expect("test names a canonical longhand")
}

/// Mount `markup` and resolve it once, so what follows is a change to a
/// document whose styles are already settled.
pub fn resolved(markup: &str) -> MountedUiInstance {
    let mut state = build_test_state(&crate::test_support::document(markup), None);
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    state
}
