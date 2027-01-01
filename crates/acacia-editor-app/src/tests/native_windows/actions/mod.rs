use super::*;
use acacia_core::engine::window_id_from_raw;
use acacia_editor::dock::controller::{DockState, ManagedPanelDescriptor};
use acacia_editor::dock::registry::Region;
use acacia_editor::panels::PanelRole;
use acacia_editor_host::editor_services::EditorServiceInputs;
use acacia_rendering_editor::viewport::ViewportRenderer;
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

fn services() -> EditorServices {
    crate::initialize_editor_registry();
    let (_, session) = acacia_editor_host::project_init::empty_editor().unwrap();
    let (_, logs) = acacia_console::LogCollector::channel();
    let services = EditorServices::new(EditorServiceInputs {
        session: Rc::new(RefCell::new(session)),
        managed_editor: Default::default(),
        dock: DockState::new(),
        world_views: Some(acacia_editor_host::world_view::WorldViews {
            viewport: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
            asset_preview: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
            game_view: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
            thumbnails: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
        }),
        logs,
    })
    .unwrap();
    {
        let mut dock = services.dock().borrow_mut();
        dock.set_area(1280.0, 720.0);
        dock.set_area_origin(0.0, 60.0);
        dock.float_panel("assets");
        dock.resolve();
    }
    services
}

fn windows() -> BTreeMap<WindowId, WindowState> {
    BTreeMap::from([
        (
            PRIMARY_WINDOW_ID,
            WindowState {
                desktop_origin: Some([100, 80]),
                scale_factor: 1.25,
                ..Default::default()
            },
        ),
        (
            window_id_from_raw(7),
            WindowState {
                id: window_id_from_raw(7),
                desktop_origin: Some([-600, 300]),
                scale_factor: 2.0,
                ..Default::default()
            },
        ),
    ])
}

#[test]
fn floating_tab_drop_translates_displays_and_redocks_once() {
    let services = services();
    let owner = DockWindow::Floating("assets".into());
    let windows = windows();
    let mut begin = DockAction::BeginPanelDrag {
        panel: "assets".into(),
        position: [550.0, 40.0],
    };
    translate(&mut begin, 7, &windows);
    apply(&services, &owner, begin);
    {
        let dock = services.dock().borrow();
        let drag = dock.panel_drag().unwrap();
        assert_eq!(drag.position, [320.0, 240.0]);
        assert!(dock.is_floating("assets"));
    }
    let target = {
        let dock = services.dock().borrow();
        dock.layout()
            .leaves
            .iter()
            .enumerate()
            .find_map(|(index, leaf)| {
                let x = leaf.rect.x() + leaf.rect.width() / 2.0;
                let y = leaf.rect.y() + leaf.rect.height() / 2.0;
                dock.hover_zone_for_panel(index, "assets", x, y).map(|_| [x, y + 60.0])
            })
            .expect("compatible assets drop target")
    };
    let source_point = [350.0 + target[0] * 0.625, -110.0 + target[1] * 0.625];
    let mut finish = DockAction::FinishPanelDrag(source_point);
    translate(&mut finish, 7, &windows);
    assert!(apply(&services, &owner, finish));
    assert!(!apply(&services, &owner, DockAction::FinishPanelDrag(target)));
    let dock = services.dock().borrow();
    assert!(dock.panel_drag().is_none());
    assert!(!dock.is_floating("assets"));
    assert!(dock.is_panel_mounted("assets"));
}

#[test]
fn a_missing_window_origin_cancels_instead_of_docking_at_a_wrong_position() {
    let services = services();
    let owner = DockWindow::Floating("assets".into());
    assert!(services.dock().borrow_mut().begin_panel_drag(owner.clone(), "assets"));
    let mut windows = windows();
    windows.get_mut(&window_id_from_raw(7)).unwrap().desktop_origin = None;
    let mut finish = DockAction::FinishPanelDrag([320.0, 240.0]);
    translate(&mut finish, 7, &windows);
    assert!(matches!(finish, DockAction::CancelPanelDrag));
    assert!(!apply(&services, &owner, finish));
    let dock = services.dock().borrow();
    assert!(dock.panel_drag().is_none());
    assert!(dock.is_floating("assets"));
}

#[test]
fn docking_back_a_panel_that_only_lives_in_its_own_window_closes_it() {
    let services = services();
    let panel = "acacia.tests.floating.window";
    {
        let mut dock = services.dock().borrow_mut();
        dock.set_managed_panels(vec![ManagedPanelDescriptor {
            id: panel.to_string(),
            title: "Floating Plugin".to_string(),
            closable: true,
            role: PanelRole::Render,
            default_region: Region::Center,
            default_floating: true,
            min_size: None,
            max_size: None,
        }]);
        dock.toggle_panel(panel);
        assert!(dock.is_floating(panel));
    }

    let owner = DockWindow::Floating(panel.into());
    assert!(apply(&services, &owner, DockAction::Redock(panel.into())));

    let dock = services.dock().borrow();
    assert!(!dock.is_floating(panel));
    assert!(!dock.is_panel_mounted(panel));
}
