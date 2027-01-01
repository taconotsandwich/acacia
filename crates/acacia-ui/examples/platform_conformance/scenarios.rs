use acacia_input_core::PointerId;
use acacia_window::{
    PRIMARY_WINDOW_ID, PointerButton, PointerKind, WindowAccessibility, WindowAccessibilityRequest,
    WindowAccessibilityRole, WindowAccessibilityValue, WindowClipboardOutcome, WindowClipboardRequestId,
    WindowClipboardResult, WindowCommand, WindowEventKind, WindowInputFrames, WindowTextEvent,
};
use {
    acacia_ui_api::{
        UIActionModifiers, UIActionPayloadData, UIEventId, UIEventPhase, UIPointerId, UIPointerType, UIPropertyId,
    },
    acacia_ui_mount::{UICanvas, UIDocumentStore},
};

use super::fixture::{Fixture, SECONDARY};

pub fn platform_geometry(fixture: &mut Fixture) {
    let field = fixture.handle("field");
    let rect = acacia_ui_mount::presentation_element_rect(&fixture.app.world, &fixture.state(), field).unwrap();
    assert_eq!(rect.width.get(), 200.0);
    let update = fixture.platform();
    let field_id = fixture.accessibility_id("field");
    let node = update.changed.iter().find(|node| node.id == field_id).unwrap();
    assert_eq!(node.role, WindowAccessibilityRole::TextInput);
    assert_eq!(
        node.bounds,
        [
            rect.x * fixture.scale,
            rect.y * fixture.scale,
            200.0 * fixture.scale,
            32.0 * fixture.scale
        ]
    );
    let root = update.changed.iter().find(|node| Some(node.id) == update.root).unwrap();
    assert_eq!(root.bounds, [0.0, 0.0, 320.0 * fixture.scale, 240.0 * fixture.scale]);
    fixture.frame(&[]);
    assert!(
        fixture
            .app
            .world
            .resource_mut::<WindowAccessibility>()
            .take_update(SECONDARY)
            .is_none()
    );
}

pub fn text_and_clipboard(fixture: &mut Fixture) {
    fixture.ask("field", WindowAccessibilityRequest::Focus);
    let field = fixture.handle("field");
    assert_eq!(
        fixture.state().focused_node,
        Some(fixture.state().resolve(&fixture.app.world, field).unwrap())
    );
    assert!(fixture.commands().iter().any(|command| matches!(command,
        WindowCommand::SetTextInputEnabled { id, enabled: true } if *id == SECONDARY)));
    fixture.frame(&[
        (SECONDARY, WindowEventKind::Text(WindowTextEvent::CompositionStarted)),
        (
            SECONDARY,
            WindowEventKind::Text(WindowTextEvent::CompositionUpdated {
                text: "候".into(),
                selection: Some((0, 3)),
            }),
        ),
        (
            PRIMARY_WINDOW_ID,
            WindowEventKind::Text(WindowTextEvent::Committed("wrong window".into())),
        ),
    ]);
    assert_eq!(fixture.text(), "");
    assert_eq!(fixture.state().composition(&fixture.app.world).unwrap().preedit, "候");
    assert!(
        !fixture
            .actions()
            .iter()
            .any(|record| record.event.edited() == Some(UIPropertyId::TEXT))
    );
    fixture.frame(&[]);
    assert_eq!(fixture.state().composition(&fixture.app.world).unwrap().preedit, "候");
    fixture.frame(&[
        (
            SECONDARY,
            WindowEventKind::Text(WindowTextEvent::Committed("候選".into())),
        ),
        (SECONDARY, WindowEventKind::Text(WindowTextEvent::CompositionEnded)),
    ]);
    assert_eq!(fixture.text(), "候選");
    assert!(fixture.state().composition(&fixture.app.world).is_none());
    assert_eq!(
        fixture
            .actions()
            .iter()
            .filter(|record| record.event.edited() == Some(UIPropertyId::TEXT))
            .count(),
        1
    );
    fixture.assert_primary_untouched();

    fixture.tap("End");
    fixture.key("ShiftLeft", true);
    fixture.tap("Home");
    fixture.key("ShiftLeft", false);
    fixture.chord("KeyC");
    let write = fixture
        .commands()
        .into_iter()
        .find_map(|command| match command {
            WindowCommand::WriteClipboardText { id, request, text } => {
                assert_eq!(id, SECONDARY);
                assert_eq!(text, "候選");
                Some(request)
            }
            _ => None,
        })
        .expect("copy requests the selected text from the secondary window");
    reply(fixture, SECONDARY, write, WindowClipboardOutcome::Written);
    assert_eq!(fixture.text(), "候選");
    fixture.chord("KeyV");
    let request = read_request(fixture);
    reply(
        fixture,
        PRIMARY_WINDOW_ID,
        request,
        WindowClipboardOutcome::Text("wrong window".into()),
    );
    assert_eq!(fixture.text(), "候選");
    assert!(
        fixture
            .app
            .world
            .resource::<WindowInputFrames>()
            .get(SECONDARY)
            .unwrap()
            .is_clipboard_pending(request)
    );
    reply(
        fixture,
        SECONDARY,
        request,
        WindowClipboardOutcome::Text("pasted".into()),
    );
    assert_eq!(fixture.text(), "pasted");
    assert_eq!(
        fixture
            .actions()
            .iter()
            .filter(|record| record.event.edited() == Some(UIPropertyId::TEXT))
            .count(),
        1
    );
    reply(
        fixture,
        SECONDARY,
        request,
        WindowClipboardOutcome::Text("duplicate".into()),
    );
    assert_eq!(fixture.text(), "pasted");

    fixture.chord("KeyV");
    let abandoned = read_request(fixture);
    fixture.frame(&[(SECONDARY, WindowEventKind::Focused(false))]);
    reply(
        fixture,
        SECONDARY,
        abandoned,
        WindowClipboardOutcome::Text("late reply".into()),
    );
    assert_eq!(fixture.text(), "pasted");
    fixture.frame(&[(SECONDARY, WindowEventKind::Focused(true))]);
    fixture.assert_primary_untouched();
}

