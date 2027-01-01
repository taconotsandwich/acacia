use super::*;
use acacia_editor_host::notifications::{AUTO_DISMISS, EditorNotification, NotificationKind};

/// The words of the toast keyed `key`.
fn message(world: &acacia_ecs::World, document: &acacia_ui_mount::MountedUIInstance, key: &str) -> String {
    let label = document
        .collection_item_handle(
            world,
            document.element_handle(world, "notifications").unwrap(),
            &acacia_ui_mount::UISelectionKey::Text(key.into()),
            "notification-message",
        )
        .unwrap();
    acacia_ui_mount::presentation_text(world, document, label).unwrap()
}

/// Each toast's words, whether it is an error, and its chip's width less
/// its words' width, oldest first.
pub(super) fn toasts(app: &App, entity: acacia_core::Entity) -> Vec<(String, bool, f32)> {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let view = document.element_handle(&app.world, "notifications").unwrap();
    let width = |handle| {
        acacia_ui_mount::presentation_element_rect(&app.world, document, handle)
            .unwrap()
            .width
            .get()
    };
    acacia_ui_mount::presentation_collection(document, acacia_ui_api::UICollectionId::from_name("notifications"))
        .unwrap()
        .iter()
        .map(|row| {
            let chip = document
                .collection_item_handle(&app.world, view, &row.key, "notification")
                .unwrap();
            let label = document
                .collection_item_handle(&app.world, view, &row.key, "notification-message")
                .unwrap();
            let error = document
                .classes_at(&app.world, document.resolve(&app.world, chip).unwrap())
                .iter()
                .any(|class| class == "error");
            (
                acacia_ui_mount::presentation_text(&app.world, document, label).unwrap(),
                error,
                width(chip) - width(label),
            )
        })
        .collect()
}

