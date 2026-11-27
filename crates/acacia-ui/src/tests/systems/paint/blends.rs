// A blend mode says how a subtree is laid onto what lies behind it, so the
// subtree is isolated and drawn alone first, as a filter's is; the blend is
// how that one drawing is composited. These pin what the frame records: that
// a blended box asks for a layer, that the blend is the last step of its
// chain, and that the default blend costs nothing.

use acacia_ui_paint::UiBlendMode;

/// The filtered box of the filter tests, blended as well: the filter runs on
/// the subtree, and what it produced is laid onto the backdrop.
#[test]
pub(in crate::systems) fn a_blended_subtree_is_laid_onto_its_backdrop_after_its_filter() {
    let doc = FILTERED_DOC.replace(
        "filter: blur(4px) saturate(150%);",
        "filter: blur(4px); mix-blend-mode: multiply;",
    );
    let (world, _) = layered_canvas(&doc, &[]);
    let draw_list = world.resource::<UiDrawList>();

    assert_eq!(
        draw_list.layers.len(),
        2,
        "the root and the one layer the filter and the blend share"
    );
    assert_eq!(
        only_chain(&draw_list),
        vec![UiEffect::Blur(4.0), UiEffect::Blend(UiBlendMode::Multiply)]
    );

    let doc = FILTERED_DOC.replace(
        "filter: blur(4px) saturate(150%);",
        "mix-blend-mode: difference;",
    );
    let (world, _) = layered_canvas(&doc, &[]);
    assert_eq!(
        only_chain(&world.resource::<UiDrawList>()),
        vec![UiEffect::Blend(UiBlendMode::Difference)],
        "a blend alone isolates the subtree"
    );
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
