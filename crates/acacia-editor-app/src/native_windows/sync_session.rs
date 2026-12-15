use super::*;

pub(super) type DockProjection = (
    DockSnapshot,
    acacia_editor::dock::model::DockTree,
    DockFrame,
    Vec<(String, String)>,
);

pub(super) struct SyncInput {
    pub previous: Option<DockSnapshot>,
    pub closed: Vec<(WindowId, String, bool)>,
    pub native_closes: Vec<String>,
    pub bounds: BTreeMap<u64, [f32; 4]>,
    pub owners: BTreeMap<u64, DockWindow>,
    pub windows: BTreeMap<WindowId, acacia_window::WindowState>,
    pub requests: Vec<acacia_editor_ui::dock::DockRequest>,
    pub main_size: [f32; 2],
}

impl SyncInput {
    pub fn project(
        self,
        services: &std::rc::Rc<acacia_editor_host::editor_services::EditorServices>,
    ) -> DockProjection {
        let Self {
            previous,
            closed,
            native_closes,
            bounds,
            owners,
            windows,
            requests,
            main_size,
        } = self;
        let before = previous.unwrap_or_default();
        let mut save = !closed.is_empty();
        for (_, panel, confirmed) in closed {
            let owner = DockWindow::Floating(panel.clone());
            services.clear_window_input(&owner);
            services.dock().borrow_mut().cancel_panel_drag(&owner);
            if confirmed {
                services.dock().borrow_mut().close_floating_window(&panel);
            } else {
                let error = format!(
                    "Failed to create window for {}.",
                    services.dock().borrow().title_for(&panel)
                );
                services.complete_floating_window(&panel, Err(error));
            }
        }
        for panel in native_closes {
            match services.request_extension_window_close(&panel) {
                Ok(true) => {}
                Ok(false) => {
                    services.dock().borrow_mut().close_floating_window(&panel);
                }
                Err(error) => services
                    .session()
                    .borrow_mut()
                    .push_console_entry(acacia_editor::state::ConsoleEntry::error(
                        error.to_string(),
                        "editor windows",
                    )),
            }
            save = true;
        }
        if let Some([x, y, width, height]) = bounds.get(&0).copied() {
            let mut dock = services.dock().borrow_mut();
            dock.set_area_origin(x, y);
            dock.set_area(width, height);
            dock.resolve();
        }
        for mut request in requests {
            let Some(owner) = owners.get(&request.window) else {
                continue;
            };
            actions::translate(&mut request.action, request.window, &windows);
            if let DockAction::Toggle(panel) = &request.action {
                let mounted = services.dock().borrow().is_panel_mounted(panel);
                if mounted {
                    match services.request_extension_window_close(panel) {
                        Ok(true) => {
                            save = true;
                            continue;
                        }
                        Ok(false) => {}
                        Err(error) => {
                            services
                                .session()
                                .borrow_mut()
                                .push_console_entry(acacia_editor::state::ConsoleEntry::error(
                                    error.to_string(),
                                    "editor windows",
                                ));
                            continue;
                        }
                    }
                }
            }
            save |= actions::apply(services, owner, request.action);
        }
        let effects = before.effects(&services.dock().borrow());
        for owner in effects.reset_input {
            services.clear_window_input(&owner);
            services.dock().borrow_mut().cancel_panel_drag(&owner);
        }
        let mut dock = services.dock().borrow_mut();
        dock.resolve();
        if save && let Err(error) = dock.save() {
            services
                .session()
                .borrow_mut()
                .push_console_entry(acacia_editor::state::ConsoleEntry::error(
                    format!("Failed to save dock layout: {error}"),
                    "dock",
                ));
        }
        let menu = dock.window_menu_entries();
        let main = DockFrame {
            owner: DockWindow::Main,
            leaves: dock.layout().leaves.iter().map(|leaf| dock.leaf(leaf)).collect(),
            splitters: dock.layout().splitters.clone(),
            menu: menu.clone(),
            drop_rect: drag::preview(&dock),
            avatar: drag::avatar(&dock, main_size),
        };
        let floating = dock
            .floating_panels()
            .into_iter()
            .map(|panel| {
                let title = dock.title_for(&panel);
                (panel, title)
            })
            .collect::<Vec<_>>();
        (DockSnapshot::capture(&dock), dock.tree().clone(), main, floating)
    }
}
