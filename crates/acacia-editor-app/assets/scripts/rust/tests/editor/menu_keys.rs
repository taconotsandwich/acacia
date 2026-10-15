use super::*;
use acacia_editor_ui::platform::{EditorPlatform, PlatformRequest};

pub(super) fn is_open(app: &App, entity: acacia_core::Entity, popup: &str) -> bool {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    document.view().is_open_popup(
        document
            .resolve(document.element_handle(popup).unwrap())
            .unwrap(),
    )
}

pub(super) fn hover(app: &mut App, point: [f32; 2]) {
    pointer_frame(app, point, false);
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .begin_frame();
    settle(app);
}

pub(super) fn key(app: &mut App, name: &str) {
    viewport::keys(app, &[(name, true), (name, false)]);
}

/// Let `seconds` of script time pass, as a host does between frames.
pub(super) fn wait(app: &mut App, seconds: f64) {
    app.world
        .resource_mut::<acacia_scripting_core::time::TimeResource>()
        .elapsed += seconds;
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .begin_frame();
    settle(app);
}

pub(super) fn current(app: &App, entity: acacia_core::Entity, group: &str, key: &str) -> bool {
    menu_items::row_text(app, entity, group, key, "class") == "current"
}

pub(super) fn quit_requested(app: &App) -> bool {
    app.world
        .resource::<EditorPlatform>()
        .requests
        .iter()
        .any(|request| {
            matches!(
                request,
                PlatformRequest::Document(
                    acacia_editor_host::document_workflow::DocumentIntent::Quit
                )
            )
        })
}

pub(super) fn focused(app: &App, entity: acacia_core::Entity) -> Option<u32> {
    app.world
        .resource::<UiDocumentStore>()
        .get(entity)
        .unwrap()
        .focused_node
}

