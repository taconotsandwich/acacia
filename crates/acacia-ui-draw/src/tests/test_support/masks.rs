/// `#outer` masked by a conic gradient opaque for the first quarter turn from
/// `from` and transparent after it: a radial fill a quarter of the way round.
pub fn quarter_fill_doc(from: &str) -> String {
    MASKED_DOC.replace(
        "mask-image: url(\"cutout.png\");",
        &format!("mask-image: conic-gradient(from {from}, black 25%, transparent 25%);"),
    )
}

/// The quarters of `#outer` the gradient mask the frame recorded leaves
/// visible, read at the middle of each, well away from the stop's edge.
pub fn filled_quarters(draw_list: &UIDrawList) -> Vec<&'static str> {
    let (source, _) = only_mask(draw_list);
    let acacia_ui_paint::UIMaskSource::Gradient(mask) = source else {
        panic!("a gradient mask is stored as an analytic gradient mask, not {source:?}");
    };
    assert_eq!(mask.size, [100.0, 60.0], "evaluated over the element box");
    let quarters = [
        ("top right", [75.5, 15.5]),
        ("bottom right", [75.5, 45.5]),
        ("bottom left", [25.5, 45.5]),
        ("top left", [25.5, 15.5]),
    ];
    quarters
        .into_iter()
        .filter(|(name, point)| {
            let alpha = mask.gradient.evaluate_at(mask.size, *point)[3];
            assert!(
                alpha <= 1e-4 || alpha >= 1.0 - 1e-4,
                "{name} is a hard stop's side: {alpha}"
            );
            alpha > 0.5
        })
        .map(|(name, _)| name)
        .collect()
}

/// A masked box with a child hanging below it, so the subtree the mask covers
/// is not the box that carries the mask.
pub(crate) const MASKED_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
div { position: absolute; background-color: rgb(255, 0, 0); }
#outer { left: 40px; top: 20px; width: 100px; height: 60px;
         mask-image: url("cutout.png"); }
#child { left: 0; top: 100px; width: 30px; height: 30px; }
</style></head><body>
<div id="outer"><div id="child"></div></div>
</body></html>"#;

/// The mask of the one layer the frame isolated.
pub(crate) fn only_mask(draw_list: &UIDrawList) -> (acacia_ui_paint::UIMaskSource, UIMaskMode) {
    let mut chains = draw_list.layers.chains();
    let (_, chain) = chains.next().expect("one layer carries an effect");
    assert!(chains.next().is_none(), "and only one does");
    match chain {
        [UIEffect::Mask { source, mode }] => (source.clone(), *mode),
        other => panic!("the layer was isolated for a mask, not for {other:?}"),
    }
}
