//! Editing a clip through the panel, and keeping those edits.

use super::*;

#[test]
fn frames_reorder_and_are_added_and_removed_with_undo_and_redo() {
    let mut project = fixture();
    let frames = project.frames();
    let order = |indices: &[usize]| -> Vec<(String, f64)> {
        indices.iter().map(|index| frames[*index].clone()).collect()
    };
    let original = project.source();

    project.select_frame(1);
    project.click("animation-frame-later");
    assert_eq!(project.frames(), order(&[0, 2, 1]));
    assert_eq!(project.selected(), 2, "the selection follows the frame");
    assert!(close(project.panel().duration, 0.6));
    // It is the last frame now: the button does nothing.
    let saved = project.source();
    project.click("animation-frame-later");
    assert_eq!(project.source(), saved);

    project.click("animation-frame-earlier");
    project.click("animation-frame-earlier");
    assert_eq!(project.frames(), order(&[1, 0, 2]));
    assert_eq!(project.selected(), 0);
    let saved = project.source();
    project.click("animation-frame-earlier");
    assert_eq!(project.source(), saved);

    // The preview plays the order the clip is in now.
    assert_eq!(project.preview().frame, Some(0));
    assert_eq!(project.preview().frame_asset, project.sprites[1].0);

    project.click("animation-frame-add");
    assert_eq!(project.frames(), order(&[1, 1, 0, 2]));
    assert_eq!(project.selected(), 1, "the copy is selected");
    assert_eq!(project.text("animation-key-count"), "4 keys");

    project.click("animation-frame-remove");
    assert_eq!(project.frames(), order(&[1, 0, 2]));
    assert_eq!(project.selected(), 1);

    project.undo();
    assert_eq!(project.frames(), order(&[1, 1, 0, 2]));
    project.redo();
    assert_eq!(project.frames(), order(&[1, 0, 2]));

    project.click("animation-frame-remove");
    project.click("animation-frame-remove");
    assert_eq!(project.frames().len(), 1);
    // The importer refuses a clip with no frames, so the last one stays.
    let saved = project.source();
    project.click("animation-frame-remove");
    assert_eq!(project.source(), saved);

    for _ in 0..7 {
        project.undo();
    }
    assert_eq!(project.source(), original);

    for _ in 0..3 {
        project.redo();
    }
    assert_eq!(project.frames(), order(&[1, 0, 2]));
    assert!(project.reimport_clip(), "the edited clip still imports");
    project.finish();
}

#[test]
fn durations_repeat_and_direction_feed_the_total_and_the_preview() {
    let mut project = fixture();

    project.select_frame(1);
    project.enter("animation-key-duration", "0.5");
    assert_eq!(project.frames()[1].1, 0.5);
    assert_eq!(project.text("animation-preview-total"), "0.9s per cycle");
    assert!(close(project.panel().duration, 0.9));

    assert_eq!(project.text("animation-repeat-count"), "0");
    project.enter("animation-repeat-count", "2");
    assert_eq!(project.document()["repeat_count"].as_integer(), Some(2));
    assert_eq!(project.text("animation-preview-total"), "Total 1.8s");

    let saved = project.source();
    for refused in ["-1", "twice", "1.5"] {
        project.enter("animation-repeat-count", refused);
        assert_eq!(project.source(), saved, "{refused}");
        assert_eq!(project.text("animation-repeat-count"), "2", "{refused}");
    }

    let (forward, reverse) = {
        let store = project.app.world.resource::<UiDocumentStore>();
        let document = store.get(project.entity).unwrap();
        (
            document
                .element_handle("animation-direction-forward")
                .unwrap(),
            document
                .element_handle("animation-direction-reverse")
                .unwrap(),
        )
    };
    assert!(project.has_class(forward, "active"));
    assert!(!project.has_class(reverse, "active"));
    project.click("animation-direction-reverse");
    assert_eq!(project.document()["direction"].as_str(), Some("reverse"));
    assert!(!project.has_class(forward, "active"));
    assert!(project.has_class(reverse, "active"));
    assert_eq!(project.text("animation-preview-total"), "Total 1.8s");

    project.click("animation-direction-forward");
    project.click("animation-direction-ping_pong");
    assert_eq!(project.document()["direction"].as_str(), Some("ping_pong"));
    // Two ping-pong repeats share the frame they turn on, as the runtime counts it.
    assert_eq!(project.text("animation-preview-total"), "Total 1.5s");
    project.click("animation-direction-forward");

    // A finite clip stops on its last frame, and Play starts it over.
    project.enter("animation-repeat-count", "1");
    project.press("animation-preview-play");
    project.elapse(0.01);
    project.elapse(5.0);
    assert!(!project.preview().playing);
    assert_eq!(project.preview().frame, Some(2));
    project.elapse(0.0);
    assert!(project.shown("animation-preview-play"));
    project.press("animation-preview-play");
    assert!(project.preview().playing);
    assert_eq!(project.preview().frame, Some(0));
    project.press("animation-preview-pause");
    run_until_idle(&mut project.app);
    project.finish();
}

