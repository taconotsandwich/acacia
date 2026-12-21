//! Where a press on the timeline leaves keyboard focus. Slint's timeline
//! playhead and clips take a press in a touch area of their own, so the press
//! reaches no focus scope: focus stays where it was.

use super::*;
use acacia_core::Entity;

fn focused(app: &App, entity: Entity) -> Option<Entity> {
    app.world
        .resource::<UIDocumentStore>()
        .get(entity)
        .and_then(|document| document.focused_node)
}

/// Click the hierarchy filter, which takes focus, as a person does before
/// pressing somewhere else.
fn focus_the_filter(app: &mut App, entity: Entity) -> Entity {
    click_at(app, menus::point(app, entity, "hierarchy-filter", None));
    let filter = {
        let store = app.world.resource::<UIDocumentStore>();
        store
            .get(entity)
            .unwrap()
            .element_handle(&app.world, "hierarchy-filter")
            .unwrap()
    };
    assert_eq!(focused(app, entity), Some(filter), "a click focuses the filter");
    filter
}

#[test]
fn a_press_on_the_timeline_playhead_leaves_focus_where_it_was() {
    let (_temp, mut app, thread, entity, _) = timeline::project_fixture();
    let filter = focus_the_filter(&mut app, entity);
    let at = menus::point(&app, entity, "timeline-scrub", None);
    click_at(&mut app, at);
    assert_eq!(focused(&app, entity), Some(filter));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// The center of the body of the timeline's first clip.
fn clip_body(app: &App, thread: &SessionThread, entity: acacia_core::Entity) -> [f32; 2] {
    let view = thread.handle().read().snapshot.timeline_panel.clone().unwrap();
    let clip = &view.clips[0];
    let key = format!("{}:{}{}", clip.track_id.len(), clip.track_id, clip.id);
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let body = document
        .collection_item_handle(
            &app.world,
            document.element_handle(&app.world, "timeline-clips").unwrap(),
            &acacia_ui_mount::UISelectionKey::Text(key),
            "timeline-clip-body",
        )
        .unwrap();
    let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, body).unwrap();
    [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
}

/// Each toast's words and whether it is an error.
fn toast_words(app: &App, entity: acacia_core::Entity) -> Vec<(String, bool)> {
    notifications::toasts(app, entity)
        .into_iter()
        .map(|(words, error, _)| (words, error))
        .collect()
}

/// After a refused inspector edit, a press on a timeline clip leaves focus in
/// the field, as Slint's clip TouchArea does, and adds no toast: a press that
/// moves nothing is no failure, so it has nothing to report. A press on the
/// panel itself takes focus from the field, and the Edit menu's Undo is the
/// project's again.
#[test]
fn a_press_on_a_timeline_clip_after_a_refused_edit_adds_no_toast() {
    let (_temp, mut app, thread, entity, source) = timeline::project_fixture();
    for id in ["timeline-add-track", "timeline-add-clip"] {
        let at = menus::point(&app, entity, id, None);
        click_at(&mut app, at);
    }
    let added = std::fs::read(&source).unwrap();
    let field = field_focus::click_field(&mut app, &thread, entity, "duration", "field-value");
    field_focus::retype(&mut app, "abc");
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    let refused = toast_words(&app, entity);
    assert!(
        matches!(refused.as_slice(), [(words, true)] if words.contains("duration")),
        "{refused:?}"
    );

    let clip = clip_body(&app, &thread, entity);
    click_at(&mut app, clip);
    assert_eq!(focused(&app, entity), Some(field), "a clip takes no focus");
    assert_eq!(
        toast_words(&app, entity),
        refused,
        "a press that moved nothing adds no toast"
    );
    assert_eq!(std::fs::read(&source).unwrap(), added);

    let panel = menus::point(&app, entity, "timeline-panel", None);
    click_at(&mut app, panel);
    assert_ne!(focused(&app, entity), Some(field), "the panel takes focus");
    menus::open(&mut app, entity, "menu-edit");
    let undo = menus::point(&app, entity, "menu-edit", Some("undo"));
    click_at(&mut app, undo);
    let view = thread.handle().read().snapshot.timeline_panel.clone().unwrap();
    assert!(view.clips.is_empty(), "Undo takes the clip back");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