fn read_request(fixture: &mut Fixture) -> WindowClipboardRequestId {
    fixture
        .commands()
        .into_iter()
        .find_map(|command| match command {
            WindowCommand::ReadClipboardText { id, request } => {
                assert_eq!(id, SECONDARY);
                Some(request)
            }
            _ => None,
        })
        .expect("paste asks the secondary platform for clipboard text")
}

fn reply(
    fixture: &mut Fixture,
    window: acacia_core::WindowId,
    request: WindowClipboardRequestId,
    outcome: WindowClipboardOutcome,
) {
    fixture.frame(&[(
        window,
        WindowEventKind::Clipboard(WindowClipboardResult { request, outcome }),
    )]);
}

pub fn pointers(fixture: &mut Fixture) {
    for (id, kind, public_kind, name) in [
        (101, PointerKind::Touch, UIPointerType::Touch, "first"),
        (202, PointerKind::Pen, UIPointerType::Pen, "second"),
    ] {
        let handle = fixture.handle(name);
        let at = fixture.physical_center(name);
        let pointer = PointerId(id);
        fixture.key("MetaLeft", true);
        fixture.frame(&[
            (SECONDARY, moved(pointer, kind, at)),
            (SECONDARY, button(pointer, kind, true)),
        ]);
        let action = fixture
            .actions()
            .iter()
            .find(|record| {
                record.event.what() == (UIEventId::Press, UIEventPhase::Start)
                    && record.event.source == acacia_events::entity_to_u64(handle)
            })
            .cloned()
            .expect("the contact reaches its control");
        assert_eq!(action.event.window, SECONDARY.value());
        assert!(action.event.modifiers.contains(UIActionModifiers::META));
        let UIActionPayloadData::Pointer(facts) = action.event.payload.data() else {
            panic!("pointer payload");
        };
        assert_eq!(facts.pointer, UIPointerId::new(id + 1));
        assert_eq!(facts.pointer_type, public_kind);
        assert_eq!(facts.pressure, 0.5);
        assert_eq!(
            [facts.window_x, facts.window_y],
            [at[0] / fixture.scale, at[1] / fixture.scale]
        );
        fixture.key("MetaLeft", false);
        fixture.frame(&[(SECONDARY, button(pointer, kind, false))]);
        assert!(fixture.actions().iter().any(|record| {
            record.event.what() == (UIEventId::Press, UIEventPhase::End)
                && record.event.source == acacia_events::entity_to_u64(handle)
        }));
        assert!(fixture.actions().iter().any(|record| {
            record.event.what() == (UIEventId::Command, UIEventPhase::End)
                && record.event.source == acacia_events::entity_to_u64(handle)
        }));
        fixture.assert_primary_untouched();
    }
}

fn moved(pointer: PointerId, kind: PointerKind, at: [f32; 2]) -> WindowEventKind {
    WindowEventKind::PointerMoved {
        pointer,
        kind,
        x: at[0],
        y: at[1],
        pressure: Some(0.5),
    }
}

fn button(pointer: PointerId, kind: PointerKind, pressed: bool) -> WindowEventKind {
    WindowEventKind::PointerButton {
        pointer,
        kind,
        button: PointerButton::Left,
        pressed,
    }
}

