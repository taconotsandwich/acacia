// -----------------------------------------------------------------------
// One interpolator. Every animated value reaches a computed style through
// the shared sampler, and costs exactly what its own registry row declares:
// a promoted property is carried by the compositor while it moves, and
// everything else damages what it damages.
// -----------------------------------------------------------------------

/// A canvas of one node with nothing outstanding to redo.
fn settled_canvas() -> MountedUiInstance {
    let mut state = MountedUiInstance::new(
        std::sync::Arc::new(crate::document::UIDocument::new(DomTree::new(), Vec::new())),
        None,
    );
    state.nodes[0].dirty = DirtyFlags::empty();
    state
}

/// A one-second linear transition of `css_name` that started `elapsed`
/// seconds before the clock reads zero.
fn running(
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

#[test]
fn a_promoted_property_is_carried_by_the_compositor_until_it_stops() {
    let mut state = settled_canvas();
    let mut empty_nodes = Vec::new();
    state.transitions.insert(
        0,
        vec![running(
            "opacity",
            transition::AnimatableValue::Float(1.0),
            transition::AnimatableValue::Float(0.0),
            0.25,
        )],
    );

    tick_transitions_for_canvas(&mut state, 0.0, &mut empty_nodes);

    assert_eq!(state.nodes[0].computed_style.opacity, 0.75);
    assert_eq!(
        state.compositor_opacity.get(&0).copied(),
        Some(0.75),
        "the compositor scales the paint the node already has"
    );
    assert!(
        !state.nodes[0].dirty.intersects(DirtyFlags::PAINT_DIRTY),
        "a promoted property costs no repaint while it moves"
    );
    assert_eq!(state.transitions[&0].len(), 1, "the fade is still running");

    // The same fade, a second in: it has arrived.
    state.transitions.insert(
        0,
        vec![running(
            "opacity",
            transition::AnimatableValue::Float(1.0),
            transition::AnimatableValue::Float(0.0),
            1.0,
        )],
    );

    tick_transitions_for_canvas(&mut state, 0.0, &mut empty_nodes);

    assert_eq!(state.nodes[0].computed_style.opacity, 0.0);
    assert!(
        state.compositor_opacity.is_empty(),
        "the compositor hands the value back for the final paint"
    );
    assert!(state.nodes[0].dirty.intersects(DirtyFlags::PAINT_DIRTY));
    assert!(
        state.transitions.is_empty(),
        "a finished transition is gone"
    );
}

#[test]
fn a_moving_length_damages_layout_and_a_moving_colour_damages_paint() {
    let mut state = settled_canvas();
    let mut empty_nodes = Vec::new();
    state.transitions.insert(
        0,
        vec![running(
            "width",
            transition::AnimatableValue::Float(0.0),
            transition::AnimatableValue::Float(100.0),
            0.5,
        )],
    );

    tick_transitions_for_canvas(&mut state, 0.0, &mut empty_nodes);

    assert_eq!(
        state.nodes[0].computed_style.width,
        acacia_ui_style::LengthPercentageAuto::Px(50.0)
    );
    assert!(state.nodes[0].dirty.intersects(DirtyFlags::LAYOUT_DIRTY));
    assert!(
        state.compositor_opacity.is_empty(),
        "only a promoted property reaches the compositor"
    );

    let mut state = settled_canvas();
    state.transitions.insert(
        0,
        vec![running(
            "color",
            transition::AnimatableValue::Color(acacia_ui_style::Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            }),
            transition::AnimatableValue::Color(acacia_ui_style::Color {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            }),
            0.5,
        )],
    );

    tick_transitions_for_canvas(&mut state, 0.0, &mut empty_nodes);

    assert_eq!(state.nodes[0].computed_style.color.r, 0.5);
    assert!(state.nodes[0].dirty.intersects(DirtyFlags::PAINT_DIRTY));
    assert!(!state.nodes[0].dirty.intersects(DirtyFlags::LAYOUT_DIRTY));
}

/// A document that fades its panel out when the class is added.
fn fading_document() -> crate::document::UIDocument {
    crate::tests::document(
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

/// A reader who asked for less motion is given the value the cascade
/// produced, not the movement towards it. The same document fades for
/// everyone else.
#[test]
fn a_reader_who_asked_for_less_motion_is_given_the_value() {
    for reduced_motion in [false, true] {
        let media = MediaEnvironment {
            reduced_motion,
            ..MediaEnvironment::default()
        };
        let mut state = build_test_state(&fading_document(), None);
        let panel = state
            .dom()
            .query_selector("#panel")
            .expect("the document has a panel");
        resolve_styles_for_canvas(&mut state, media, 0.0);
        assert!(state.write_class_at(panel, "dim", true));
        resolve_styles_for_canvas(&mut state, media, 0.0);

        let moving = state.transitions.get(&panel).is_some_and(|active| {
            active
                .iter()
                .any(|state| state.segment.property == mounted_longhand("opacity"))
        });
        assert_eq!(
            moving, !reduced_motion,
            "reduced motion: {reduced_motion}, the fade must not start"
        );
        if reduced_motion {
            assert_eq!(
                state.style(panel).opacity,
                0.0,
                "the value the cascade produced is what is on screen"
            );
        }
    }
}
