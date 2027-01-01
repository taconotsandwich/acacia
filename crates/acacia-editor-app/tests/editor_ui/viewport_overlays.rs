//! A C# overlay's panel in the world viewport: its `CreatePanelContent`
//! document drawn inside the panel, shown while its `Visible` holds and the
//! user keeps it displayed, and taking the pointer only inside its box.

use super::*;
use acacia_editor::{
    session::EditorSession,
    state::{BuiltinTool, EditorState, ToolId},
};
use acacia_editor_host::managed_editor::{
    fixture::{build_fixture_assembly, managed_editor_dir},
    presentation::EditorDeclarationSnapshot,
};
use acacia_editor_ui::authoring::EditorAuthoring;
use acacia_ui_paint::{BatchKind, UIDrawList, UIOverlayDrawList};
use acacia_window::{WindowMenuEntry, WindowMenus};
use {acacia_ui_api::UIElementRect, acacia_ui_mount::UISelectionKey};

const STATS: &str = "fixture.stats";
const STATS_DOCUMENT: &str = "assets/editor/Stats.html";

/// The project's editor plugin: its overlay shows while a node is selected,
/// and its panel content loads the stats document and answers its Apply
/// button.
const STATS_OVERLAY: &str = include_str!("viewport_overlays/stats_overlay.cs");

/// The stats document, in the project's Editor folder: one magenta fill over
/// the whole panel content, with a button and a status label on it.
const STATS_MARKUP: &str = include_str!("viewport_overlays/Stats.html");

/// The magenta of `#stats-fill`, in the linear form paint hands the GPU.
const FILL: [f32; 4] = [1.0, 0.0, 1.0, 1.0];

/// An editor on a project whose C# editor plugin declares the stats overlay,
/// or that runs the fixture package editor's overlays, with the plugin's
/// extensions loaded, a world open and nothing selected.
fn stats_editor(linked: bool) -> ([tempfile::TempDir; 2], App, SessionThread, acacia_core::Entity) {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("stats.acaprj"),
        "[project]\nversion = \"0.1.0\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [\"acacia-ui\"]\n",
    )
    .unwrap();
    std::fs::create_dir_all(project.path().join("assets/editor")).unwrap();
    std::fs::write(project.path().join(STATS_DOCUMENT), STATS_MARKUP).unwrap();
    let worker = std::path::PathBuf::from(
        std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
            .expect("the editor UI recipe supplies the fixture worker"),
    );
    let imports = acacia_import::ProjectImportService::open_with_worker(
        project.path(),
        acacia_asset::RuntimeRole::Client,
        &acacia_asset::ImportTarget::editor(),
        &worker,
    )
    .unwrap();
    imports.import_all().unwrap();
    imports.shutdown().unwrap();
    let build = tempfile::tempdir().unwrap();
    let mut editor = EditorState::default();
    editor.set_project("Stats", project.path().display().to_string(), "Loaded");
    let session = EditorSession::from_state(editor);
    let (mut app, thread, entity) = if linked {
        std::fs::write(project.path().join("fixture-parts"), "overlays").unwrap();
        let (app, thread, entity) = linked_service_fixture_with(session);
        install_fixture_editor(&thread, project.path());
        (app, thread, entity)
    } else {
        let assembly = build_fixture_assembly(
            &managed_editor_dir(),
            build.path(),
            &[("StatsOverlay.cs", STATS_OVERLAY)],
        );
        let (app, thread, entity) = service_fixture_with(session);
        thread
            .handle()
            .with_services(move |services| {
                services
                    .reload_extensions(Some(&assembly))
                    .map(|_| ())
                    .map_err(|error| error.to_string())
            })
            .unwrap()
            .unwrap();
        (app, thread, entity)
    };
    assert!(
        thread
            .handle()
            .command(|session| session.new_world(None))
            .unwrap()
            .is_success()
    );
    thread
        .handle()
        .with_services(|services| services.sync_viewport_overlays())
        .unwrap();
    carry_declarations(&mut app, &thread);
    ([project, build], app, thread, entity)
}

