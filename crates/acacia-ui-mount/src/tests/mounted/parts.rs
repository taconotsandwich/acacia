use super::*;
use crate::systems::style::resolve_styles_for_canvas;

#[test]
fn part_styles_resolve_with_part_state_and_no_taffy_node() {
    let html = r#"<!DOCTYPE html><html><head><style>
        dialog::backdrop { opacity: 0.25; }
        dialog::backdrop:hover { opacity: 0.5; }
        dialog::backdrop:active { opacity: 0.75; }
    </style></head><body><dialog id="dlg"></dialog></body></html>"#;
    let document = Arc::new(crate::test_support::document(html));
    let mut state = MountedUIInstance::new(document, None);
    let dlg = node(&state, "dlg");
    let dlg_taffy = state.layout_tree.add_node(
        acacia_ui_layout::computed_to_taffy(&state.nodes[dlg as usize].computed_style),
        dlg,
    );
    state.nodes[dlg as usize].taffy_node = Some(dlg_taffy);

    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert!(state.layout_tree.children(dlg_taffy).is_empty());
    assert_eq!(
        state
            .parts
            .get(dlg, acacia_ui_style::PseudoElement::Backdrop)
            .unwrap()
            .opacity,
        0.25
    );
    assert!(
        state
            .generated
            .get(dlg, acacia_ui_style::PseudoElement::Backdrop)
            .is_none()
    );

    // Owner hover does not flip part state.
    state.nodes[dlg as usize].pseudo_state.insert(PseudoState::HOVER);
    state.live_node_mut(dlg).unwrap().mark_dirty(DirtyFlags::STYLE_DIRTY);
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(
        state
            .parts
            .get(dlg, acacia_ui_style::PseudoElement::Backdrop)
            .unwrap()
            .opacity,
        0.25
    );

    // Part state resolves independently and can query rest or active styles.
    assert!(state.parts.set_state(
        dlg,
        acacia_ui_style::PseudoElement::Backdrop,
        PseudoState::HOVER | PseudoState::ACTIVE,
    ));
    assert!(!state.parts.set_state(
        dlg,
        acacia_ui_style::PseudoElement::Backdrop,
        PseudoState::HOVER | PseudoState::ACTIVE,
    ));
    state.live_node_mut(dlg).unwrap().mark_dirty(DirtyFlags::STYLE_DIRTY);
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert!(state.layout_tree.children(dlg_taffy).is_empty());
    assert_eq!(
        state
            .parts
            .get(dlg, acacia_ui_style::PseudoElement::Backdrop)
            .unwrap()
            .opacity,
        0.75
    );
    assert_eq!(
        state
            .parts
            .get_in_state(dlg, acacia_ui_style::PseudoElement::Backdrop, PseudoState::empty())
            .unwrap()
            .opacity,
        0.25
    );

    state.parts.clear_node(dlg);
    assert_eq!(
        state.parts.state(dlg, acacia_ui_style::PseudoElement::Backdrop),
        PseudoState::empty()
    );
    assert!(state.parts.get(dlg, acacia_ui_style::PseudoElement::Backdrop).is_none());

    assert!(
        state
            .parts
            .set_state(dlg, acacia_ui_style::PseudoElement::Backdrop, PseudoState::HOVER)
    );
    state.parts.clear();
    assert_eq!(
        state.parts.state(dlg, acacia_ui_style::PseudoElement::Backdrop),
        PseudoState::empty()
    );
}
