pub(crate) mod popup_authored {
use crate::test_support::popup_authored::*;

    use super::*;

    #[test]
    fn closed_authored_popups_do_not_participate_in_layout_or_paint() {
        let (world, canvas) = page();
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        for selector in ["#hint-a", "#hint-b", "#menu", "#dialog"] {
            let node = node_index(&world, canvas, selector);
            assert!(!state.popups.is_open(node));
            assert_eq!(
                state.style(&world, node).display,
                acacia_ui_style::Display::None
            );
        }
    }

    #[test]
    fn popup_reconciliation_preserves_explicit_hidden() {
        let (mut world, canvas) = page();
        let dialog = node_index(&world, canvas, "#dialog");
        with_canvas_mut(&mut world, canvas, |world, state| {
            state.set_hidden_slot(world, dialog, true);
            state.set_value_slot(world, dialog, "open", "true");
        });
        settle(&mut world);
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        assert!(state.popups.is_open(dialog));
        assert!(state.is_hidden_at(&world, dialog));
        assert_eq!(
            state.style(&world, dialog).display,
            acacia_ui_style::Display::None
        );
    }

    #[test]
    pub(crate) fn moving_between_tooltip_anchors_starts_a_new_delay_and_leaving_closes_it() {
crate::test_support::popup_authored::moving_between_tooltip_anchors_starts_a_new_delay_and_leaving_closes_it();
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
            demand.time_until_timed_update(),
            None,
            "a pointer resting on no anchor waits for nothing"
        );

