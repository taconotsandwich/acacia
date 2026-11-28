pub(in crate::systems) mod popup_authored {
    use super::*;

    const PAGE: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#a, #b { position: absolute; width: 50px; height: 20px; }
#a { left: 0; top: 0; } #b { left: 80px; top: 0; }
tooltip, context-menu, dialog { width: 60px; height: 30px; background-color: red; }
#accept, #cancel { width: 30px; height: 20px; }
#c { position: absolute; left: 160px; top: 0; width: 50px; height: 20px; }
#keep { position: absolute; left: 0; top: 0; width: 20px; height: 20px; }
</style></head><body>
<button id="a"></button><button id="b"></button>
<div id="c"><div id="keep" context-menu="none"></div></div>
<context-menu id="c-menu" context-menu-for="c"></context-menu>
<tooltip id="hint-a" popup-anchor="a" tooltip-delay="500">A</tooltip>
<tooltip id="hint-b" popup-anchor="b" tooltip-delay="500">B</tooltip>
<context-menu id="menu" context-menu-for="a"></context-menu>
<dialog id="dialog" popup-anchor="a"><button id="accept" type="submit"></button><button id="cancel" type="cancel"></button></dialog>
</body></html>"#;

    fn settle(world: &mut World) {
        acacia_ui_mount::systems::popup::ui_popup_state_system(world);
        settle_documents(world);
        ui_popup_placement_system(world);
        ui_semantics_system(world);
    }

    fn page() -> (World, acacia_core::Entity) {
        let (mut world, canvas) = navigation_world(PAGE);
        world.insert_resource(acacia_app::Time::new());
        settle(&mut world);
        (world, canvas)
    }

    fn wait(world: &mut World, seconds: f32, position: [f32; 2]) {
        world
            .resource_mut::<acacia_app::Time>()
            .advance_seconds_before_schedule(seconds);
        hover_at(world, position);
        settle(world);
    }

    #[test]
    fn closed_authored_popups_do_not_participate_in_layout_or_paint() {
        let (world, canvas) = page();
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(canvas).unwrap();
        for selector in ["#hint-a", "#hint-b", "#menu", "#dialog"] {
            let node = node_index(&world, canvas, selector);
            assert!(!state.popups.is_open(node));
            assert_eq!(
                state.view().style(node).display,
                acacia_ui_style::Display::None
            );
        }
    }

    #[test]
    fn popup_reconciliation_preserves_explicit_visibility() {
        let (mut world, canvas) = page();
        let dialog = node_index(&world, canvas, "#dialog");
        {
            let store = world.resource_mut::<UiDocumentStore>();
            let state = store.get_mut(canvas).unwrap();
            state.set_visible_at(dialog, false);
            state.set_value_at(dialog, "open", "true");
        }
        settle(&mut world);
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(canvas).unwrap();
        assert!(state.popups.is_open(dialog));
        assert!(!state.is_visible_at(dialog));
        assert_eq!(
            state.view().style(dialog).display,
            acacia_ui_style::Display::None
        );
    }

    #[test]
    pub(in crate::systems) fn moving_between_tooltip_anchors_starts_a_new_delay_and_leaving_closes_it() {
        let (mut world, canvas) = page();
        let first = node_index(&world, canvas, "#hint-a");
        let second = node_index(&world, canvas, "#hint-b");
        wait(&mut world, 0.0, [20.0, 10.0]);
        wait(&mut world, 0.51, [20.0, 10.0]);
        assert!(up(&world, canvas, first));
        wait(&mut world, 0.0, [100.0, 10.0]);
        assert!(!up(&world, canvas, first));
        assert!(!up(&world, canvas, second));
        wait(&mut world, 0.3, [100.0, 10.0]);
        assert!(!up(&world, canvas, second));
        wait(&mut world, 0.21, [100.0, 10.0]);
        assert!(up(&world, canvas, second));
        wait(&mut world, 0.0, [180.0, 90.0]);
        assert!(!up(&world, canvas, second));
    }

    #[test]
    fn escape_dismisses_a_tooltip_until_its_anchor_is_entered_again() {
        let (mut world, canvas) = page();
        let hint = node_index(&world, canvas, "#hint-a");
        wait(&mut world, 0.0, [20.0, 10.0]);
        wait(&mut world, 0.51, [20.0, 10.0]);
        assert!(up(&world, canvas, hint));
        key_frame(&mut world, [20.0, 10.0], &["Escape"]);
        settle(&mut world);
        assert!(!up(&world, canvas, hint));
        window_keys(&mut world, PRIMARY_WINDOW_ID, &[]);
        wait(&mut world, 1.0, [20.0, 10.0]);
        assert!(!up(&world, canvas, hint));
        wait(&mut world, 0.0, [180.0, 90.0]);
        wait(&mut world, 0.0, [20.0, 10.0]);
        wait(&mut world, 0.51, [20.0, 10.0]);
        assert!(up(&world, canvas, hint));
    }

    /// Nothing but time opens a tooltip, so an on-demand host is asked ahead
    /// for the frame its delay runs out on.
    #[test]
    fn a_waiting_tooltip_asks_for_the_frame_it_opens_on() {
        let (mut world, _canvas) = page();
        let demand = acacia_app::FrameDemand::new(
            acacia_app::FrameUpdateMode::OnDemand,
            acacia_app::FrameRenderMode::OnDemand,
        );
        world.insert_resource(demand.clone());

        wait(&mut world, 0.0, [180.0, 90.0]);
        assert_eq!(
            demand.time_until_timed_frame(),
            None,
            "a pointer resting on no anchor waits for nothing"
        );

        wait(&mut world, 0.0, [20.0, 10.0]);
        wait(&mut world, 0.1, [20.0, 10.0]);
        let remaining = demand
            .time_until_timed_frame()
            .expect("the frame the tooltip opens on is asked for");
        assert!(
            remaining > std::time::Duration::from_millis(300)
                && remaining <= std::time::Duration::from_millis(500),
            "the request falls due when the delay runs out, not before: {remaining:?}"
        );
    }

    /// The pointer leaves the window, holding nothing, and the frame that
    /// reports it is routed.
    fn leave(world: &mut World) {
        let frames = world.resource_mut::<acacia_window::WindowInputFrames>();
        frames.begin_frame();
        frames.ingest(&acacia_window::WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: acacia_window::WindowEventKind::PointerLeft {
                pointer: acacia_window::WindowPointerId::MOUSE,
                ends_press: false,
            },
        });
        route_frame(world);
        settle(world);
    }

    /// Let `seconds` pass with nothing reported, and route the frame they end
    /// on.
    fn wait_outside(world: &mut World, seconds: f32) {
        world
            .resource_mut::<acacia_app::Time>()
            .advance_seconds_before_schedule(seconds);
        world
            .resource_mut::<acacia_window::WindowInputFrames>()
            .begin_frame();
        route_frame(world);
        settle(world);
    }

    /// A pointer that leaves the window leaves every anchor on it: the open
    /// tooltip closes at once, the way Slint's does when its area loses the
    /// pointer, and one still waiting never opens.
    #[test]
    fn leaving_the_window_closes_its_tooltip_and_drops_a_waiting_one() {
        let (mut world, canvas) = page();
        let hint = node_index(&world, canvas, "#hint-a");
        wait(&mut world, 0.0, [20.0, 10.0]);
        wait(&mut world, 0.51, [20.0, 10.0]);
        assert!(up(&world, canvas, hint));

        leave(&mut world);
        assert!(!up(&world, canvas, hint), "an open tooltip closes on leave");

        wait(&mut world, 0.0, [20.0, 10.0]);
        leave(&mut world);
        wait_outside(&mut world, 1.0);
        assert!(
            !up(&world, canvas, hint),
            "a tooltip still waiting when the pointer left never opens"
        );
    }

    #[test]
    pub(in crate::systems) fn context_press_opens_at_the_pointer_without_dismissing_its_own_menu() {
        let (mut world, canvas) = page();
        let menu = node_index(&world, canvas, "#menu");
        report_pointer(
            &mut world,
            PRIMARY_WINDOW_ID,
            [20.0, 10.0],
            &["RightButton"],
        );
        settle(&mut world);
        let store = world.resource::<UiDocumentStore>();
        let popup = store.get(canvas).unwrap().popups.entry(menu).unwrap();
        assert_eq!(popup.anchor, acacia_ui_mount::UiPopupAnchor::Point([20.0, 10.0]));
        assert_eq!(popup.origin(), Some([20.0, 10.0]));
        drop(store);
        report_pointer(&mut world, PRIMARY_WINDOW_ID, [180.0, 90.0], &[]);
        report_pointer(
            &mut world,
            PRIMARY_WINDOW_ID,
            [180.0, 90.0],
            &["LeftButton"],
        );
        assert!(!up(&world, canvas, menu));
        assert_eq!(
            closed(&world),
            vec![(menu, acacia_ui_api::UiPopupReason::ClickAway)]
        );
    }

    /// A menu with no room on its side is pushed back inside the window over
    /// what opened it, never flipped to the other side: one opened at the
    /// bottom right corner lifts over the pointer, and one asked for on the
    /// right of an anchor at the right edge overlaps that anchor. A dialog
    /// still flips, and a menu that says it may flip does.
    #[test]
    pub(in crate::systems) fn a_menu_without_room_is_clamped_into_the_window_rather_than_flipped() {
        let (mut world, canvas) = page();
        let (menu, dialog) = (
            node_index(&world, canvas, "#menu"),
            node_index(&world, canvas, "#dialog"),
        );
        let side = |side| acacia_ui_api::UiPopupPlacement {
            side,
            alignment: acacia_ui_api::UiPopupAlignment::Start,
            offset: acacia_ui_api::UiLengthPercentage::px(5.0),
        };
        let origin = |world: &mut World, node, point, placement, flip: Option<&str>| {
            {
                let store = world.resource_mut::<UiDocumentStore>();
                let state = store.get_mut(canvas).unwrap();
                state.close_popup(node);
                if let Some(flip) = flip {
                    state.set_value_at(node, "popup-flip", flip);
                }
                state.open_popup(
                    node,
                    acacia_ui_mount::UiPopupAnchor::Point(point),
                    placement,
                    acacia_ui_mount::UiPopupBehavior::menu(),
                );
            }
            settle(world);
            let store = world.resource::<UiDocumentStore>();
            store.get(canvas).unwrap().popups.entry(node).unwrap().origin()
        };
        let (bottom, right) = (
            side(acacia_ui_api::UiPopupSide::Bottom),
            side(acacia_ui_api::UiPopupSide::Right),
        );
        assert_eq!(
            origin(&mut world, menu, [190.0, 90.0], bottom, None),
            Some([140.0, 70.0]),
            "the 60x30 menu stays below and is pushed up and left into 200x100"
        );
        assert_eq!(
            origin(&mut world, menu, [190.0, 10.0], right, None),
            Some([140.0, 10.0]),
            "a menu asked for on the right overlaps an anchor at the right edge"
        );
        assert_eq!(
            origin(&mut world, dialog, [190.0, 90.0], bottom, None),
            Some([140.0, 55.0]),
            "a dialog with room above flips there"
        );
        assert_eq!(
            origin(&mut world, menu, [190.0, 10.0], right, Some("true")),
            Some([125.0, 10.0]),
            "a menu that may flip opens on the left"
        );
    }

    /// An element that keeps its secondary press for itself raises no menu
    /// of the element around it, and the rest of that element still does.
    #[test]
    pub(in crate::systems) fn an_element_keeping_its_secondary_press_raises_no_menu_around_it() {
        let (mut world, canvas) = page();
        let menu = node_index(&world, canvas, "#c-menu");
        report_pointer(
            &mut world,
            PRIMARY_WINDOW_ID,
            [170.0, 10.0],
            &["RightButton"],
        );
        settle(&mut world);
        assert!(!up(&world, canvas, menu));
        report_pointer(&mut world, PRIMARY_WINDOW_ID, [170.0, 10.0], &[]);
        report_pointer(
            &mut world,
            PRIMARY_WINDOW_ID,
            [200.0, 10.0],
            &["RightButton"],
        );
        settle(&mut world);
        assert!(up(&world, canvas, menu));
    }

    #[test]
    pub(in crate::systems) fn authored_dialog_submission_closes_and_restores_focus() {
        let (mut world, canvas) = page();
        let opener = node_index(&world, canvas, "#a");
        let dialog = node_index(&world, canvas, "#dialog");
        let accept = node_index(&world, canvas, "#accept");
        // A press takes no focus to a button, as in Slint; Tab brings it to
        // the opener.
        tab_key(&mut world);
        assert_eq!(
            world
                .resource::<UiDocumentStore>()
                .get(canvas)
                .unwrap()
                .focused_node,
            Some(opener)
        );
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .unwrap()
            .set_value_at(dialog, "open", "true");
        settle(&mut world);
        assert!(up(&world, canvas, dialog));
        assert_eq!(
            world
                .resource::<UiDocumentStore>()
                .get(canvas)
                .unwrap()
                .focused_node,
            Some(accept)
        );
        hold_keys(&mut world, &["Enter"]);
        settle(&mut world);
        assert!(!up(&world, canvas, dialog));
        assert!(addressed(&world, (UiEventId::Submit, UiEventPhase::End)).contains(&(canvas, dialog)));
        assert_eq!(
            world
                .resource::<UiDocumentStore>()
                .get(canvas)
                .unwrap()
                .focused_node,
            Some(opener)
        );
    }

    #[test]
    fn dialog_cancel_button_uses_keyboard_activation_and_restores_focus() {
        let (mut world, canvas) = page();
        let opener = node_index(&world, canvas, "#a");
        let dialog = node_index(&world, canvas, "#dialog");
        let cancel = node_index(&world, canvas, "#cancel");
        // A press takes no focus to a button, as in Slint; Tab brings it to
        // the opener.
        tab_key(&mut world);
        assert_eq!(
            world
                .resource::<UiDocumentStore>()
                .get(canvas)
                .unwrap()
                .focused_node,
            Some(opener)
        );
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .unwrap()
            .set_value_at(dialog, "open", "true");
        settle(&mut world);
        tab_key(&mut world);
        assert_eq!(
            world
                .resource::<UiDocumentStore>()
                .get(canvas)
                .unwrap()
                .focused_node,
            Some(cancel)
        );
        hold_keys(&mut world, &["Space"]);
        settle(&mut world);
        assert!(!up(&world, canvas, dialog));
        assert!(addressed(&world, (UiEventId::Submit, UiEventPhase::Cancel)).contains(&(canvas, dialog)));
        assert_eq!(
            world
                .resource::<UiDocumentStore>()
                .get(canvas)
                .unwrap()
                .focused_node,
            Some(opener)
        );
    }

    #[test]
    fn closing_owner_hides_a_menu_authored_before_its_owner_in_the_same_frame() {
        let (mut world, canvas) = page();
        let menu = node_index(&world, canvas, "#menu");
        let dialog = node_index(&world, canvas, "#dialog");
        let accept = node_index(&world, canvas, "#accept");
        {
            let store = world.resource_mut::<UiDocumentStore>();
            let state = store.get_mut(canvas).unwrap();
            state.open_popup(
                dialog,
                acacia_ui_mount::UiPopupAnchor::Point([60.0, 20.0]),
                BELOW,
                UiPopupBehavior::modal(),
            );
            state.open_popup(
                menu,
                acacia_ui_mount::UiPopupAnchor::Element(accept),
                BELOW,
                UiPopupBehavior::menu(),
            );
        }
        settle(&mut world);
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .unwrap()
            .set_value_at(dialog, "open", "false");
        settle(&mut world);
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(canvas).unwrap();
        for node in [menu, dialog] {
            assert!(!state.popups.is_open(node));
            assert_eq!(state.view().value(node, "open"), Some("false"));
            assert_eq!(
                state.view().style(node).display,
                acacia_ui_style::Display::None
            );
        }
    }
}