/// Hand the shell the session's declarations, as the app does with each
/// session frame; this driver has no app.
fn carry_declarations(app: &mut App, thread: &SessionThread) {
    let declarations = thread
        .handle()
        .with_services(|services| EditorDeclarationSnapshot::from_services(services))
        .unwrap();
    app.world.resource_mut::<EditorAuthoring>().declarations = declarations;
    run_until_idle(app);
}

/// Change the session, then carry what the editor re-evaluated to the shell.
fn change(
    app: &mut App,
    thread: &SessionThread,
    job: impl FnOnce(&mut EditorSession) -> acacia_editor::session::EditorCommandResult + Send + 'static,
) {
    assert!(thread.handle().command(job).unwrap().is_success());
    carry_declarations(app, thread);
}

/// Whether the shell shows the overlay's panel, and where its content box is.
fn panel(app: &App, entity: acacia_core::Entity) -> (bool, UIElementRect) {
    panel_for(app, entity, STATS)
}

fn panel_for(app: &App, entity: acacia_core::Entity, overlay: &str) -> (bool, UIElementRect) {
    let store = app.world.resource::<UIDocumentStore>();
    let shell = store.get(entity).unwrap();
    let view = shell.element_handle(&app.world, "viewport-overlays").unwrap();
    let key = UISelectionKey::Text(overlay.into());
    let item = shell
        .collection_item_handle(&app.world, view, &key, "viewport-overlay")
        .expect("the overlay has a panel in the viewport");
    let content = shell
        .collection_item_handle(&app.world, view, &key, "viewport-overlay-content")
        .unwrap();
    (
        !acacia_ui_mount::presentation_hidden(&app.world, shell, item).unwrap(),
        acacia_ui_mount::presentation_element_rect(&app.world, shell, content).unwrap(),
    )
}

/// The canvas presenting the stats document and the centre of `element` in
/// it.
fn content_point(app: &App, element: &str) -> (acacia_core::Entity, [f32; 2]) {
    let (canvas, rect) = content_rect(app, "stats-apply", element);
    (
        canvas,
        [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0],
    )
}

fn content_rect(app: &App, root: &str, element: &str) -> (acacia_core::Entity, UIElementRect) {
    let store = app.world.resource::<UIDocumentStore>();
    let (canvas, document) = store
        .iter()
        .find(|(_, document)| document.element_handle(&app.world, root).is_some())
        .unwrap_or_else(|| panic!("no canvas presents {root}"));
    let rect = acacia_ui_mount::presentation_element_rect(
        &app.world,
        document,
        document.element_handle(&app.world, element).unwrap(),
    )
    .unwrap();
    (*canvas, rect)
}

fn status(app: &App, canvas: acacia_core::Entity) -> String {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(canvas).unwrap();
    acacia_ui_mount::presentation_text(
        &app.world,
        document,
        document.element_handle(&app.world, "stats-status").unwrap(),
    )
    .unwrap()
}

fn active_tool(thread: &SessionThread) -> ToolId {
    thread.handle().read().snapshot.active_tool.clone()
}

/// Whether Window > Overlays checks the stats overlay.
fn checked_in_menu(app: &App) -> Option<bool> {
    let menus = app.world.resource::<WindowMenus>();
    let window = menus
        .get(PRIMARY_WINDOW_ID)
        .iter()
        .find(|menu| menu.id == "menu-window")?;
    window.entries.iter().find_map(|entry| match entry {
        WindowMenuEntry::Menu(overlays) if overlays.id == "menu-overlays" => {
            overlays.entries.iter().find_map(|entry| match entry {
                WindowMenuEntry::Item(item) if item.id == format!("overlay:{STATS}") => item.checked,
                _ => None,
            })
        }
        _ => None,
    })
}

