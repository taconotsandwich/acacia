// A blend mode says how a subtree is laid onto what lies behind it, so the
// subtree is isolated and drawn alone first, as a filter's is; the blend is
// how that one drawing is composited. These pin what the frame records: that
// a blended box asks for a layer, that the blend is the last step of its
// chain, and that the default blend costs nothing.

/// The filtered box of the filter tests, blended as well: the filter runs on
/// the subtree, and what it produced is laid onto the backdrop.
#[test]
pub(crate) fn a_blended_subtree_is_laid_onto_its_backdrop_after_its_filter() {
    crate::test_support::a_blended_subtree_is_laid_onto_its_backdrop_after_its_filter();
}

/// `normal` is what every box does unasked, so saying it isolates nothing.
#[test]
fn a_normally_blended_box_is_not_isolated() {
    let doc = FILTERED_DOC.replace(
        "filter: blur(4px) saturate(150%);",
        "mix-blend-mode: normal;",
    );
    let (world, _) = layered_canvas(&doc, &[]);
    assert!(world.resource::<UiDrawList>().layers.is_empty());
}
