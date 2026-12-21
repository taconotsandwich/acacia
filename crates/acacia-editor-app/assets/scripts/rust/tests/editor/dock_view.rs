//! What the dock draws, as Slint's dock does: split handles that take the
//! pointer across a 12 px band, an empty leaf that asks for panels, and the
//! avatar a dragged tab shows at the pointer.

use super::*;
use acacia_editor_ui::dock::{DockAction, DockAvatar, EditorDock};
use acacia_ui_api::UIElementId;

fn item(app: &App, entity: acacia_core::Entity, list: &str, key: &str, local: &str) -> UIElementId {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    document
        .collection_item_handle(
            &app.world,
            document.element_handle(&app.world, list).unwrap(),
            &acacia_ui_mount::UISelectionKey::Text(key.into()),
            local,
        )
        .unwrap()
}

fn named(app: &App, entity: acacia_core::Entity, id: &str) -> UIElementId {
    let store = app.world.resource::<UIDocumentStore>();
    store.get(entity).unwrap().element_handle(&app.world, id).unwrap()
}

fn rect(app: &App, entity: acacia_core::Entity, element: UIElementId) -> [f32; 4] {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, element).unwrap();
    [rect.x, rect.y, rect.width.get(), rect.height.get()]
}

fn visible(app: &App, entity: acacia_core::Entity, element: UIElementId) -> bool {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    !document.is_hidden_at(&app.world, document.resolve(&app.world, element).unwrap())
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1.0
}