/// Slint posts every Save World's outcome as a toast
/// (`app/project_actions/world.rs` 58-71), a chip 52 px wider than its words
/// (`toast.slint`).
#[test]
fn every_save_posts_a_world_saved_toast() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    thread.handle().command(|session| session.new_world(None)).unwrap();
    run_until_idle(&mut app);
    for _ in 0..2 {
        assert!(
            app.world
                .resource_mut::<acacia_window::WindowMenus>()
                .activate(PRIMARY_WINDOW_ID, "save", false)
        );
        run_until_idle(&mut app);
    }
    let toasts = toasts(&app, entity);
    assert_eq!(toasts.len(), 2, "{toasts:?}");
    for (message, error, slack) in toasts {
        assert_eq!((message.as_str(), error), ("World saved", false));
        assert!((slack - 52.0).abs() < 0.5, "chip less words: {slack}");
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A failed save posts one error toast with the session's own message,
/// which already starts "Save failed:"; Slint prefixes it a second time, a
/// defect not followed (`notifications.rs` `world_saved`).
#[test]
fn a_failed_save_posts_its_error_once() {
    let (mut app, thread, entity) = fixture();
    thread.handle().command(|session| session.new_world(None)).unwrap();
    run_until_idle(&mut app);
    assert!(
        app.world
            .resource_mut::<acacia_window::WindowMenus>()
            .activate(PRIMARY_WINDOW_ID, "save", false)
    );
    run_until_idle(&mut app);
    let toasts = toasts(&app, entity);
    assert_eq!(toasts.len(), 1, "{toasts:?}");
    let (message, error, _) = &toasts[0];
    assert!(error);
    assert!(message.starts_with("Save failed: "), "{message}");
    assert!(!message.contains("Save failed: Save failed"), "{message}");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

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
    run_until_idle(&mut app);
    let point = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let view = document.element_handle(&app.world, "notifications").unwrap();
        let toast = document
            .collection_item_handle(
                &app.world,
                view,
                &acacia_ui_mount::UISelectionKey::Text("0".into()),
                "notification",
            )
            .unwrap();
        assert_eq!(message(&app.world, document, "0"), "World saved");
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, toast).unwrap();
        [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
    };
    click_at(&mut app, point);
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let view = document.element_handle(&app.world, "notifications").unwrap();
        assert!(
            document
                .collection_item_handle(
                    &app.world,
                    view,
                    &acacia_ui_mount::UISelectionKey::Text("0".into()),
                    "notification",
                )
                .is_none()
        );
        assert_eq!(message(&app.world, document, "1"), "Export failed");
    }
    wait(&mut app, AUTO_DISMISS.as_secs_f32());
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        assert!(
            acacia_ui_mount::presentation_collection(
                document,
                acacia_ui_api::UICollectionId::from_name("notifications")
            )
            .unwrap()
            .is_empty()
        );
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// The countdown bar runs for exactly as long as the toast stays up.
#[test]
fn a_toast_countdown_bar_runs_for_the_auto_dismiss_time() {
    let (mut app, thread, entity) = fixture();
    app.world
        .resource_mut::<acacia_editor_ui::platform::EditorPlatform>()
        .notifications
        .push(EditorNotification {
            kind: NotificationKind::Info,
            message: "World saved".into(),
        });
    run_until_idle(&mut app);
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let view = document.element_handle(&app.world, "notifications").unwrap();
        let bar = document
            .collection_item_handle(
                &app.world,
                view,
                &acacia_ui_mount::UISelectionKey::Text("0".into()),
                "notification-bar",
            )
            .unwrap();
        let style = document.style(&app.world, document.resolve(&app.world, bar).unwrap());
        assert_eq!(style.animation_duration, vec![AUTO_DISMISS.as_secs_f32()]);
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
    run_until_idle(&mut app);
    let remaining = demand
        .time_until_timed_update()
        .expect("the frame the toast is dismissed on is asked for");
    assert!(
        remaining <= AUTO_DISMISS && remaining > AUTO_DISMISS / 2,
        "the request falls due when the toast times out: {remaining:?}"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Every frame here outlasts the timer it leaves, as a slow one outlasts a short
/// timer. That is no reason to run the next: the app has seen no time pass.
#[test]
fn a_timer_a_slow_frame_outlasts_waits_for_its_time() {
    fn ask_for_a_frame_almost_at_once(world: &mut acacia_ecs::World) {
        world
            .resource::<acacia_app::FrameDemand>()
            .request_update_after(std::time::Duration::from_nanos(1));
    }
    let (mut app, thread, _entity) = fixture();
    app.add_exclusive_system(acacia_ecs::Phase::Update, ask_for_a_frame_almost_at_once);
    run_until_idle(&mut app);
    assert_eq!(
        app.world
            .resource::<acacia_app::FrameDemand>()
            .time_until_timed_update(),
        Some(std::time::Duration::ZERO),
        "the timer is still there, and already due"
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
    run_until_idle(&mut app);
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
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let notifications = acacia_ui_mount::presentation_collection(
            document,
            acacia_ui_api::UICollectionId::from_name("notifications"),
        )
        .unwrap();
        assert_eq!(notifications.len(), 1);
        let toast = document
            .collection_item_handle(
                &app.world,
                document.element_handle(&app.world, "notifications").unwrap(),
                &notifications[0].key,
                "notification-message",
            )
            .unwrap();
        assert!(
            acacia_ui_mount::presentation_text(&app.world, document, toast)
                .unwrap()
                .contains("invalid")
        );
        let selected = document.element_handle(&app.world, "status-selection").unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_text(&app.world, document, selected).unwrap(),
            thread.handle().read().snapshot.selected_node_name
        );
        let context = document.element_handle(&app.world, "status-context").unwrap();
        assert!(
            acacia_ui_mount::presentation_text(&app.world, document, context)
                .unwrap()
                .starts_with("World | Selected node: ")
        );
    }
    thread.handle().command(|session| session.clear_selection()).unwrap();
    run_until_idle(&mut app);
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_text(
                &app.world,
                document,
                document.element_handle(&app.world, "status-selection").unwrap(),
            )
            .unwrap(),
            ""
        );
        assert_eq!(
            acacia_ui_mount::presentation_text(
                &app.world,
                document,
                document.element_handle(&app.world, "status-context").unwrap(),
            )
            .unwrap(),
            "World | No selection"
        );
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Slint washes only the chip under the pointer (`toast.slint`
/// `touch.has-hover`), also the older chip a newer toast pushed up a slot.
#[test]
fn the_hovered_toast_washes_after_a_newer_one_pushes_it_up() {
    let (mut app, thread, entity) = fixture();
    let push = |app: &mut App| {
        app.world
            .resource_mut::<acacia_editor_ui::platform::EditorPlatform>()
            .notifications
            .push(EditorNotification {
                kind: NotificationKind::Info,
                message: "World saved".into(),
            });
        run_until_idle(app);
    };
    let chip = |app: &App, key: &str| {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let handle = document
            .collection_item_handle(
                &app.world,
                document.element_handle(&app.world, "notifications").unwrap(),
                &acacia_ui_mount::UISelectionKey::Text(key.into()),
                "notification",
            )
            .unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, handle).unwrap();
        let fill = document
            .style(&app.world, document.resolve(&app.world, handle).unwrap())
            .background_color
            .r();
        (
            [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0],
            (fill * 255.0).round() as u8,
        )
    };
    push(&mut app);
    let (lower, _) = chip(&app, "0");
    super::menu_keys::hover(&mut app, lower);
    assert_eq!(
        chip(&app, "0").1,
        acacia_editor_theme::HOVER_BG.red,
        "the hovered chip washes"
    );
    push(&mut app);
    let (upper, _) = chip(&app, "0");
    assert!(upper[1] < lower[1], "the older chip moves up");
    assert_eq!(chip(&app, "1").0, lower, "the newer chip takes the bottom slot");
    super::menu_keys::hover(&mut app, [upper[0] + 1.0, upper[1]]);
    assert_eq!(
        (chip(&app, "0").1, chip(&app, "1").1),
        (acacia_editor_theme::HOVER_BG.red, acacia_editor_theme::POPUP_BG.red),
        "only the chip under the pointer washes"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
