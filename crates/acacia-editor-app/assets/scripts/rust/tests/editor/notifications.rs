use super::*;
use acacia_editor_host::notifications::{EditorNotification, NotificationKind, AUTO_DISMISS};

#[test]
fn notifications_mount_once_and_dismiss_by_their_stable_key() {
    let (mut app, thread, entity) = fixture();
    app.world
        .resource_mut::<acacia_editor_ui::platform::EditorPlatform>()
        .notifications
        .extend([
            EditorNotification {
                kind: NotificationKind::Info,
                message: "World saved".into(),
            },
            EditorNotification {
                kind: NotificationKind::Error,
                message: "Export failed".into(),
            },
        ]);
    settle(&mut app);
    let point = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let view = document.element_handle("notifications").unwrap();
        let toast = document
            .collection_item_handle(
                view,
                &acacia_ui::UiSelectionKey::Text("0".into()),
                "notification",
            )
            .unwrap();
        assert_eq!(
            acacia_ui::presentation_text(document, toast).unwrap(),
            "World saved"
        );
        let rect = acacia_ui::presentation_element_rect(&app.world, document, toast).unwrap();
        [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ]
    };
    click_at(&mut app, point);
    {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let view = document.element_handle("notifications").unwrap();
        assert!(document
            .collection_item_handle(
                view,
                &acacia_ui::UiSelectionKey::Text("0".into()),
                "notification"
            )
            .is_none());
        let toast = document
            .collection_item_handle(
                view,
                &acacia_ui::UiSelectionKey::Text("1".into()),
                "notification",
            )
            .unwrap();
        assert_eq!(
            acacia_ui::presentation_text(document, toast).unwrap(),
            "Export failed"
        );
    }
    app.world
        .resource_mut::<acacia_scripting_core::time::TimeResource>()
        .elapsed = 5.0;
    settle(&mut app);
    {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        assert!(acacia_ui::presentation_collection(
            document,
            acacia_ui_api::UiCollectionId::from_name("notifications")
        )
        .unwrap()
        .is_empty());
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Nothing but time dismisses a toast, so a host that draws only on change is
/// asked ahead for the frame it goes away on.
#[test]
fn a_toast_asks_for_the_frame_it_dismisses_itself_on() {
    let (mut app, thread, _entity) = fixture();
    let demand = app.world.resource::<acacia_app::FrameDemand>().clone();
    app.world
        .resource_mut::<acacia_editor_ui::platform::EditorPlatform>()
        .notifications
        .push(EditorNotification {
            kind: NotificationKind::Info,
            message: "World saved".into(),
        });
    settle(&mut app);
    let remaining = demand
        .time_until_timed_frame()
        .expect("the frame the toast is dismissed on is asked for");
    assert!(
        remaining <= AUTO_DISMISS && remaining > AUTO_DISMISS / 2,
        "the request falls due when the toast times out: {remaining:?}"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn rejected_edits_show_a_toast_without_resizing_the_workspace() {
    let (mut app, thread, entity) = fixture();
    thread
        .handle()
        .with_session(|session| {
            session.new_world(None);
            session.create_node();
        })
        .unwrap();
    settle(&mut app);
    let before = asset_browser::rect(&app, entity, "dock-area", None);
    let field = position_source(&app, &thread, entity);
    type_field(&mut app, entity, &field, "invalid");
    submit_field(&mut app, entity, field);
    let after = asset_browser::rect(&app, entity, "dock-area", None);
    assert_eq!(
        [after.x, after.y, after.width.get(), after.height.get()],
        [before.x, before.y, before.width.get(), before.height.get()],
    );
    {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let notifications = acacia_ui::presentation_collection(
            document,
            acacia_ui_api::UiCollectionId::from_name("notifications"),
        )
        .unwrap();
        assert_eq!(notifications.len(), 1);
        let toast = document
            .collection_item_handle(
                document.element_handle("notifications").unwrap(),
                &notifications[0].key,
                "notification",
            )
            .unwrap();
        assert!(acacia_ui::presentation_text(document, toast)
            .unwrap()
            .contains("invalid"));
        let selected = document.element_handle("status-selection").unwrap();
        assert_eq!(
            acacia_ui::presentation_text(document, selected).unwrap(),
            thread.handle().read().snapshot.selected_node_name
        );
        let context = document.element_handle("status-context").unwrap();
        assert!(acacia_ui::presentation_text(document, context)
            .unwrap()
            .starts_with("World | Selected node: "));
    }
    thread
        .handle()
        .command(|session| session.clear_selection())
        .unwrap();
    settle(&mut app);
    {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        assert_eq!(
            acacia_ui::presentation_text(
                document,
                document.element_handle("status-selection").unwrap()
            )
            .unwrap(),
            ""
        );
        assert_eq!(
            acacia_ui::presentation_text(
                document,
                document.element_handle("status-context").unwrap()
            )
            .unwrap(),
            "World | No selection"
        );
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
