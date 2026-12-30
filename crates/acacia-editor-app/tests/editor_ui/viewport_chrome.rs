//! Slint's World View and Game View chrome: the floating tool pill, the
//! Game View toolbar and the stage that letterboxes the game frame.

use super::*;
use acacia_editor::{session::EditorSession, state::EditorState};
use acacia_editor_ui::surfaces::EditorSurfaces;
use acacia_ui_api::UIElementRect;

#[path = "viewport_tools.rs"]
mod declared_tools;
#[path = "game_sizes.rs"]
mod game_sizes;

fn manifest(root: &std::path::Path, packages: &[&str]) {
    let packages = packages
        .iter()
        .map(|package| format!("\"{package}\""))
        .collect::<Vec<_>>()
        .join(", ");
    std::fs::write(
        root.join("chrome.acaprj"),
        format!(
            "[project]\nversion = \"0.1.0\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [{packages}]\n"
        ),
    )
    .unwrap();
}

/// A project with one world, `packages` and a 640 x 360 player window, its
/// World View in front.
fn project(packages: &[&str]) -> (tempfile::TempDir, App, SessionThread, acacia_core::Entity) {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    manifest(temp.path(), packages);
    let player = temp.path().join("settings/player");
    std::fs::create_dir_all(&player).unwrap();
    std::fs::write(
        player.join("player.acaciadata"),
        "default_width = 640\ndefault_height = 360\n",
    )
    .unwrap();
    let mut editor = EditorState::default();
    editor.set_project("Chrome", temp.path().display().to_string(), "Loaded");
    editor.new_world("assets/worlds/main.acacia");
    let (mut app, thread, entity) = service_fixture_with(EditorSession::from_state(editor));
    run_until_idle(&mut app);
    (temp, app, thread, entity)
}

fn rect(app: &App, entity: acacia_core::Entity, id: &str) -> UIElementRect {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    acacia_ui_mount::presentation_element_rect(&app.world, document, document.element_handle(&app.world, id).unwrap())
        .unwrap()
}

/// Where `id` sits in `outer`, and its size.
fn place(app: &App, entity: acacia_core::Entity, id: &str, outer: UIElementRect) -> [f32; 4] {
    let rect = rect(app, entity, id);
    [rect.x - outer.x, rect.y - outer.y, rect.width.get(), rect.height.get()]
}

/// Whether `id` shows, takes presses, and shows the active chip.
fn state(app: &App, entity: acacia_core::Entity, id: &str) -> (bool, bool, bool) {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let handle = document.element_handle(&app.world, id).unwrap();
    let active = document
        .classes_at(&app.world, document.resolve(&app.world, handle).unwrap())
        .iter()
        .any(|class| class == "active");
    (
        !acacia_ui_mount::presentation_hidden(&app.world, document, handle).unwrap(),
        acacia_ui_mount::presentation_enabled(&app.world, document, handle).unwrap(),
        active,
    )
}

fn text(app: &App, entity: acacia_core::Entity, id: &str) -> String {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    acacia_ui_mount::presentation_text(&app.world, document, document.element_handle(&app.world, id).unwrap()).unwrap()
}

fn press(app: &mut App, entity: acacia_core::Entity, id: &str) {
    let point = menus::point(app, entity, id, None);
    click_at(app, point);
}

fn host_view(thread: &SessionThread) -> i32 {
    thread
        .handle()
        .with_services(|services| services.render().viewport_view_state().0.index())
        .unwrap()
}

fn profile_index(thread: &SessionThread) -> i32 {
    thread.handle().read().snapshot.presentation.game_view.profile_index
}

fn popup_open(app: &App, entity: acacia_core::Entity) -> bool {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let views = acacia_ui_mount::UIWorldViews::new(&app.world);
    views.tree(document).is_open_popup(
        document
            .resolve(
                &app.world,
                document.element_handle(&app.world, "game-profile-popup").unwrap(),
            )
            .unwrap(),
    )
}

/// Picks the Game View size `index` from the profile combo's list, as
/// Slint's combo list is clicked: it opens under the field, as wide as the
/// field and at least 120 pixels, with a 24 pixel row for the free size and
/// one for the player's, and closes on the choice.
pub(super) fn choose_profile(app: &mut App, entity: acacia_core::Entity, index: &str) {
    press(app, entity, "game-profile");
    assert!(popup_open(app, entity));
    let field = rect(app, entity, "game-profile");
    let popup = rect(app, entity, "game-profile-popup");
    assert_eq!(popup.x, field.x);
    assert_eq!(popup.y, field.y + field.height.get() + 4.0);
    assert_eq!(popup.width.get(), field.width.get().max(120.0));
    assert_eq!(popup.height.get(), 260.0);
    let option = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        document
            .collection_item_handle(
                &app.world,
                document.element_handle(&app.world, "game-profile-options").unwrap(),
                &acacia_ui_mount::UISelectionKey::Text(index.into()),
                "game-profile-option",
            )
            .unwrap()
    };
    let point = hierarchy::center(app, entity, option);
    click_at(app, point);
    assert!(!popup_open(app, entity));
}

