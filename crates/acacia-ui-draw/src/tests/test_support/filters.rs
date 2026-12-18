/// A filter and a mask on one box are two steps of one chain, and CSS says
/// which order: the filter reads what the box drew, and the mask reads what
/// the filter produced.
pub fn a_box_that_is_both_filtered_and_masked_runs_the_filter_before_the_mask() {
    let doc = FILTERED_DOC.replace(
        "filter: blur(4px) saturate(150%);",
        "filter: blur(4px); mask-image: url(\"cutout.png\");",
    );
    let (world, _) = layered_canvas(&doc, &[]);
    let draw_list = world.resource::<UIDrawList>();

    assert_eq!(
        draw_list.layers.len(),
        2,
        "the root and the one layer both steps run on"
    );
    let chain = only_chain(&draw_list);
    assert!(
        matches!(
            chain.as_slice(),
            [UIEffect::Blur(_), UIEffect::Mask { .. }]
        ),
        "the filter runs before the mask that reads it: {chain:?}"
    );
}

/// A drop shadow is a step of the chain in the place it was written, painted
/// in its own colour or the text's, and the surface reaches as far as the
/// shadow lands and then as far again as its blur spreads.
pub fn a_drop_shadow_lands_beyond_the_subtree_in_its_own_or_the_text_colour() {
    let doc = FILTERED_DOC.replace(
        "filter: blur(4px) saturate(150%);",
        "filter: drop-shadow(4px -6px 8px rgba(0, 0, 255, 0.5)) saturate(150%); \
         color: rgb(0, 255, 0);",
    );
    let (world, _) = layered_canvas(&doc, &[]);
    let draw_list = world.resource::<UIDrawList>();
    assert_eq!(
        only_chain(&draw_list),
        vec![
            UIEffect::DropShadow {
                offset: [4.0, -6.0],
                deviation: 4.0,
                color: [0.0, 0.0, 1.0, 0.5],
            },
            UIEffect::ColorMatrix(UIColorMatrix::saturate(1.5))
        ],
        "an 8px radius blurs by a 4px deviation, as a box shadow's does"
    );
    let layer = draw_list
        .layers
        .resolve_order()
        .next()
        .expect("one layer resolves");
    assert_eq!(
        draw_list.layers.reach(layer),
        18.0,
        "six pixels to where the shadow lands, three deviations beyond"
    );
    assert_layer_rect(draw_list.layers.bounds(layer), [22.0, 2.0, 136.0, 166.0]);

    let doc = FILTERED_DOC.replace(
        "filter: blur(4px) saturate(150%);",
        "filter: drop-shadow(1px 1px); color: rgb(0, 255, 0);",
    );
    let (world, _) = layered_canvas(&doc, &[]);
    assert_eq!(
        only_chain(&world.resource::<UIDrawList>()),
        vec![UIEffect::DropShadow {
            offset: [1.0, 1.0],
            deviation: 0.0,
            color: [0.0, 1.0, 0.0, 1.0],
        }],
        "an unstated colour is the text's"
    );
}

/// A filtered box with a child hanging below it, so the subtree the filter
/// reads is not the box that carries the filter.
pub(crate) const FILTERED_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
div { position: absolute; background-color: rgb(255, 0, 0); }
#outer { left: 40px; top: 20px; width: 100px; height: 60px;
         filter: blur(4px) saturate(150%); }
#child { left: 0; top: 100px; width: 30px; height: 30px; }
</style></head><body>
<div id="outer"><div id="child"></div></div>
</body></html>"#;

/// The effect chain of the one layer the frame isolated.
pub(crate) fn only_chain(draw_list: &UIDrawList) -> Vec<UIEffect> {
    let mut chains = draw_list.layers.chains();
    let (_, chain) = chains.next().expect("one layer carries an effect");
    assert!(chains.next().is_none(), "and only one does");
    chain.to_vec()
}