#[test]
fn edits_survive_saving_and_reopening_the_project() {
    let mut project = fixture();
    let authored = project.frames();
    project.select_frame(1);
    project.click("animation-frame-later");
    project.enter("animation-key-duration", "0.5");
    project.enter("animation-repeat-count", "3");
    project.click("animation-direction-reverse");
    let saved = project.source();
    project.app.shutdown().unwrap();
    project.thread.stop().unwrap();

    let (mut app, thread, entity) = open_panel(project.root.clone());
    run_until_idle(&mut app);
    project.app = app;
    project.thread = thread;
    project.entity = entity;

    assert_eq!(project.source(), saved, "reopening rewrites nothing");
    let panel = project.panel();
    assert_eq!(panel.repeat_count, "3");
    assert_eq!(panel.direction, "reverse");
    assert_eq!(panel.problems, Vec::<String>::new());
    assert_eq!(
        project.frames(),
        vec![
            authored[0].clone(),
            authored[2].clone(),
            (authored[1].0.clone(), 0.5),
        ]
    );
    assert_eq!(project.text("animation-repeat-count"), "3");
    assert_eq!(project.text("animation-preview-total"), "Total 2.7s");
    assert!(project.reimport_clip(), "the reopened clip imports");

    project.press("animation-preview-play");
    assert!(project.preview().playing);
    project.press("animation-preview-pause");
    run_until_idle(&mut project.app);
    project.finish();
}

/// A clip starts from the Assets menu, with nothing in it, and what the panel adds
/// to it is what the importer takes.
#[test]
fn a_new_sprite_clip_comes_from_the_assets_menu_and_is_built_up_in_the_panel() {
    let mut project = fixture();
    let sprites = project.sprites.clone();

    menus::open(&mut project.app, project.entity, "menu-assets");
    let create = menus::point(
        &project.app,
        project.entity,
        "menu-assets",
        Some("submenu:menu-asset-create"),
    );
    click_at(&mut project.app, create);
    let sprite_clip = menus::point(
        &project.app,
        project.entity,
        "menu-asset-create",
        Some("asset:sprite-clip"),
    );
    click_at(&mut project.app, sprite_clip);
    // Messages are served in order: once this answers, the creation ran.
    project.thread.handle().with_session(|_| ()).unwrap();
    run_until_idle(&mut project.app);

    let snapshot = project.thread.handle().read().snapshot;
    let created = snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
        .unwrap();
    assert_eq!(created.path, "assets/animations/SpriteClip.acaciadata");
    project.clip = created.id.clone();
    assert_eq!(project.panel().asset_id, project.clip);
    assert_eq!(project.panel().problems, ["The clip has no frames"]);
    assert_eq!(project.text("animation-key-count"), "0 keys");
    assert!(!project.reimport_clip(), "the importer wants a frame");

    project.click("animation-frame-add");
    assert_eq!(project.text("animation-key-count"), "1 keys");
    assert_eq!(project.panel().problems, ["Frame 0 has no sprite"]);

    project.click("animation-frame-sprite");
    assert!(pickers::is_open(&project.app, project.entity));
    pickers::filter(&mut project.app, project.entity, "hero1");
    pickers::choose(
        &mut project.app,
        project.entity,
        &format!("value\n{}", sprites[1].0),
    );
    assert_eq!(project.panel().problems, Vec::<String>::new());
    assert_eq!(project.preview().frame_asset, sprites[1].0);

    project.undo();
    assert_eq!(project.panel().problems, ["Frame 0 has no sprite"]);
    project.redo();
    assert_eq!(project.panel().problems, Vec::<String>::new());
    assert!(project.reimport_clip(), "it has what the importer wants");
    project.finish();
}

/// The file watcher reimports what an edit wrote, and the edit stays undoable.
/// Reimporting by hand clears the undo history, as every manual import does.
#[test]
fn an_edit_can_be_undone_after_the_watcher_reimports_it_but_not_after_a_manual_reimport() {
    let mut project = fixture();
    let original = project.source();
    project.select_frame(1);
    project.click("animation-frame-later");
    let edited = project.source();
    assert_ne!(edited, original);

    project.watcher_reimport_clip();
    project.undo();
    assert_eq!(project.source(), original);
    project.watcher_reimport_clip();
    project.redo();
    assert_eq!(project.source(), edited);

    // A manual reimport clears the history, so undo has nothing to replay.
    assert!(project.reimport_clip());
    let undone = project
        .thread
        .handle()
        .command(|session| session.undo())
        .unwrap();
    assert_eq!(
        (undone.status, undone.message.as_str()),
        (
            acacia_editor::session::EditorCommandStatus::NoOp,
            "Nothing to undo."
        )
    );
    run_until_idle(&mut project.app);
    assert_eq!(project.source(), edited);
    project.finish();
}

#[test]
fn the_sprite_picker_assigns_a_frame_a_sprite_the_importer_accepts() {
    let mut project = fixture();
    let sprites = project.sprites.clone();
    let authored = project.frames();
    project.select_frame(0);
    assert_eq!(
        project
            .thread
            .handle()
            .read()
            .snapshot
            .animation_selection
            .selected
            .as_ref()
            .unwrap()
            .sprite_asset,
        sprites[0].0
    );

    project.click("animation-frame-sprite");
    assert!(pickers::is_open(&project.app, project.entity));
    pickers::filter(&mut project.app, project.entity, "hero2");
    pickers::choose(
        &mut project.app,
        project.entity,
        &format!("value\n{}", sprites[2].0),
    );
    assert!(!pickers::is_open(&project.app, project.entity));
    assert_eq!(project.frames()[0].0, sprites[2].0);
    assert_eq!(project.panel().problems, Vec::<String>::new());
    assert_eq!(project.preview().frame_asset, sprites[2].0);

    project.undo();
    assert_eq!(project.frames()[0], authored[0]);
    project.redo();
    assert_eq!(project.frames()[0].0, sprites[2].0);
    assert!(
        project.reimport_clip(),
        "the importer resolves what was picked"
    );

    // None is no sprite, which a frame cannot have.
    let saved = project.source();
    project.click("animation-frame-sprite");
    pickers::choose(&mut project.app, project.entity, "value\n");
    assert_eq!(project.source(), saved);
    project.finish();
}