pub fn navigation_and_accessibility(fixture: &mut Fixture) {
    fixture.ask("first", WindowAccessibilityRequest::Focus);
    fixture.tap("Tab");
    let second = fixture.handle("second");
    assert_eq!(
        fixture.state().focused_node,
        Some(fixture.state().resolve(&fixture.app.world, second).unwrap())
    );

    let platform = fixture.platform();
    assert_eq!(platform.focus, Some(fixture.accessibility_id("second")));

    fixture.ask("toggle", WindowAccessibilityRequest::Invoke);
    assert!(fixture.actions().iter().any(|record| {
        record.event.changed() == Some(UIPropertyId::VALUE)
            && record.event.source == acacia_events::entity_to_u64(fixture.handle("toggle"))
    }));
    let toggle = fixture.accessibility_id("toggle");
    assert_eq!(
        fixture
            .platform()
            .changed
            .iter()
            .find(|node| node.id == toggle)
            .unwrap()
            .value,
        WindowAccessibilityValue::Toggle(true)
    );
    fixture.ask("field", WindowAccessibilityRequest::SetText("accessible".into()));
    assert_eq!(fixture.text(), "accessible");
    fixture.ask("first", WindowAccessibilityRequest::Invoke);
    assert!(fixture.actions().iter().any(|record| {
        record.event.what() == (UIEventId::Command, UIEventPhase::End)
            && record.event.source == acacia_events::entity_to_u64(fixture.handle("first"))
    }));
    fixture.assert_primary_untouched();
}

pub fn disposal(fixture: &mut Fixture) {
    let stale = fixture.handle("field");
    let old_ids: Vec<_> = fixture
        .platform()
        .changed
        .iter()
        .filter(|node| node.role != WindowAccessibilityRole::Window)
        .map(|node| node.id)
        .collect();
    assert!(fixture.app.world.remove_component::<UICanvas>(fixture.secondary));
    fixture.frame(&[]);
    assert!(
        !fixture
            .app
            .world
            .resource::<UIDocumentStore>()
            .contains(fixture.secondary)
    );
    assert!(
        fixture
            .app
            .world
            .resource::<UIDocumentStore>()
            .contains(fixture.primary)
    );
    let update = fixture
        .app
        .world
        .resource_mut::<WindowAccessibility>()
        .take_update(SECONDARY)
        .unwrap();
    for id in old_ids {
        assert!(update.removed.contains(&id), "disposed semantics must be retired");
    }
    fixture.remount();
    assert!(fixture.state().resolve(&fixture.app.world, stale).is_err());
    assert_eq!(fixture.text(), "");
    assert!(fixture.state().focused_node.is_none());
    fixture.assert_primary_untouched();
}

pub fn focus_loss(fixture: &mut Fixture) {
    let handle = fixture.handle("first");
    let at = fixture.physical_center("first");
    for (pointer, kind) in [
        (PointerId(301), PointerKind::Touch),
        (PointerId(302), PointerKind::Pen),
        (PointerId::MOUSE, PointerKind::Mouse),
    ] {
        fixture.frame(&[
            (SECONDARY, moved(pointer, kind, at)),
            (SECONDARY, button(pointer, kind, true)),
        ]);
        assert!(
            fixture
                .app
                .world
                .resource::<acacia_ui_input::UIPointerCapture>()
                .bound_on(SECONDARY)
                .any(|(id, canvas, _)| { id == UIPointerId::new(pointer.0 + 1) && canvas == fixture.secondary })
        );
        fixture.frame(&[(SECONDARY, WindowEventKind::Focused(false))]);
        assert_no_activation(fixture);
        assert!(
            fixture
                .app
                .world
                .resource::<acacia_ui_input::UIPointerCapture>()
                .bound_on(SECONDARY)
                .any(|(id, canvas, _)| id == UIPointerId::new(pointer.0 + 1) && canvas == fixture.secondary)
        );
        fixture.frame(&[(
            SECONDARY,
            WindowEventKind::PointerLeft {
                pointer,
                ends_press: false,
            },
        )]);
        assert_no_activation(fixture);
        assert!(
            fixture
                .app
                .world
                .resource::<acacia_ui_input::UIPointerCapture>()
                .bound_on(SECONDARY)
                .next()
                .is_none()
        );
        fixture.frame(&[(SECONDARY, WindowEventKind::Focused(true))]);
        assert_no_activation(fixture);
        fixture.frame(&[(SECONDARY, button(pointer, kind, false))]);
        assert_no_activation(fixture);

        fixture.frame(&[
            (SECONDARY, moved(pointer, kind, at)),
            (SECONDARY, button(pointer, kind, true)),
        ]);
        fixture.frame(&[(SECONDARY, button(pointer, kind, false))]);
        assert_eq!(
            fixture
                .actions()
                .iter()
                .filter(|record| record.event.what() == (UIEventId::Command, UIEventPhase::End)
                    && record.event.source == acacia_events::entity_to_u64(handle))
                .count(),
            1,
            "a new intentional press still activates after focus returns"
        );
        fixture.assert_primary_untouched();
    }
}

fn assert_no_activation(fixture: &Fixture) {
    assert!(
        !fixture.actions().iter().any(|record| matches!(
            record.event.what(),
            (UIEventId::Command, UIEventPhase::End) | (UIEventId::Click, UIEventPhase::End)
        )),
        "losing focus cancels a press instead of activating it"
    );
}