/// The overlay's `Visible` reads the selection again when it changes, and
/// its panel shows in the world viewport only while it holds. Inside the
/// panel the content takes the press; beside it the viewport does. Hiding it
/// from Window > Overlays keeps it hidden whatever `Visible` reads.
#[test]
fn declared_overlay_shows_in_the_viewport_and_hides_when_not_visible() {
    overlay_behavior(false);
}

#[test]
fn linked_overlay_shows_in_the_viewport_and_handles_actions() {
    overlay_behavior(true);
}

fn overlay_behavior(linked: bool) {
    let _turn = managed_session_turn();
    let (_dirs, mut app, thread, entity) = stats_editor(linked);
    let overlays = app.world.resource::<EditorAuthoring>().declarations.overlays.clone();
    let stats = overlays
        .iter()
        .find(|overlay| overlay.id == STATS)
        .unwrap_or_else(|| panic!("no Stats overlay in {overlays:?}"));
    assert_eq!(stats.id, STATS);
    assert_eq!(stats.document.as_deref(), Some(STATS_DOCUMENT));
    assert!(stats.displayed, "DefaultDisplay shows it on first open");
    assert!(!stats.visible, "nothing is selected yet");
    let (shown, _) = panel(&app, entity);
    assert!(!shown, "the panel hides while Visible reads false");
    assert_eq!(checked_in_menu(&app), Some(true));

    change(&mut app, &thread, |session| session.create_node());
    let (shown, content) = panel(&app, entity);
    assert!(shown, "selecting a node shows the panel");
    let (canvas, apply) = content_point(&app, "stats-apply");
    assert!(
        apply[0] > content.x
            && apply[1] > content.y
            && apply[0] < content.x + content.width.get()
            && apply[1] < content.y + content.height.get(),
        "the panel content lies in its box: {apply:?} in {content:?}"
    );
    let world = {
        let store = app.world.resource::<UIDocumentStore>();
        let shell = store.get(entity).unwrap();
        acacia_ui_mount::presentation_element_rect(
            &app.world,
            shell,
            shell.element_handle(&app.world, "world-input").unwrap(),
        )
        .unwrap()
    };
    assert!(
        content.x >= world.x
            && content.y >= world.y
            && content.x + content.width.get() <= world.x + world.width.get()
            && content.y + content.height.get() <= world.y + world.height.get(),
        "the panel sits in the world viewport: {content:?} in {world:?}"
    );

    window_focus(&mut app, true);
    click_at(&mut app, apply);
    assert_eq!(status(&app, canvas), "applied");
    viewport::keys(&mut app, &[("KeyE", true), ("KeyE", false)]);
    assert_eq!(
        active_tool(&thread),
        ToolId::from(BuiltinTool::Select),
        "a press inside the panel never reaches the viewport"
    );
    let below = [
        content.x + content.width.get() / 2.0,
        content.y + content.height.get() + 24.0,
    ];
    click_at(&mut app, below);
    viewport::keys(&mut app, &[("KeyE", true), ("KeyE", false)]);
    assert_eq!(
        active_tool(&thread),
        ToolId::from(BuiltinTool::Rotate),
        "a press beside the panel falls through to the viewport"
    );

    change(&mut app, &thread, |session| session.clear_selection());
    assert!(!panel(&app, entity).0, "clearing the selection hides it");
    change(&mut app, &thread, |session| session.create_node());
    assert!(panel(&app, entity).0);
    assert_eq!(
        status(&app, canvas),
        "applied",
        "a hidden panel keeps its retained document"
    );

    assert!(
        app.world
            .resource_mut::<WindowMenus>()
            .activate(PRIMARY_WINDOW_ID, &format!("overlay:{STATS}"), false)
    );
    run_until_idle(&mut app);
    carry_declarations(&mut app, &thread);
    assert!(!panel(&app, entity).0, "Window > Overlays hides it");
    if linked {
        assert_eq!(
            thread
                .handle()
                .read()
                .snapshot
                .console_entries
                .iter()
                .filter(|entry| entry.message.contains("fixture overlay GUI failed"))
                .count(),
            1,
            "a failed overlay is reported once while successful panels remain live"
        );
    }
    assert_eq!(checked_in_menu(&app), Some(false));
    change(&mut app, &thread, |session| session.create_node());
    assert!(
        !panel(&app, entity).0,
        "a hidden overlay stays hidden while Visible holds"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// One solid fill of `color` the frame drew: its batch, the flat transform
/// (as `[a, b, c, d, tx, ty]`) and clip of that batch, and the rect in the
/// batch's space.
#[derive(Debug)]
struct Fill {
    batch: usize,
    transform: Option<[f32; 6]>,
    clip: Option<[f32; 4]>,
    rect: [f32; 4],
}

fn fills(app: &App, color: [f32; 4]) -> Vec<Fill> {
    let list = app.world.resource::<UIDrawList>();
    let list: &UIDrawList = &list;
    list.batches
        .iter()
        .enumerate()
        .filter(|(_, batch)| batch.kind == BatchKind::Rect)
        .flat_map(|(index, batch)| {
            let start = batch.instance_start as usize;
            let end = start + batch.instance_count as usize;
            list.rect_instances[start..end]
                .iter()
                .filter(move |rect| rect.color == color && rect.border_widths == [0.0; 4])
                .map(move |rect| Fill {
                    batch: index,
                    transform: batch.transform.map(|matrix| {
                        acacia_ui_style::Transform::from_matrix(matrix)
                            .to_matrix()
                            .to_glam()
                            .expect("the overlay content is drawn flat")
                    }),
                    clip: list.clips.rect(batch.clip),
                    rect: [rect.position[0], rect.position[1], rect.size[0], rect.size[1]],
                })
        })
        .collect()
}

fn near(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01)
}

/// The panel content is drawn by the shell, in the shell's own batches at
/// the panel's content box and clipped to it, so it is over the world image
/// the viewport draws before it and under every popup drawn after it. A
/// hidden panel draws nothing.
#[test]
fn overlay_panel_content_draws_inside_its_box() {
    overlay_paint(false);
}

#[test]
fn linked_overlay_panel_content_draws_inside_its_box() {
    overlay_paint(true);
}

fn overlay_paint(linked: bool) {
    let _turn = managed_session_turn();
    let (_dirs, mut app, thread, entity) = stats_editor(linked);
    assert!(fills(&app, FILL).is_empty(), "a hidden panel draws none of its content");
    change(&mut app, &thread, |session| session.create_node());
    let (shown, content) = panel(&app, entity);
    assert!(shown);
    let drawn = fills(&app, FILL);
    assert_eq!(drawn.len(), 1, "the content is drawn once: {drawn:?}");
    let fill = &drawn[0];
    let shell = {
        let list = app.world.resource::<UIOverlayDrawList>();
        let entry = list
            .entries
            .iter()
            .find(|entry| entry.entity == entity)
            .expect("the shell draws an entry");
        entry.batch_start..entry.batch_start + entry.batch_count
    };
    assert!(
        shell.contains(&fill.batch),
        "the shell draws the content among its own batches"
    );
    let (width, height) = (content.width.get(), content.height.get());
    assert!(
        near(&fill.rect, &[0.0, 0.0, width, height]),
        "the content fills its own canvas, the size of the box: {fill:?} for {content:?}"
    );
    assert!(
        near(
            &fill.transform.expect("the content is placed"),
            &[1.0, 0.0, 0.0, 1.0, content.x, content.y]
        ),
        "the content is drawn at the panel's content box: {fill:?} for {content:?}"
    );
    assert!(
        near(
            &fill.clip.expect("the content is clipped"),
            &[content.x, content.y, width, height]
        ),
        "the content is clipped to the box: {fill:?} for {content:?}"
    );

    change(&mut app, &thread, |session| session.clear_selection());
    assert!(
        fills(&app, FILL).is_empty(),
        "hiding the panel stops drawing its content"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
