/// The filtered box of the filter tests, blended as well: the filter runs on
/// the subtree, and what it produced is laid onto the backdrop.
pub fn a_blended_subtree_is_laid_onto_its_backdrop_after_its_filter() {
    let doc = FILTERED_DOC.replace(
        "filter: blur(4px) saturate(150%);",
        "filter: blur(4px); mix-blend-mode: multiply;",
    );
    let (world, _) = layered_canvas(&doc, &[]);
    let draw_list = world.resource::<UIDrawList>();

    assert_eq!(
        draw_list.layers.len(),
        2,
        "the root and the one layer the filter and the blend share"
    );
    assert_eq!(
        only_chain(&draw_list),
        vec![UIEffect::Blur(4.0), UIEffect::Blend(UIBlendMode::Multiply)]
    );

    let doc = FILTERED_DOC.replace(
        "filter: blur(4px) saturate(150%);",
        "mix-blend-mode: difference;",
    );
    let (world, _) = layered_canvas(&doc, &[]);
    assert_eq!(
        only_chain(&world.resource::<UIDrawList>()),
        vec![UIEffect::Blend(UIBlendMode::Difference)],
        "a blend alone isolates the subtree"
    );
}