fn hint(app: &mut App, entity: acacia_core::Entity, id: &str) -> Option<String> {
    let element = activity::source(app, entity, id).node;
    tooltips::hint(app, entity, element)
}

#[test]
fn world_tools_float_in_a_pill_over_the_world_view() {
    let (_temp, mut app, thread, entity) = project(&["acacia-rendering", "acacia-rendering2d", "acacia-rendering3d"]);
    let panel = rect(&app, entity, "world-panel");
    let view = rect(&app, entity, "world-input");
    assert_eq!(
        (view.x, view.y),
        (panel.x, panel.y),
        "no title or toolbar row sits over the view"
    );
    assert_eq!(place(&app, entity, "viewport-tools", view), [8.0, 8.0, 217.0, 24.0]);
    let pill = rect(&app, entity, "viewport-tools");
    for (id, x) in [
        ("viewport-tool-select", 2.0),
        ("viewport-tool-move", 23.0),
        ("viewport-tool-rotate", 44.0),
        ("viewport-tool-scale", 65.0),
        ("viewport-tool-universal", 86.0),
        ("viewport-tool-rect", 107.0),
        ("viewport-view-3d", 130.0),
        ("viewport-view-2d", 151.0),
        ("viewport-camera-effects", 172.0),
        ("viewport-frame", 195.0),
    ] {
        assert_eq!(place(&app, entity, id, pill), [x, 2.0, 20.0, 20.0], "{id}");
    }
    assert!(!state(&app, entity, "viewport-navigation").0);
    for (id, words) in [
        ("viewport-tool-select", "Select tool"),
        ("viewport-tool-move", "Move tool"),
        ("viewport-tool-rotate", "Rotate tool"),
        ("viewport-tool-scale", "Scale tool"),
        ("viewport-tool-universal", "Universal tool"),
        ("viewport-tool-rect", "Rect tool"),
        ("viewport-view-3d", "3D view"),
        ("viewport-view-2d", "2D view"),
        ("viewport-camera-effects", "Follow Game camera effects"),
        ("viewport-frame", "Frame selected node"),
    ] {
        assert_eq!(hint(&mut app, entity, id).as_deref(), Some(words), "{id}");
    }
    press(&mut app, entity, "viewport-tool-universal");
    assert_eq!(state(&app, entity, "viewport-tool-universal"), (true, true, true));
    assert_eq!(thread.handle().read().snapshot.active_tool.as_str(), "universal");
    press(&mut app, entity, "viewport-tool-rect");
    assert_eq!(state(&app, entity, "viewport-tool-rect"), (true, true, true));
    assert!(!state(&app, entity, "viewport-tool-universal").2);
    assert_eq!(thread.handle().read().snapshot.active_tool.as_str(), "rect");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_project_without_rendering_has_no_view_chips() {
    let (_temp, mut app, thread, entity) = project(&[]);
    let view = rect(&app, entity, "world-input");
    assert_eq!(place(&app, entity, "viewport-tools", view), [8.0, 8.0, 152.0, 24.0]);
    let pill = rect(&app, entity, "viewport-tools");
    assert_eq!(place(&app, entity, "viewport-frame", pill), [130.0, 2.0, 20.0, 20.0]);
    assert!(!state(&app, entity, "viewport-view-3d").0);
    assert!(!state(&app, entity, "viewport-view-2d").0);
    assert_eq!(
        state(&app, entity, "viewport-frame"),
        (true, false, false),
        "nothing is selected to frame"
    );
    assert!(
        thread
            .handle()
            .command(|session| session.create_node())
            .unwrap()
            .is_success()
    );
    run_until_idle(&mut app);
    assert_eq!(state(&app, entity, "viewport-frame"), (true, true, false));
    press(&mut app, entity, "viewport-tool-move");
    assert_eq!(state(&app, entity, "viewport-tool-move"), (true, true, true));
    assert!(!state(&app, entity, "viewport-tool-select").2);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// The view chips show the view the host reports, not the one pressed, so a
/// view the host refuses leaves them as they were.
#[test]
fn view_chips_follow_the_host_view_even_when_it_refuses_one() {
    let (temp, mut app, thread, entity) = project(&["acacia-rendering", "acacia-rendering2d", "acacia-rendering3d"]);
    assert_eq!(host_view(&thread), 0);
    assert!(state(&app, entity, "viewport-view-3d").2);
    assert!(!state(&app, entity, "viewport-view-2d").2);

    press(&mut app, entity, "viewport-view-2d");
    assert_eq!(host_view(&thread), 1);
    assert!(state(&app, entity, "viewport-view-3d").2, "the chip waits for the host");
    app.world.resource_mut::<EditorSurfaces>().viewport_view = (1, false);
    run_until_idle(&mut app);
    assert!(state(&app, entity, "viewport-view-2d").2);
    assert!(!state(&app, entity, "viewport-view-3d").2);

    // The project loses acacia-rendering between the press and the click,
    // while the chip still shows.
    let point = menus::point(&app, entity, "viewport-view-3d", None);
    pointer_frame(&mut app, point, true);
    manifest(temp.path(), &[]);
    pointer_frame(&mut app, point, false);
    run_until_idle(&mut app);
    assert_eq!(host_view(&thread), 1, "the host refuses the view");
    assert!(state(&app, entity, "viewport-view-2d").2);
    assert!(!state(&app, entity, "viewport-view-3d").2);
    let store = app.world.resource::<UIDocumentStore>();
    let toasts = acacia_ui_mount::presentation_collection(
        store.get(entity).unwrap(),
        acacia_ui_api::UICollectionId::from_name("notifications"),
    )
    .unwrap_or_default();
    assert!(!toasts.is_empty(), "the refusal is told");
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn game_view_toolbar_follows_slint() {
    let (_temp, mut app, thread, entity) = project(&[]);
    activity::show(&mut app, "game-view");
    let panel = rect(&app, entity, "game-panel");
    assert_eq!(place(&app, entity, "game-profile", panel), [8.0, 2.0, 168.0, 22.0]);
    assert_eq!(
        place(&app, entity, "game-scale-integer", panel),
        [230.0, 2.0, 32.0, 22.0]
    );
    assert_eq!(place(&app, entity, "game-stats", panel), [365.0, 2.0, 28.0, 22.0]);
    let stage = place(&app, entity, "game-stage", panel);
    assert_eq!(stage[1], 26.0, "the stage starts under the toolbar");
    assert_eq!(
        text(&app, entity, "game-camera-status"),
        "Edit preview waiting for a frame"
    );
    assert_eq!(
        text(&app, entity, "game-empty"),
        "No game frame yet. Enter Play or build runtime assets."
    );
    assert!(state(&app, entity, "game-empty").0);
    assert!(!state(&app, entity, "game-stats-overlay").0);
    assert_eq!(
        hint(&mut app, entity, "game-profile").as_deref(),
        Some("Choose Game View preview profile")
    );
    assert_eq!(
        hint(&mut app, entity, "game-scale-integer").as_deref(),
        Some("Lock Game View to whole-number physical pixel multiples")
    );
    assert_eq!(
        hint(&mut app, entity, "game-stats").as_deref(),
        Some("Show camera stats")
    );

    let status = "Camera2D | pos (0.00, 0.00) | priority 0 | zoom 1.00";
    app.world.resource_mut::<EditorSurfaces>().camera_status = status.into();
    run_until_idle(&mut app);
    assert_eq!(text(&app, entity, "game-camera-status"), status);
    assert!(
        !state(&app, entity, "game-empty").0,
        "a camera that reports hides the empty state"
    );

    press(&mut app, entity, "game-stats");
    assert!(state(&app, entity, "game-stats-overlay").0);
    let frame = rect(&app, entity, "game-input");
    let stats = rect(&app, entity, "game-stats-overlay");
    assert_eq!(stats.x, frame.x + 8.0);
    assert_eq!(stats.y + stats.height.get(), frame.y + frame.height.get() - 8.0);
    // The stats bar is a borderless floating bar of the editor's 28px bar
    // height, 8px in from the frame's sides and at most 460px wide.
    assert_eq!(
        (stats.width.get(), stats.height.get()),
        ((frame.width.get() - 16.0).min(460.0), 28.0)
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// The largest box at the player's 16:9 that fits `stage`, in whole pixels.
fn letterboxed(stage: UIElementRect) -> [f32; 2] {
    let (width, height) = (stage.width.get(), stage.height.get());
    let fitted = if width > height * 16.0 / 9.0 {
        [height * 16.0 / 9.0, height]
    } else {
        [width, width * 9.0 / 16.0]
    };
    fitted.map(f32::round)
}

/// Gives the Game View's dock leaf `height`, as dragging a splitter does.
fn resize_game_view(app: &mut App, height: f32) {
    let mut dock = app.world.resource_mut::<acacia_editor_ui::dock::EditorDock>();
    let leaf = dock
        .frames
        .get_mut(&0)
        .unwrap()
        .leaves
        .iter_mut()
        .find(|leaf| leaf.selected_panel == "game-view")
        .unwrap();
    leaf.h = height;
}

/// The stage letterboxes the frame at the player's aspect, centred, with
/// the transport pill at the stage's top right. The frame keeps to whole
/// pixels as the stage resizes, so the image the host renders at its size
/// covers it row for row and its border never shows round a frame.
#[test]
fn the_game_stage_letterboxes_the_frame_at_the_players_aspect() {
    let (_temp, mut app, thread, entity) = project(&[]);
    activity::show(&mut app, "game-view");
    choose_profile(&mut app, entity, "1");
    assert_eq!(profile_index(&thread), 1);
    assert_eq!(text(&app, entity, "game-profile-value"), "Player (640 x 360)");
    for height in [None, Some(400.0), Some(401.0), Some(402.0), Some(601.0), Some(602.0)] {
        if let Some(height) = height {
            resize_game_view(&mut app, height);
            run_until_idle(&mut app);
        }
        let stage = rect(&app, entity, "game-stage");
        let frame = rect(&app, entity, "game-input");
        let (width, height) = (frame.width.get(), frame.height.get());
        assert_eq!(
            [width, height],
            letterboxed(stage),
            "stage {}x{}",
            stage.width.get(),
            stage.height.get()
        );
        let left = frame.x - stage.x;
        let top = frame.y - stage.y;
        // An odd margin leaves the half pixel on one side.
        assert!(
            (stage.width.get() - width - 2.0 * left).abs() <= 1.0
                && (stage.height.get() - height - 2.0 * top).abs() <= 1.0,
            "centred: {width}x{height} at {left},{top} in {}x{}",
            stage.width.get(),
            stage.height.get()
        );
        let pill = rect(&app, entity, "game-transport");
        assert_eq!(pill.x + pill.width.get(), stage.x + stage.width.get() - 8.0);
        assert_eq!(pill.y, stage.y + 8.0);
    }

    choose_profile(&mut app, entity, "0");
    assert_eq!(profile_index(&thread), 0);
    assert_eq!(text(&app, entity, "game-profile-value"), "Free");
    let stage = rect(&app, entity, "game-stage");
    let frame = rect(&app, entity, "game-input");
    assert_eq!(
        (frame.x, frame.y, frame.width.get(), frame.height.get()),
        (stage.x, stage.y, stage.width.get(), stage.height.get())
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn camera_effects_chip_follows_the_host_and_project_capability() {
    let (temp, mut app, thread, entity) = project(&["acacia-rendering", "acacia-rendering3d"]);
    let id = "viewport-camera-effects";
    let follows = || {
        thread
            .handle()
            .with_services(|services| services.render().follows_game_camera_effects())
            .unwrap()
    };
    assert_eq!(state(&app, entity, id), (true, true, false));
    assert!(!follows());
    press(&mut app, entity, id);
    assert!(follows(), "the authored action reaches viewport state");
    assert!(!state(&app, entity, id).2, "the chip waits for the host frame");
    app.world
        .resource_mut::<EditorSurfaces>()
        .viewport_follows_game_camera_effects = follows();
    run_until_idle(&mut app);
    assert!(state(&app, entity, id).2);

    let point = menus::point(&app, entity, id, None);
    pointer_frame(&mut app, point, true);
    manifest(temp.path(), &[]);
    pointer_frame(&mut app, point, false);
    assert!(!follows(), "a missing 3D package leaves effects off");
    app.world
        .resource_mut::<EditorSurfaces>()
        .viewport_follows_game_camera_effects = follows();
    run_until_idle(&mut app);
    assert!(!state(&app, entity, id).0);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn pixel_snap_chip_shows_only_in_2d_view_and_toggles_presentation() {
    let (_temp, mut app, thread, entity) = project(&["acacia-rendering", "acacia-rendering2d", "acacia-rendering3d"]);
    let id = "viewport-pixel-snap";
    assert!(!state(&app, entity, id).0, "pixel snap is hidden in 3D view");
    assert!(!thread.handle().read().snapshot.presentation.pixel_snap_2d);

    app.world.resource_mut::<EditorSurfaces>().viewport_view = (1, false);
    run_until_idle(&mut app);
    assert_eq!(state(&app, entity, id), (true, true, false));
    assert_eq!(
        hint(&mut app, entity, id).as_deref(),
        Some("Snap 2D gizmos to pixel grid (1/PPU)")
    );

    press(&mut app, entity, id);
    assert!(thread.handle().read().snapshot.presentation.pixel_snap_2d);
    assert_eq!(state(&app, entity, id), (true, true, true));

    press(&mut app, entity, id);
    assert!(!thread.handle().read().snapshot.presentation.pixel_snap_2d);
    assert_eq!(state(&app, entity, id), (true, true, false));

    app.shutdown().unwrap();
    thread.stop().unwrap();
}