        wait(&mut world, 0.0, [20.0, 10.0]);
        wait(&mut world, 0.1, [20.0, 10.0]);
        let remaining = demand
            .time_until_timed_update()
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
        let mut frames = world.resource_mut::<acacia_window::WindowInputFrames>();
        frames.begin_frame();
        frames.ingest(&acacia_window::WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: acacia_window::WindowEventKind::PointerLeft {
                pointer: acacia_input_core::PointerId::MOUSE,
                ends_press: false,
            },
        });
        route_frame(world);
        settle(world);
    }

    /// Let `seconds` pass with nothing reported, and route the frame they end
    /// on.
    fn wait_outside(world: &mut World, seconds: f32) {
        acacia_app::engine::TimeState::of_mut(&mut world
            .resource_mut::<acacia_app::Time>())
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
    pub(crate) fn context_click_opens_at_the_pointer_without_dismissing_its_own_menu() {
crate::test_support::popup_authored::context_click_opens_at_the_pointer_without_dismissing_its_own_menu();
}

    /// A menu with no room on its side is pushed back inside the window over
    /// what opened it, never flipped to the other side: one opened at the
    /// bottom right corner lifts over the pointer, and one asked for on the
    /// right of an anchor at the right edge overlaps that anchor. A dialog
    /// still flips, and a menu that says it may flip does.
    #[test]
    pub(crate) fn a_menu_without_room_is_clamped_into_the_window_rather_than_flipped() {
crate::test_support::popup_authored::a_menu_without_room_is_clamped_into_the_window_rather_than_flipped();
}

    /// An element that keeps its secondary press for itself raises no menu
    /// of the element around it, and the rest of that element still does.
    #[test]
    pub(crate) fn an_element_keeping_its_secondary_press_raises_no_menu_around_it() {
crate::test_support::popup_authored::an_element_keeping_its_secondary_press_raises_no_menu_around_it();
}

    #[test]
    pub(crate) fn authored_dialog_submission_closes_and_restores_focus() {
crate::test_support::popup_authored::authored_dialog_submission_closes_and_restores_focus();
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
                .resource::<UIDocumentStore>()
                .get(canvas)
                .unwrap()
                .focused_node,
            Some(opener)
        );
        hold_keys(&mut world, &["Enter"]);
        settle(&mut world);
        hold_keys(&mut world, &[]);
        tab_key(&mut world);
        assert_eq!(
            world
                .resource::<UIDocumentStore>()
                .get(canvas)
                .unwrap()
                .focused_node,
            Some(cancel)
        );
        tap_key(&mut world, &[], "Space");
        settle(&mut world);
        assert!(!up(&world, canvas, dialog));
        assert!(addressed(&world, (UIEventId::Submit, UIEventPhase::Cancel)).contains(&(canvas, dialog)));
        assert_eq!(
            world
                .resource::<UIDocumentStore>()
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
        with_canvas_mut(&mut world, canvas, |world, state| {
            state.open_popup(
                world,
                dialog,
                acacia_ui_mount::UIPopupAnchor::Point([60.0, 20.0]),
                BELOW,
                UIPopupBehavior::modal(),
            );
            state.open_popup(
                world,
                menu,
                acacia_ui_mount::UIPopupAnchor::Element(accept),
                BELOW,
                UIPopupBehavior::menu(),
            );
        });
        settle(&mut world);
        with_canvas_mut(&mut world, canvas, |world, state| {
            state.clear_value_slot(world, dialog, "open");
        });
        settle(&mut world);
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        for node in [menu, dialog] {
            assert!(!state.popups.is_open(node));
            assert_eq!(state.value_at(&world, node, "open"), None);
            assert_eq!(
                state.style(&world, node).display,
                acacia_ui_style::Display::None
            );
        }
    }

    #[test]
    fn interest_delay_end_lingers_until_elapsed_and_switches_immediately_to_another_anchor() {
        let html = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#a, #b { position: absolute; width: 50px; height: 20px; }
#a { left: 0; top: 0; interest-delay-start: 125ms; interest-delay-end: 250ms; }
#b { left: 80px; top: 0; interest-delay-start: 125ms; }
[popover] { width: 60px; height: 20px; }
</style></head><body>
<button id="a" interestfor="hint-a"></button><button id="b" interestfor="hint-b"></button>
<div id="hint-a" popover="hint">A</div>
<div id="hint-b" popover="hint">B</div>
</body></html>"#;
        let (mut world, canvas) = navigation_world(html);
        world.insert_resource(acacia_app::engine::TimeState::new().into_time());
        settle(&mut world);
        let hint_a = node_index(&world, canvas, "#hint-a");
        let hint_b = node_index(&world, canvas, "#hint-b");

        wait(&mut world, 0.0, [20.0, 10.0]);
        let t0 = world.resource::<acacia_app::Time>().elapsed_time();
        {
            let store = world.resource::<UIDocumentStore>();
            let wait_start = crate::popup::tooltip_wait(&world, store.get(canvas).unwrap(), t0 + 0.05).unwrap();
            assert!((wait_start - 0.075).abs() < 1e-6);
        }
        wait(&mut world, 0.125, [20.0, 10.0]);
        assert!(up(&world, canvas, hint_a));

        // Leave to empty area: lingers while elapsed < 250ms.
        wait(&mut world, 0.0, [180.0, 90.0]);
        let t_leave = world.resource::<acacia_app::Time>().elapsed_time();
        assert!(up(&world, canvas, hint_a));
        {
            let store = world.resource::<UIDocumentStore>();
            let state = store.get(canvas).unwrap();
            let rem = crate::popup::tooltip_wait(&world, state, t_leave + 0.125).unwrap();
            assert!((rem - 0.125).abs() < 1e-6);
            assert_eq!(crate::popup::tooltip_wait(&world, state, t_leave + 0.25), None);
            assert_eq!(crate::popup::tooltip_wait(&world, state, t_leave + 0.35), None);
        }
        wait(&mut world, 0.125, [180.0, 90.0]);
        assert!(up(&world, canvas, hint_a));

        // At exact 250ms boundary (`now - left_since < delay` becomes false), closes cleanly.
        wait(&mut world, 0.125, [180.0, 90.0]);
        assert!(!up(&world, canvas, hint_a));

        // Moving straight from #a onto #b closes #hint-a immediately without lingering.
        wait(&mut world, 0.0, [20.0, 10.0]);
        wait(&mut world, 0.125, [20.0, 10.0]);
        assert!(up(&world, canvas, hint_a));
        wait(&mut world, 0.0, [100.0, 10.0]);
        assert!(!up(&world, canvas, hint_a));
        assert!(!up(&world, canvas, hint_b));
    }

    #[test]
    fn context_menu_replaces_only_other_popovers_and_commands_drive_popovers_and_dialogs() {
        let html = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#t1, #t2 { position: absolute; width: 40px; height: 20px; top: 0; }
#t1 { left: 0; } #t2 { left: 120px; }
[popover], dialog { width: 50px; height: 20px; margin: 0; padding: 0; }
</style></head><body>
<div id="t1" acacia-contextmenu="m1"></div>
<div id="t2" acacia-contextmenu="m2"></div>
<menu id="m1" popover="manual"></menu>
<menu id="m2" popover="auto"></menu>
<dialog id="non-modal" closedby="none"></dialog>
<dialog id="req-dlg" closedby="closerequest">
  <button id="req-close" command="request-close" commandfor="req-dlg"></button>
</dialog>
<div id="pop" popover="manual">P</div>
<button id="show-pop" command="show-popover" commandfor="pop"></button>
<button id="hide-pop" command="hide-popover" commandfor="pop"></button>
<button id="toggle-pop" command="toggle-popover" commandfor="pop"></button>
<button id="open-req" command="show-modal" commandfor="req-dlg"></button>
<button id="req-locked" command="request-close" commandfor="non-modal"></button>
<button id="show-locked" command="show-popover" commandfor="non-modal"></button>
<button id="force-close" command="close" commandfor="non-modal"></button>
</body></html>"#;
        let (mut world, canvas) = navigation_world(html);
        settle(&mut world);
        let m1 = node_index(&world, canvas, "#m1");
        let m2 = node_index(&world, canvas, "#m2");
        let non_modal = node_index(&world, canvas, "#non-modal");
        let req_dlg = node_index(&world, canvas, "#req-dlg");
        let pop = node_index(&world, canvas, "#pop");

        // Open non-modal dialog; right-clicking #t1 opens #m1 without closing dialog.
        with_canvas_mut(&mut world, canvas, |world, state| {
            state.open_popup(
                world,
                non_modal,
                acacia_ui_mount::UIPopupAnchor::Point([10.0, 40.0]),
                BELOW,
                UIPopupBehavior {
                    modal: false,
                    dismiss_on_click_away: false,
                    dismiss_on_escape: false,
                },
            );
        });
        settle(&mut world);
        report_pointer(&mut world, PRIMARY_WINDOW_ID, [10.0, 10.0], &["RightButton"]);
        report_pointer(&mut world, PRIMARY_WINDOW_ID, [10.0, 10.0], &[]);
        settle(&mut world);
        assert!(up(&world, canvas, m1));
        assert!(up(&world, canvas, non_modal));

        // Re-raising #m1 does not emit Replaced for #m1.
        report_pointer(&mut world, PRIMARY_WINDOW_ID, [10.0, 10.0], &["RightButton"]);
        report_pointer(&mut world, PRIMARY_WINDOW_ID, [10.0, 10.0], &[]);
        assert!(!closed(&world).contains(&(m1, acacia_ui_api::UIPopupReason::Replaced)));
        settle(&mut world);
        assert!(up(&world, canvas, m1));

        // Right-clicking #t2 opens #m2 and closes #m1 with Replaced, leaving #non-modal open.
        report_pointer(&mut world, PRIMARY_WINDOW_ID, [140.0, 10.0], &[]);
        report_pointer(&mut world, PRIMARY_WINDOW_ID, [140.0, 10.0], &["RightButton"]);
        report_pointer(&mut world, PRIMARY_WINDOW_ID, [140.0, 10.0], &[]);
        assert!(closed(&world).contains(&(m1, acacia_ui_api::UIPopupReason::Replaced)));
        settle(&mut world);
        assert!(up(&world, canvas, m2));
        assert!(!up(&world, canvas, m1));
        assert!(up(&world, canvas, non_modal));

        // Built-in invoker commands: request-close and close act whatever closedby says.
        let activate = |world: &mut World, selector: &str| {
            let node = node_index(world, canvas, selector);
            {
                let mut store = world.resource_mut::<UIDocumentStore>();
                let state = store.get_mut(canvas).unwrap();
                state.focused_node = Some(node);
            }
            hold_keys(world, &["Enter"]);
            settle(world);
            hold_keys(world, &[]);
        };
        activate(&mut world, "#req-locked");
        assert!(!up(&world, canvas, non_modal), "request-close asks a dialog regardless of closedby");
        activate(&mut world, "#show-locked");
        assert!(up(&world, canvas, non_modal));
        activate(&mut world, "#force-close");
        assert!(!up(&world, canvas, non_modal), "close closes dialog regardless of closedby");

        activate(&mut world, "#show-pop");
        assert!(up(&world, canvas, pop));
        activate(&mut world, "#hide-pop");
        assert!(!up(&world, canvas, pop));
        activate(&mut world, "#toggle-pop");
        assert!(up(&world, canvas, pop));
        activate(&mut world, "#toggle-pop");
        assert!(!up(&world, canvas, pop));

        activate(&mut world, "#open-req");
        assert!(up(&world, canvas, req_dlg));
        activate(&mut world, "#req-close");
        assert!(!up(&world, canvas, req_dlg));
    }

    /// HTML §4.10.6: a built-in command fires `command` at its target, naming
    /// the command, before the target opens; a custom one fires only its own.
    #[test]
    fn a_built_in_command_fires_command_at_its_target_before_it_runs() {
        const COMMAND: (UIEventId, UIEventPhase) = (UIEventId::Command, UIEventPhase::End);
        let html = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
[popover] { width: 50px; height: 20px; margin: 0; padding: 0; }
</style></head><body>
<div id="pop" popover="manual">P</div>
<button id="show-pop" command="show-popover" commandfor="pop"></button>
<button id="custom" command="--refresh" commandfor="pop"></button>
<button id="unknown" command="explode" commandfor="pop"></button>
</body></html>"#;
        let (mut world, canvas) = navigation_world(html);
        settle(&mut world);
        let pop = node_index(&world, canvas, "#pop");
        let commands = |world: &mut World, selector: &str| {
            let node = node_index(world, canvas, selector);
            {
                let mut store = world.resource_mut::<UIDocumentStore>();
                store.get_mut(canvas).unwrap().focused_node = Some(node);
            }
            hold_keys(world, &["Enter"]);
            let fired: Vec<_> = {
                let queue = world.resource::<acacia_events::EngineEventQueue>();
                let actions = queue.current_frame_ui_actions();
                actions
                    .iter()
                    .filter(|record| record.event.what() == COMMAND)
                    .map(|record| match record.event.payload.data() {
                        UIActionPayloadData::Command(command) => (record.node, command.action),
                        other => panic!("command carries its command, got {other:?}"),
                    })
                    .collect()
            };
            let kinds = frame_kinds(world);
            hold_keys(world, &[]);
            settle(world);
            (fired, kinds)
        };

        let (fired, kinds) = commands(&mut world, "#show-pop");
        assert_eq!(fired, [(pop, acacia_ui_api::UIActionId::from_name("show-popover"))]);
        let command = kinds.iter().position(|kind| *kind == COMMAND).unwrap();
        let opened = kinds
            .iter()
            .position(|kind| *kind == (UIEventId::Popup, UIEventPhase::Start))
            .unwrap();
        assert!(command < opened, "{kinds:?}");
        assert!(up(&world, canvas, pop));

        let (fired, _) = commands(&mut world, "#custom");
        assert_eq!(fired, [(pop, acacia_ui_api::UIActionId::from_name("--refresh"))]);
        let (fired, _) = commands(&mut world, "#unknown");
        assert!(fired.is_empty(), "an unknown command fires nothing: {fired:?}");
    }

    /// A `CommandEvent`'s `command` is the attribute as written (HTML
    /// §4.10.6), so `--toggle-popover` names a custom command of its own: it
    /// neither shares the built-in's id nor toggles the popover.
    #[test]
    fn a_custom_command_named_like_a_built_in_keeps_its_own_id() {
        let html = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
[popover] { width: 50px; height: 20px; margin: 0; padding: 0; }
</style></head><body>
<div id="pop" popover="manual">P</div>
<button id="built-in" command="toggle-popover" commandfor="pop"></button>
<button id="custom" command="--toggle-popover" commandfor="pop"></button>
</body></html>"#;
        let (mut world, canvas) = navigation_world(html);
        settle(&mut world);
        let pop = node_index(&world, canvas, "#pop");
        let fire = |world: &mut World, selector: &str| {
            let node = node_index(world, canvas, selector);
            {
                let mut store = world.resource_mut::<UIDocumentStore>();
                store.get_mut(canvas).unwrap().focused_node = Some(node);
            }
            hold_keys(world, &["Enter"]);
            let fired: Vec<_> = {
                let queue = world.resource::<acacia_events::EngineEventQueue>();
                let actions = queue.current_frame_ui_actions();
                actions
                    .iter()
                    .filter(|record| record.event.what() == (UIEventId::Command, UIEventPhase::End))
                    .map(|record| match record.event.payload.data() {
                        UIActionPayloadData::Command(command) => (record.node, command.action),
                        other => panic!("command carries its command, got {other:?}"),
                    })
                    .collect()
            };
            hold_keys(world, &[]);
            settle(world);
            fired
        };

        let custom = acacia_ui_api::UIActionId::from_name("--toggle-popover");
        let built_in = acacia_ui_api::UIActionId::from_name("toggle-popover");
        assert_ne!(custom, built_in);
        assert_eq!(fire(&mut world, "#custom"), [(pop, custom)]);
        assert!(!up(&world, canvas, pop), "a custom command runs no built-in");
        assert_eq!(fire(&mut world, "#built-in"), [(pop, built_in)]);
        assert!(up(&world, canvas, pop));
    }

    #[test]
    fn modal_dialog_backdrop_targets_dialog_and_closedby_any_light_dismisses_outside_box() {
        let html = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 100px; }
#opener { position: absolute; left: 0; top: 0; width: 40px; height: 20px; }
#any-dlg, #req-dlg { width: 60px; height: 30px; padding: 0; border: 0; }
</style></head><body>
<button id="opener" command="show-modal" commandfor="any-dlg"></button>
<dialog id="any-dlg" closedby="any"></dialog>
<dialog id="req-dlg"></dialog>
</body></html>"#;
        let (mut world, canvas) = navigation_world(html);
        settle(&mut world);
        let opener = node_index(&world, canvas, "#opener");
        let any_dlg = node_index(&world, canvas, "#any-dlg");
        let req_dlg = node_index(&world, canvas, "#req-dlg");

        // `command="show-modal"` centers the unanchored `<dialog>` in 200x100 -> (70, 35, 60, 30).
        report_pointer(&mut world, PRIMARY_WINDOW_ID, [10.0, 10.0], &["LeftButton"]);
        report_pointer(&mut world, PRIMARY_WINDOW_ID, [10.0, 10.0], &[]);
        settle(&mut world);
        assert!(up(&world, canvas, any_dlg));
        let rect = world
            .resource::<UIDocumentStore>()
            .get(canvas)
            .unwrap()
            .layout_rect(&world, any_dlg)
            .unwrap();
        assert_eq!([rect.x(), rect.y(), rect.width(), rect.height()], [70.0, 35.0, 60.0, 30.0]);

        // Pressing inside the dialog box keeps it open.
        report_pointer(&mut world, PRIMARY_WINDOW_ID, [100.0, 50.0], &["LeftButton"]);
        report_pointer(&mut world, PRIMARY_WINDOW_ID, [100.0, 50.0], &[]);
        settle(&mut world);
        assert!(up(&world, canvas, any_dlg));

        // Pressing on the backdrop outside the dialog box targets the dialog and dismisses `closedby="any"`.
        report_pointer(&mut world, PRIMARY_WINDOW_ID, [10.0, 10.0], &["LeftButton"]);
        assert_eq!(
            addressed(&world, (UIEventId::Press, UIEventPhase::Start)),
            vec![(canvas, any_dlg)],
            "backdrop press targets the modal dialog"
        );
        assert_eq!(closed(&world), vec![(any_dlg, acacia_ui_api::UIPopupReason::ClickAway)]);
        settle(&mut world);
        assert!(!up(&world, canvas, any_dlg));
        report_pointer(&mut world, PRIMARY_WINDOW_ID, [10.0, 10.0], &[]);
        assert!(
            addressed(&world, (UIEventId::Click, UIEventPhase::End)).is_empty(),
            "releasing after backdrop dismiss does not click #opener underneath"
        );

        // Default modal dialog (`closerequest`): backdrop click targets `<dialog>` without dismissing it.
        let req_id = world
            .resource::<UIDocumentStore>()
            .get(canvas)
            .unwrap()
            .element_handle(&world, "req-dlg")
            .unwrap();
        with_canvas_mut(&mut world, canvas, |world, state| {
            acacia_ui_mount::try_presentation_open_modal(world, state, None, canvas, req_id, None).unwrap();
        });
        settle(&mut world);
        report_pointer(&mut world, PRIMARY_WINDOW_ID, [10.0, 10.0], &["LeftButton"]);
        report_pointer(&mut world, PRIMARY_WINDOW_ID, [10.0, 10.0], &[]);
        assert!(up(&world, canvas, req_dlg));
        assert_eq!(
            addressed(&world, (UIEventId::Click, UIEventPhase::End)),
            vec![(canvas, req_dlg)]
        );
        let _ = opener;
    }
}
