use super::*;
use crate::app::action_surface::ActionSurface;

#[test]
fn generated_controls_apply_the_same_policies_in_main_and_floating_windows() {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(SwPlatform { window })).unwrap();
    let main = MainWindow::new().unwrap();
    let floating = crate::FloatingPanelWindow::new().unwrap();
    floating.set_panel_id("log".into());
    for surface in [
        ActionSurface::main(&main),
        ActionSurface::floating(&floating, &main),
    ] {
        crate::app::controls_logic::wire_controls_logic(surface);
        let logic = surface.global::<crate::ControlLogic>();
        let press = logic.invoke_pointer_gesture(
            Default::default(),
            crate::PointerGestureEvent::Press,
            "log".into(),
            10.0,
            10.0,
            true,
            true,
        );
        let drag = logic.invoke_pointer_gesture(
            press.state,
            crate::PointerGestureEvent::Move,
            "log".into(),
            20.0,
            10.0,
            true,
            true,
        );
        assert_eq!(drag.effect, crate::PointerGestureEffect::Start);
        let cancel = logic.invoke_pointer_gesture(
            drag.state,
            crate::PointerGestureEvent::Cancel,
            "log".into(),
            20.0,
            10.0,
            true,
            true,
        );
        assert_eq!(cancel.effect, crate::PointerGestureEffect::Cancel);
        let release = logic.invoke_pointer_gesture(
            cancel.state,
            crate::PointerGestureEvent::Release,
            "log".into(),
            20.0,
            10.0,
            true,
            true,
        );
        assert_eq!(release.effect, crate::PointerGestureEffect::None);

        let build = logic.invoke_build_actions(true, true, false, false);
        assert!(build.configure && build.build && build.run);
        assert!(!logic.invoke_build_actions(true, true, true, false).build);
        assert!(!logic.invoke_build_actions(true, true, false, true).run);
        let array = logic.invoke_array_actions(0, false, true, "1".into());
        assert!(array.structure && !array.move_up);
        assert_eq!(array.count_label, "1 element");
        assert!(
            !logic
                .invoke_array_actions(2, true, true, "3".into())
                .structure
        );

        let initial = crate::FollowScrollState {
            pinned: true,
            rows: 0,
        };
        let follow = logic.invoke_follow_scroll(
            initial,
            crate::FollowScrollEvent::Rows,
            20,
            0.0,
            100.0,
            400.0,
        );
        assert!(follow.scroll);
        assert_eq!(follow.offset, -300.0);
        let reader = logic.invoke_follow_scroll(
            follow.state,
            crate::FollowScrollEvent::Scrolled,
            20,
            -100.0,
            100.0,
            400.0,
        );
        let output = logic.invoke_follow_scroll(
            reader.state,
            crate::FollowScrollEvent::Rows,
            21,
            -100.0,
            100.0,
            420.0,
        );
        assert!(!output.scroll);

        let bridge = surface.global::<crate::EditorBridge>();
        let state = crate::EditCommandState {
            graph_focused: true,
            graph_clipboard: true,
            ..Default::default()
        };
        assert!(bridge.invoke_edit_commands(state.clone()).paste);
        assert!(
            !bridge
                .invoke_edit_commands(crate::EditCommandState {
                    text_focused: true,
                    ..state
                })
                .paste
        );
    }
}
