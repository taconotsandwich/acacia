use acacia_script_manifest::editor::EditorOverlayDeclaration;

use super::*;

fn declared(id: &str, title: &str) -> EditorOverlayDeclaration {
    EditorOverlayDeclaration {
        id: id.into(),
        title: title.into(),
        default_display: true,
    }
}

fn live(viewport: &str, id: &str, instance: u64, visible: bool) -> ViewportOverlayState {
    ViewportOverlayState {
        viewport: viewport.into(),
        id: id.into(),
        visible,
        document: None,
        repaints: 0,
        instance,
    }
}

fn presented(id: &str, title: &str, instance: u64, visible: bool) -> PresentedOverlay {
    PresentedOverlay {
        viewport: VIEWPORT.into(),
        id: id.into(),
        title: title.into(),
        instance,
        document: None,
        repaints: 0,
        displayed: true,
        visible,
    }
}

#[test]
fn each_declared_overlay_presents_the_live_state_of_its_own_viewport_and_id() {
    crate::initialize_editor_registry();
    let services = crate::editor_services::fixture::services_for_session(acacia_editor::session::EditorSession::new());
    services.managed_editor.borrow_mut().overlays = vec![declared("first", "First"), declared("second", "Second")];
    {
        let mut overlays = services.viewport_overlays.borrow_mut();
        overlays.opened.insert(VIEWPORT.to_owned(), Ok(()));
        overlays.live = vec![
            live("another viewport", "first", 9, false),
            live(VIEWPORT, "second", 2, false),
            live(VIEWPORT, "first", 1, true),
        ];
    }

    assert_eq!(
        services.viewport_overlays(),
        vec![
            presented("first", "First", 1, true),
            presented("second", "Second", 2, false)
        ]
    );
}
