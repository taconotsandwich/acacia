pub(crate) mod panels {
use crate::test_support::panels::*;

    use super::*;
    use acacia_ui_mount::{set_presentation_binding, set_presentation_selected_index, set_presentation_selected_key, UIBindingValue, UISelectionKey};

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
            .resource_mut::<UIDocumentStore>()
            .get_mut(entity)
            .unwrap();
        let handle = state.element_handle("tabs").unwrap();
        assert!(set_presentation_selected_index(state, handle, Some(2)).unwrap());
        assert_eq!(
            state.selection_at(tabs).keys,
            vec![UISelectionKey::Text("b".into())]
        );
        assert!(set_presentation_selected_key(
            state,
            handle,
            Some(UISelectionKey::Text("missing".into()))
        )
        .is_err());
        assert!(set_presentation_binding(
            state,
            acacia_ui_api::UIBindingId::from_name("chosen"),
            UIBindingValue::CollectionKey(UISelectionKey::Text("a".into()))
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
            .resource_mut::<UIDocumentStore>()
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

    #[test]
    fn details_toggles_fire_toggle_event_honor_exclusive_name_and_default_summary() {
        let html = concat!(
            r#"<!DOCTYPE html><html><head><style>
html, body { width: 100%; height: 100%; margin: 0; padding: 0; }
details, summary, p { width: 200px; margin: 0; }
summary, p { height: 15px; }
</style></head><body>"#,
            r#"<details id="a" name="grp" open><summary id="sa">A</summary>"#,
            r#"<summary id="sa2">Extra</summary><p>Body A</p></details>"#,
            r#"<details id="b" name="grp"><summary id="sb">B</summary><p>Body B</p></details>"#,
            r#"<details id="c"><p id="cp">Body C</p></details>"#,
            r#"</body></html>"#,
        );
        let (mut world, entity) = navigation_world(html);
        let a = node_index(&world, entity, "#a");
        let b = node_index(&world, entity, "#b");
        let c = node_index(&world, entity, "#c");
        let default_sum = {
            let state = canvas(&world, entity);
            let view = state.view();
            view.children(c)
                .iter()
                .copied()
                .find(|&n| view.node(n).tag == "summary")
                .expect("default summary exists")
        };

        let toggles = |world: &acacia_ecs::World| -> Vec<(u32, UIEventPhase)> {
            acacia_ui_mount::UIActionQueueExt::ui_actions(&*world.resource::<acacia_events::EngineEventQueue>())
                .into_iter()
                .filter(|action| action.event.event == UIEventId::Popup)
                .map(|action| (action.node, action.event.phase))
                .collect()
        };

        // Clicking a second `<summary>` inside `<details>` does not toggle `<details>`.
        click(&mut world, entity, "#sa2");
        assert!(controls::panels::expanded(canvas(&world, entity).view(), a));
        assert!(toggles(&world).is_empty());

        // Clicking `<details name="grp">` B opens B, closes A, and fires `toggle` End on A and Start on B.
        click(&mut world, entity, "#sb");
        assert!(!controls::panels::expanded(canvas(&world, entity).view(), a));
        assert!(controls::panels::expanded(canvas(&world, entity).view(), b));
        assert_eq!(toggles(&world), vec![(a, UIEventPhase::End), (b, UIEventPhase::Start)]);

        // Clicking the default `<summary>` opens C and fires `toggle` Start on C.
        settle_documents(&mut world);
        let default_rect = canvas(&world, entity).layout_rect(default_sum).unwrap();
        let point = [
            default_rect.x + default_rect.width * 0.5,
            default_rect.y + default_rect.height * 0.5,
        ];
        click_at(&mut world, point);
        assert!(controls::panels::expanded(canvas(&world, entity).view(), c));
        assert_eq!(
            toggles(&world),
            vec![
                (a, UIEventPhase::End),
                (b, UIEventPhase::Start),
                (c, UIEventPhase::Start),
            ]
        );
    }
}
