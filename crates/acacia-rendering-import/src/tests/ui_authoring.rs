#[test]
fn register_ui_authoring_exposes_vfx_view() {
    super::register_ui_authoring();
    let fragments = acacia_ui_authoring::selected_ui_authoring_fragments();
    assert!(
        fragments
            .iter()
            .any(|fragment| fragment.owner().as_str() == acacia_vfx::unstable::ui::VFX_AUTHORING_OWNER)
    );
}
