/// Mount `markup` and resolve it once, so what follows is a change to a
/// document whose styles are already settled.
pub fn resolved(markup: &str) -> MountedUIInstance {
    let mut state = build_test_state(&crate::test_support::document(markup), None);
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    state
}