#[test]
fn a_split_handle_takes_the_pointer_across_a_12_px_band_centred_on_its_gutter() {
    let (mut app, thread, entity) = fixture();
    run_until_idle(&mut app);
    let (splitters, area) = {
        let dock = app.world.resource::<EditorDock>();
        (dock.frames[&0].splitters.clone(), dock.bounds[&0])
    };
    assert!(!splitters.is_empty());
    for (index, splitter) in splitters.iter().enumerate() {
        let handle = item(&app, entity, "dock-splitters", &index.to_string(), "dock-splitter");
        let [x, y, w, h] = rect(&app, entity, handle);
        let gutter = &splitter.rect;
        if splitter.vertical {
            assert!(near(w, 12.0) && near(h, gutter.height), "{index}: {w}x{h}");
            assert!(near(x + w / 2.0, area[0] + gutter.x + gutter.width / 2.0));
        } else {
            assert!(near(w, gutter.width) && near(h, 12.0), "{index}: {w}x{h}");
            assert!(near(y + h / 2.0, area[1] + gutter.y + gutter.height / 2.0));
        }
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn an_empty_leaf_asks_for_panels_and_a_leaf_with_tabs_does_not() {
    let (mut app, thread, entity) = fixture();
    run_until_idle(&mut app);
    {
        let dock = app.world.resource_mut::<EditorDock>();
        let leaf = &mut dock.frames.get_mut(&0).unwrap().leaves[0];
        leaf.tabs.clear();
        leaf.empty = true;
    }
    run_until_idle(&mut app);
    let empty = item(&app, entity, "dock-leaves", "0", "dock-leaf-empty");
    let full = item(&app, entity, "dock-leaves", "1", "dock-leaf-empty");
    assert!(visible(&app, entity, empty));
    assert!(!visible(&app, entity, full));
    let leaf = app.world.resource::<EditorDock>().frames[&0].leaves[0].clone();
    let area = app.world.resource::<EditorDock>().bounds[&0];
    let [x, y, w, h] = rect(&app, entity, empty);
    // Below the tab strip the leaf would have, across the leaf.
    assert!(near(x, area[0] + leaf.x) && near(w, leaf.w));
    assert!(near(y, area[1] + leaf.y + acacia_editor_theme::TAB_HEIGHT) && near(y + h, area[1] + leaf.y + leaf.h));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_dragged_tab_shows_its_panel_at_the_pointer_until_the_drag_ends() {
    let (mut app, thread, entity) = fixture();
    run_until_idle(&mut app);
    let avatar = named(&app, entity, "dock-avatar");
    assert!(!visible(&app, entity, avatar), "no drag, no avatar");
    app.world
        .resource_mut::<EditorDock>()
        .frames
        .get_mut(&0)
        .unwrap()
        .avatar = Some(DockAvatar {
        panel: "log".into(),
        title: "Log".into(),
        pointer: [400.0, 300.0],
    });
    run_until_idle(&mut app);
    assert!(visible(&app, entity, avatar));
    // The pointer sits 12 px inside the avatar's top-left corner.
    assert_eq!(rect(&app, entity, avatar), [388.0, 288.0, 72.0, 72.0]);
    app.world
        .resource_mut::<EditorDock>()
        .frames
        .get_mut(&0)
        .unwrap()
        .avatar = None;
    run_until_idle(&mut app);
    assert!(!visible(&app, entity, avatar));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

fn red(app: &App, entity: acacia_core::Entity, element: UIElementId) -> f32 {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    document
        .style(&app.world, document.resolve(&app.world, element).unwrap())
        .background_color
        .r
}

fn set_avatar(app: &mut App, avatar: Option<DockAvatar>) {
    app.world
        .resource_mut::<EditorDock>()
        .frames
        .get_mut(&0)
        .unwrap()
        .avatar = avatar;
}

#[test]
fn a_dragged_tab_keeps_its_drag_and_its_hover_fill_while_its_window_draws_the_avatar() {
    let (mut app, thread, entity) = fixture();
    run_until_idle(&mut app);
    let tab = item(&app, entity, "dock-tabs", "log", "dock-tab");
    let [x, y, w, h] = rect(&app, entity, tab);
    let point = [x + w / 2.0, y + h / 2.0];
    let away = [point[0] + 300.0, point[1] - 200.0];
    pointer_frame(&mut app, point, true);
    pointer_frame(&mut app, away, true);
    // The host answers the drag with the avatar at the pointer: the tab
    // holding the drag keeps Slint's hover fill, #181818, away from it.
    set_avatar(
        &mut app,
        Some(DockAvatar {
            panel: "log".into(),
            title: "Log".into(),
            pointer: away,
        }),
    );
    run_until_idle(&mut app);
    let held = red(&app, entity, tab);
    let hover_r = f32::from(acacia_editor_theme::HOVER_BG.red) / 255.0;
    assert!((held - hover_r).abs() < 0.002, "{}", held * 255.0);
    // With the pointer out of the window it draws no avatar, and the tab is
    // back to its resting fill (`HEADER_BG`).
    set_avatar(&mut app, None);
    run_until_idle(&mut app);
    let header_r = f32::from(acacia_editor_theme::HEADER_BG.red) / 255.0;
    assert!((red(&app, entity, tab) - header_r).abs() < 0.002);
    pointer_frame(&mut app, away, false);
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .begin_frame();
    run_until_idle(&mut app);
    let requests = std::mem::take(&mut app.world.resource_mut::<EditorDock>().requests);
    assert!(matches!(
        requests.first().map(|request| &request.action),
        Some(DockAction::BeginPanelDrag { panel, .. }) if panel == "log"
    ));
    assert!(matches!(
        requests.last().map(|request| &request.action),
        Some(DockAction::FinishPanelDrag(position)) if *position == away
    ));
    assert!(
        !requests
            .iter()
            .any(|request| matches!(request.action, DockAction::CancelPanelDrag))
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_narrow_leaf_keeps_its_active_tab_marked_while_its_titles_shrink() {
    let (mut app, thread, entity) = fixture();
    run_until_idle(&mut app);
    // Give every tool tab less than 88 px so its title uses the compact style.
    let panel = {
        let dock = app.world.resource_mut::<EditorDock>();
        let leaf = dock
            .frames
            .get_mut(&0)
            .unwrap()
            .leaves
            .iter_mut()
            .find(|leaf| leaf.tabs.iter().any(|tab| tab.panel_id == "log"))
            .unwrap();
        leaf.w = 75.0 * leaf.tabs.len() as f32;
        leaf.tabs.iter().find(|tab| tab.active).unwrap().panel_id.clone()
    };
    run_until_idle(&mut app);
    let tab = item(&app, entity, "dock-tabs", &panel, "dock-tab");
    let title = item(&app, entity, "dock-tabs", &panel, "dock-tab-title");
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let style = |element| document.style(&app.world, document.resolve(&app.world, element).unwrap());
    let panel_r = f32::from(acacia_editor_theme::PANEL_BG.red) / 255.0;
    assert!((style(tab).background_color.r - panel_r).abs() < 0.002);
    assert_eq!(style(title).font_size, 10.0);
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