/// A press on the title of the open menu opens it afresh, as Slint's
/// `MenuBarItem` shows its menu on every press (`menus.slint` `clicked`).
#[test]
fn pressing_the_open_title_keeps_its_menu_open() {
    let (mut app, thread, entity) = fixture();
    menus::open(&mut app, entity, "menu-file");
    assert!(is_open(&app, entity, "menu-file"));
    menus::open(&mut app, entity, "menu-file");
    assert!(is_open(&app, entity, "menu-file"));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// While a menu is open, the pointer moving onto another title opens that
/// title's menu instead (`MenuBarImpl` `hovered`).
#[test]
fn moving_along_the_bar_switches_the_open_menu() {
    let (mut app, thread, entity) = fixture();
    let edit = menus::point(&app, entity, "menu-edit-open", None);
    hover(&mut app, edit);
    assert!(
        !is_open(&app, entity, "menu-edit"),
        "hover alone opens nothing"
    );
    menus::open(&mut app, entity, "menu-file");
    hover(&mut app, edit);
    assert!(is_open(&app, entity, "menu-edit"));
    assert!(!is_open(&app, entity, "menu-file"));
    let play = menus::point(&app, entity, "menu-play-open", None);
    hover(&mut app, play);
    assert!(is_open(&app, entity, "menu-play"));
    assert!(!is_open(&app, entity, "menu-edit"));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Up from no highlight wraps to the last row, and Return activates it
/// (`PopupMenuImpl` `key-pressed`).
#[test]
fn arrow_keys_move_the_highlight_and_return_activates_it() {
    let (mut app, thread, entity) = fixture();
    menus::open(&mut app, entity, "menu-file");
    assert!(!current(&app, entity, "menu-file", "quit"));
    key(&mut app, "ArrowUp");
    assert!(current(&app, entity, "menu-file", "quit"));
    key(&mut app, "ArrowDown");
    assert!(current(&app, entity, "menu-file", "submenu:menu-world"));
    assert!(!current(&app, entity, "menu-file", "quit"));
    key(&mut app, "ArrowUp");
    key(&mut app, "Enter");
    assert!(quit_requested(&app));
    assert!(!is_open(&app, entity, "menu-file"));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// The row of `group` the highlight is on.
fn highlighted(app: &App, entity: acacia_core::Entity, group: &str) -> Option<String> {
    super::activity::rows(app, entity, group)
        .into_iter()
        .find(|row| {
            matches!(
                row.field(acacia_ui_api::UiCollectionFieldId::from_name("class")),
                Some(acacia_ui::UiBindingValue::Text(class)) if class == "current"
            )
        })
        .map(|row| format!("{:?}", row.key))
}

/// Slint's `PopupMenuImpl` steps on every `KeyPressed`, and a held key's
/// auto-repeats are more of them: a held Down goes as far as as many taps,
/// whether its repeats share a frame with its press or come in later ones.
#[test]
fn a_held_down_moves_the_highlight_once_per_press() {
    let (mut app, thread, entity) = fixture();
    menus::open(&mut app, entity, "menu-file");
    key(&mut app, "ArrowDown");
    let once = highlighted(&app, entity, "menu-file");
    for _ in 0..3 {
        key(&mut app, "ArrowDown");
    }
    let tapped = highlighted(&app, entity, "menu-file");
    assert_ne!(tapped, once);
    key(&mut app, "Escape");
    menus::open(&mut app, entity, "menu-file");
    assert_eq!(highlighted(&app, entity, "menu-file"), None);
    let down = ("ArrowDown", true);
    viewport::keys(&mut app, &[down, down, down]);
    viewport::keys(&mut app, &[down]);
    viewport::keys(&mut app, &[("ArrowDown", false)]);
    assert_eq!(highlighted(&app, entity, "menu-file"), tapped);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Right opens the highlighted submenu, Left closes only that submenu, and
/// Escape closes the menu.
#[test]
fn right_opens_a_submenu_and_left_closes_only_the_submenu() {
    let (mut app, thread, entity) = fixture();
    menus::open(&mut app, entity, "menu-file");
    key(&mut app, "ArrowDown");
    key(&mut app, "ArrowRight");
    assert!(is_open(&app, entity, "menu-world"));
    key(&mut app, "ArrowLeft");
    assert!(!is_open(&app, entity, "menu-world"));
    assert!(is_open(&app, entity, "menu-file"));
    key(&mut app, "ArrowLeft");
    assert!(
        is_open(&app, entity, "menu-file"),
        "Left leaves a top menu open"
    );
    key(&mut app, "Escape");
    assert!(!is_open(&app, entity, "menu-file"));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A submenu opens once its row has been highlighted for 500 ms, hovering
/// another submenu row swaps them, and resting on a plain row closes it
/// (`open-sub-menu-after-timeout`).
#[test]
fn a_hovered_submenu_opens_after_its_delay_and_swaps_with_its_sibling() {
    let (mut app, thread, entity) = fixture();
    let demand = app.world.resource::<acacia_app::FrameDemand>().clone();
    menus::open(&mut app, entity, "menu-file");
    let recent = menus::point(&app, entity, "menu-file", Some("submenu:menu-recent"));
    hover(&mut app, recent);
    assert!(current(&app, entity, "menu-file", "submenu:menu-recent"));
    assert!(
        !is_open(&app, entity, "menu-recent"),
        "not before the delay"
    );
    assert!(
        demand
            .time_until_timed_frame()
            .is_some_and(|left| left <= std::time::Duration::from_millis(500)),
        "the frame the submenu opens on is asked for"
    );
    wait(&mut app, 0.6);
    assert!(is_open(&app, entity, "menu-recent"));
    let world = menus::point(&app, entity, "menu-file", Some("submenu:menu-world"));
    hover(&mut app, world);
    assert!(
        is_open(&app, entity, "menu-recent"),
        "the old one waits too"
    );
    wait(&mut app, 0.6);
    assert!(is_open(&app, entity, "menu-world"));
    assert!(!is_open(&app, entity, "menu-recent"));
    let exit = menus::point(&app, entity, "menu-file", Some("quit"));
    hover(&mut app, exit);
    wait(&mut app, 0.6);
    assert!(!is_open(&app, entity, "menu-world"));
    assert!(is_open(&app, entity, "menu-file"));
    assert!(
        !quit_requested(&app),
        "resting on Exit does not activate it"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A press away from an open menu only closes it: the blank below the
/// hierarchy rows keeps the selection, and a secondary press opens no menu.
#[test]
fn a_press_away_closes_the_menu_without_acting() {
    let (mut app, thread, entity) = fixture();
    let selected = thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
            session.snapshot().selected_node_id
        })
        .unwrap();
    settle(&mut app);
    menus::open(&mut app, entity, "menu-file");
    let blank = menus::point(&app, entity, "hierarchy-blank", None);
    click_at(&mut app, blank);
    assert!(!is_open(&app, entity, "menu-file"));
    assert_eq!(thread.handle().read().snapshot.selected_node_id, selected);
    menus::open(&mut app, entity, "menu-edit");
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, blank, &["RightButton"]);
    app.update();
    pointer_frame(&mut app, blank, false);
    settle(&mut app);
    assert!(!is_open(&app, entity, "menu-edit"));
    assert!(!is_open(&app, entity, "hierarchy-menu"));
    assert_eq!(thread.handle().read().snapshot.selected_node_id, selected);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Closing a menu gives keyboard focus back to the element that had it when
/// the menu opened, as Slint's `close_popup_impl` does, and the items keep
/// working afterwards (Slint drops them once Escape gave focus back to the
/// Log command field).
#[test]
fn closing_a_menu_gives_focus_back_and_its_items_keep_working() {
    let (mut app, thread, entity) = fixture();
    activity::show(&mut app, "log");
    let input = activity::source(&app, entity, "console-command");
    app.world
        .resource_mut::<acacia_ui::script::UiPresentationCommands>()
        .focus(input.element);
    settle(&mut app);
    assert_eq!(focused(&app, entity), Some(input.node));
    menus::open(&mut app, entity, "menu-edit");
    key(&mut app, "Escape");
    assert!(!is_open(&app, entity, "menu-edit"));
    assert_eq!(focused(&app, entity), Some(input.node));
    menus::open(&mut app, entity, "menu-file");
    let edit = menus::point(&app, entity, "menu-edit-open", None);
    hover(&mut app, edit);
    key(&mut app, "Escape");
    assert!(!is_open(&app, entity, "menu-edit"));
    assert_eq!(focused(&app, entity), Some(input.node));
    menus::open(&mut app, entity, "menu-file");
    let exit = menus::point(&app, entity, "menu-file", Some("quit"));
    click_at(&mut app, exit);
    assert!(quit_requested(&app));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A host that draws on demand runs the next update for the item a click
/// activated, so one click on Exit quits.
#[test]
fn activating_an_item_asks_for_the_frame_that_runs_it() {
    let (mut app, thread, entity) = fixture();
    let demand = app.world.resource::<acacia_app::FrameDemand>().clone();
    menus::open(&mut app, entity, "menu-file");
    let exit = menus::point(&app, entity, "menu-file", Some("quit"));
    hover(&mut app, exit);
    pointer_frame(&mut app, exit, true);
    demand.set_update_mode(acacia_app::FrameUpdateMode::OnDemand);
    demand.set_render_mode(acacia_app::FrameRenderMode::OnDemand);
    pointer_frame(&mut app, exit, false);
    for _ in 0..4 {
        demand.take_work();
        app.world
            .resource_mut::<acacia_window::WindowInputFrames>()
            .begin_frame();
        app.update();
        if quit_requested(&app) {
            break;
        }
        assert!(
            demand.has_update_work(),
            "the update that runs the activated item is asked for"
        );
    }
    assert!(quit_requested(&app));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
