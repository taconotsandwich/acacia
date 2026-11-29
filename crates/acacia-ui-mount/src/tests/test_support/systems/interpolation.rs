// -----------------------------------------------------------------------
// One interpolator. Every animated value reaches a computed style through
// the shared sampler, and costs exactly what its own registry row declares:
// a promoted property is carried by the compositor while it moves, and
// everything else damages what it damages.
// -----------------------------------------------------------------------

/// A canvas of one node with nothing outstanding to redo.
pub fn settled_canvas() -> MountedUiInstance {
    let mut state = MountedUiInstance::new(
        std::sync::Arc::new(crate::test_support::from_dom(DomTree::new(), Vec::new())),
        None,
    );
    state.nodes[0].dirty = DirtyFlags::empty();
    state
}

/// A one-second linear transition of `css_name` that started `elapsed`
/// seconds before the clock reads zero.
pub fn running(
    css_name: &str,
    start: transition::AnimatableValue,
    end: transition::AnimatableValue,
    elapsed: f64,
) -> transition::TransitionState {
    transition::TransitionState::new(
        transition::Segment {
            property: acacia_ui_style::longhand_id(css_name).expect("a canonical longhand"),
            start,
            end,
            duration_secs: 1.0,
            timing: acacia_ui_style::property::TimingFunction::Linear,
        },
        -elapsed,
        0.0,
    )
}

/// A document that fades its panel out when the class is added.
pub fn fading_document() -> crate::CompiledUiDocument {
    crate::test_support::document(
        r#"
            <html>
              <head><style>
                #panel { opacity: 1; transition: opacity 1s linear; }
                #panel.dim { opacity: 0; }
              </style></head>
              <body><div id="panel"></div></body>
            </html>
        "#,
    )
}
