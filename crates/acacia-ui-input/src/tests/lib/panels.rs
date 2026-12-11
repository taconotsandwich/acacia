pub(crate) mod panels {
use crate::test_support::panels::*;

    use super::*;
    use acacia_ui_mount::{set_presentation_binding, set_presentation_selected_index, set_presentation_selected_key, UiBindingValue, UiSelectionKey};

    #[test]
    fn tab_home_end_and_disclosure_directions_use_the_canonical_selection() {
        let (mut world, entity) = navigation_world(PAGE);
        tab_key(&mut world);
        tap_key(&mut world, &[], "Home");
        assert_eq!(
            focused(&world, entity),
            Some(node_index(&world, entity, "#a"))
        );
        tap_key(&mut world, &[], "End");
        assert_eq!(
            focused(&world, entity),
            Some(node_index(&world, entity, "#b"))
        );
        // A press takes no focus to a header, as in Slint, so Tab brings it
        // there: past the chosen tab's content to the foldout's header.
        tab_key(&mut world);
        tab_key(&mut world);
        assert_eq!(
            focused(&world, entity),
            Some(node_index(&world, entity, "#heading"))
        );
        let fold = node_index(&world, entity, "#fold");
        tap_key(&mut world, &[], "ArrowLeft");
        assert!(!controls::panels::expanded(
            canvas(&world, entity).view(),
            fold
        ));
        tap_key(&mut world, &[], "ArrowRight");
        assert!(controls::panels::expanded(
            canvas(&world, entity).view(),
            fold
        ));
    }

    #[test]
    pub(crate) fn tabs_seed_one_selection_and_arrows_wrap_while_tab_visits_only_the_chosen_header()
    {
crate::test_support::panels::tabs_seed_one_selection_and_arrows_wrap_while_tab_visits_only_the_chosen_header();
}

    #[test]
    fn tabs_pointer_and_binding_changes_share_key_index_and_immutable_panels() {
        let (mut world, entity) = navigation_world(PAGE);
        click(&mut world, entity, "#a");
        let tabs = node_index(&world, entity, "#tabs");
        let a = node_index(&world, entity, "#a");
        assert!(canvas(&world, entity).view().is_selected(a));
        let count = canvas(&world, entity).node_count();
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap();
        let handle = state.element_handle("tabs").unwrap();
        assert!(set_presentation_selected_index(state, handle, Some(2)).unwrap());
        assert_eq!(
            state.selection_at(tabs).keys,
            vec![UiSelectionKey::Text("b".into())]
        );
        assert!(set_presentation_selected_key(
            state,
            handle,
            Some(UiSelectionKey::Text("missing".into()))
        )
        .is_err());
        assert!(set_presentation_binding(
            state,
            acacia_ui_api::UiBindingId::from_name("chosen"),
            UiBindingValue::CollectionKey(UiSelectionKey::Text("a".into()))
        )
        .unwrap());
        assert_eq!(state.selection_at(tabs).index, Some(0));
        assert_eq!(state.node_count(), count);
        assert_eq!(state.dom().node(tabs).attribute("value"), Some("b"));
    }

    #[test]
    fn hiding_a_selected_panel_rescues_focus_and_respects_the_callers_visibility_gate() {
        let (mut world, entity) = navigation_world(PAGE);
        tab_key(&mut world);
        tab_key(&mut world);
        assert_eq!(
            focused(&world, entity),
            Some(node_index(&world, entity, "#inside-b"))
        );
        let a = node_index(&world, entity, "#a");
        let pa = node_index(&world, entity, "#pa");
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap();
        state.live_node_mut(pa).unwrap().set_visible(false);
        let handle = state.element_handle("tabs").unwrap();
        set_presentation_selected_index(state, handle, Some(0)).unwrap();
        assert_eq!(state.focused_node, Some(a));
        settle_documents(&mut world);
        assert_eq!(canvas(&world, entity).style(pa).display, Display::None);
    }

    #[test]
    pub(crate) fn details_summary_activation_and_boolean_binding_share_open_and_focus() {
crate::test_support::panels::details_summary_activation_and_boolean_binding_share_open_and_focus();
}

    #[test]
    pub(crate) fn tabs_use_only_the_authored_orientation_and_report_accessibility_selection() {
crate::test_support::panels::tabs_use_only_the_authored_orientation_and_report_accessibility_selection();
}
}
