use acacia_ui_style::PseudoElement;

use super::*;
use crate::components::UIPartStyles;
use crate::systems::style::resolve_styles_for_canvas;

#[test]
fn part_styles_resolve_with_part_state_and_no_taffy_node() {
    let html = r#"<!DOCTYPE html><html><head><style>
        dialog::backdrop { opacity: 0.25; }
        dialog::backdrop:hover { opacity: 0.5; }
        dialog::backdrop:active { opacity: 0.75; }
    </style></head><body><dialog id="dlg"></dialog></body></html>"#;
    let document = Arc::new(crate::test_support::document(html));
    let mut world = World::new();
    let canvas = world.spawn();
    let mut state = MountedUIInstance::mount(&mut world, canvas, document, None);
    let dlg = node(&world, &state, "dlg");
    let dlg_taffy = state
        .layout_tree
        .add_node(acacia_ui_layout::computed_to_taffy(&state.style(&world, dlg)), dlg);
    world.get_component_mut::<UILayoutState>(dlg).unwrap().taffy_node = Some(dlg_taffy);

    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert!(state.layout_tree.children(dlg_taffy).is_empty());
    assert_eq!(
        world
            .get::<UIPartStyles>(dlg)
            .unwrap()
            .get(PseudoElement::Backdrop)
            .unwrap()
            .opacity,
        0.25
    );
    assert!(state.generated.get(dlg, PseudoElement::Backdrop).is_none());

    // Owner hover does not flip part state.
    state.set_pseudo_state(&mut world, dlg, PseudoState::HOVER);
    state.mark_dirty_slot(&mut world, dlg, DirtyFlags::STYLE_DIRTY);
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(
        world
            .get::<UIPartStyles>(dlg)
            .unwrap()
            .get(PseudoElement::Backdrop)
            .unwrap()
            .opacity,
        0.25
    );

    // Part state resolves independently and can query rest or active styles.
    assert!(
        world
            .get_component_mut::<UIPartStyles>(dlg)
            .unwrap()
            .set_state(PseudoElement::Backdrop, PseudoState::HOVER | PseudoState::ACTIVE)
    );
    assert!(
        !world
            .get_component_mut::<UIPartStyles>(dlg)
            .unwrap()
            .set_state(PseudoElement::Backdrop, PseudoState::HOVER | PseudoState::ACTIVE)
    );
    state.mark_dirty_slot(&mut world, dlg, DirtyFlags::STYLE_DIRTY);
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert!(state.layout_tree.children(dlg_taffy).is_empty());
    assert_eq!(
        world
            .get::<UIPartStyles>(dlg)
            .unwrap()
            .get(PseudoElement::Backdrop)
            .unwrap()
            .opacity,
        0.75
    );
    assert_eq!(
        world
            .get::<UIPartStyles>(dlg)
            .unwrap()
            .get_in_state(PseudoElement::Backdrop, PseudoState::empty())
            .unwrap()
            .opacity,
        0.25
    );

    world.get_component_mut::<UIPartStyles>(dlg).unwrap().clear();
    assert_eq!(
        world.get::<UIPartStyles>(dlg).unwrap().state(PseudoElement::Backdrop),
        PseudoState::empty()
    );
    assert!(
        world
            .get::<UIPartStyles>(dlg)
            .unwrap()
            .get(PseudoElement::Backdrop)
            .is_none()
    );

    assert!(
        world
            .get_component_mut::<UIPartStyles>(dlg)
            .unwrap()
            .set_state(PseudoElement::Backdrop, PseudoState::HOVER)
    );
    assert!(
        world
            .get::<UIPartStyles>(dlg)
            .unwrap()
            .has_state(PseudoElement::Backdrop)
    );
    world.get_component_mut::<UIPartStyles>(dlg).unwrap().clear();
    assert_eq!(
        world.get::<UIPartStyles>(dlg).unwrap().state(PseudoElement::Backdrop),
        PseudoState::empty()
    );
    assert!(
        !world
            .get::<UIPartStyles>(dlg)
            .unwrap()
            .has_state(PseudoElement::Backdrop)
    );
}
