use super::*;

pub(super) struct PresentationFrame {
    pub found: Vec<acacia_ui_api::UIElementId>,
    pub changed: bool,
    pub dock_frame: Option<dock::DockFrame>,
    /// Whether the document's layout fits its window.
    pub settled: bool,
    pub window: Option<acacia_window::WindowId>,
    pub text_focused: bool,
}

impl EditorShell {
    pub(super) fn publish_shell(&mut self, cx: &mut ScriptCtx, session: &SessionHandle, frame: PresentationFrame) {
        let PresentationFrame {
            found,
            mut changed,
            dock_frame,
            settled,
            window,
            text_focused,
        } = frame;
        changed |= self.notifications.take_dirty();
        let document = cx.resource::<UIPresentationSnapshot>().and_then(|snapshot| {
            snapshot
                .documents()
                .iter()
                .find(|document| document.canvas == cx.entity())
                .map(|document| (document.document_instance, document.generation))
        });
        let Some((document, generation)) = document else {
            return;
        };
        if self.document != Some((document, generation)) {
            changed |= self.assets.cancel(session);
            changed |= self.cancel_panels(cx.elapsed(), session);
        }
        let workflow = cx
            .resource::<EditorWorkflow>()
            .map(|workflow| workflow.clone())
            .unwrap_or_default();
        let profiler = cx
            .resource::<EditorProfiler>()
            .map(|profiler| profiler.clone())
            .unwrap_or_default();
        // Read before the snapshot is: whatever changes after this raises the
        // revision again and is presented on the frame that follows.
        let (ui_designer_generation, component_guis_generation, gui_heights) = cx
            .resource::<EditorSurfaces>()
            .map(|surfaces| {
                (
                    surfaces.ui_designer.snapshot.generation,
                    surfaces.component_gui_heights_generation,
                    surfaces.component_gui_heights.clone(),
                )
            })
            .unwrap_or_default();
        let revision = session.revision();
        let viewport_view = cx
            .resource::<EditorSurfaces>()
            .map(|surfaces| (surfaces.viewport_view, surfaces.camera_status.clone()))
            .unwrap_or_default();
        let viewport_follows_game_camera_effects = cx
            .resource::<EditorSurfaces>()
            .is_some_and(|surfaces| surfaces.viewport_follows_game_camera_effects);
        let game_display_scale = window
            .and_then(|window| {
                cx.resource::<acacia_window::Windows>()
                    .and_then(|windows| windows.get(window).map(|state| state.scale_factor as f32))
            })
            .unwrap_or(1.0)
            .max(1.0e-3);
        let game_stage = viewport::game_view::GameView::stage(
            cx.resource::<UIPresentationSnapshot>().as_deref(),
            &self.elements,
            game_display_scale,
        );
        let focused_panel = dock_frame.as_ref().and_then(|frame| self.panel_focus.panel(frame));
        let playing = session.read().snapshot.play_session_state.is_active();
        if self.document == Some((document, generation))
            && self.revision == revision
            && self.ui_designer_generation == ui_designer_generation
            && self.component_guis_generation == component_guis_generation
            && self.viewport_view == viewport_view
            && self.viewport_follows_game_camera_effects == viewport_follows_game_camera_effects
            && self.viewport.game.fitted(game_stage)
            && self.viewport.game.shows(self.viewport.game_cursor())
            && !changed
            && !self.palette.is_dirty()
            && found.is_empty()
            && self.workflow == workflow
            && self.dock.matches(dock_frame.as_ref(), focused_panel, playing)
            && (self.presented || !settled)
        {
            // Profiler updates stream in on every tick while it records, and
            // change nothing but the profiler panel.
            if !self.profiler.current(&profiler)
                && let Some(mut commands) = cx.resource_mut::<UIPresentationCommands>()
            {
                self.profiler.publish(
                    &mut commands,
                    document,
                    &profiler,
                    &session.read().snapshot.presentation.profiler,
                    &mut self.collections,
                );
            }
            return;
        }
        // A hidden panel has no presentation to refresh. In particular, a new
        // canvas can paint its chrome while the session renders elsewhere.
        if !session.submitting() {
            for panel in self.panels.iter_mut() {
                if crate::shell_packages::shows(dock_frame.as_ref(), panel.dock_panel()) {
                    panel.refresh(session);
                }
            }
        }
        let snapshot = session.read();
        let native_menus = cx
            .resource::<acacia_window::WindowMenus>()
            .is_some_and(|menus| menus.native());
        let mut menu_model = menus::model::build(
            &snapshot.snapshot,
            &workflow,
            dock_frame.as_ref(),
            &self.authoring,
            native_menus,
        );
        for panel in self.panels.iter() {
            panel.configure_menu(&mut menu_model, session);
        }
        menus::model::prune(&mut menu_model);
        if native_menus {
            menu_model.insert(0, menus::model::application_menu());
        }
        let focused = dock_frame.as_ref().and_then(|frame| self.panel_focus.panel(frame));
        let reports = cx
            .resource_mut::<EditorAuthoring>()
            .map(|mut authoring| extension_keys::configure(&mut authoring, &mut menu_model, focused))
            .unwrap_or_default();
        if !reports.is_empty() {
            session.with_session(move |session| {
                for message in reports {
                    session.push_console_entry(acacia_editor::state::ConsoleEntry::warn(message, "shortcuts"));
                }
            });
        }
        if cx
            .resource::<EditorPlatform>()
            .is_some_and(|platform| platform.dialog_open || platform.new_project.open)
            || self.palette.is_open()
            || self.inspector.picker_open()
        {
            for menu in &mut menu_model {
                menu.enabled = false;
            }
        }
        if let (Some(window), Some(mut menus)) = (window, cx.resource_mut::<acacia_window::WindowMenus>()) {
            menus.set(window, menu_model.clone());
        }
        let preview_visible = crate::shell_packages::shows(dock_frame.as_ref(), "asset-preview");
        let canvas_entity = cx.entity();
        let preview_bounds = self.asset_preview.bounds();
        let preview_scale = self.asset_preview.scale();
        let preview_pan = self.asset_preview.pan();
        let designer_bridge = cx.resource_mut::<EditorSurfaces>().map(|mut surfaces| {
            for panel in self.panels.iter_mut() {
                panel.sync_preview_surfaces(
                    canvas_entity,
                    preview_visible,
                    preview_bounds,
                    preview_scale,
                    preview_pan,
                    &snapshot.snapshot,
                    &mut surfaces,
                );
            }
            surfaces.ui_designer.clone()
        });
        let Some(mut commands) = cx.resource_mut::<UIPresentationCommands>() else {
            return;
        };
        if self.document != Some((document, generation)) {
            self.inspector.fields.clear(&mut commands);
            self.inspector.picker_icons.clear(&mut commands);
            self.hierarchy.icons.clear(&mut commands);
            self.inspector = inspector::Inspector::default();
            self.collections.clear();
            self.menus = menus::Menus::default();
            self.palette = crate::command_palette::CommandPalette::default();
            self.projects.reset_dialog();
            self.rename = rename::Rename::default();
            self.build = build::Build::default();
            self.viewport.game = Default::default();
            self.viewport.tools = Default::default();
            self.activity.clear();
            self.presented = false;
            self.presented_playing = false;
        }
        if let Some(window) = window {
            self.projects
                .publish(&mut commands, document, window.0, &self.elements, &mut self.collections);
        }
        self.elements.mount(document, generation, &mut commands);
        for element in found {
            commands.declare_access(element);
        }
        presentation::publish(&mut commands, document, &snapshot.snapshot);
        viewport::toolbar::publish(
            &mut commands,
            document,
            &snapshot.snapshot,
            viewport_view.0,
            viewport_follows_game_camera_effects,
        );
        self.viewport.tools.publish(
            &mut commands,
            document,
            &snapshot.snapshot,
            viewport_view.0.0,
            &mut self.collections,
            &self.elements,
        );
        viewport::overlays::publish(
            &mut commands,
            document,
            &self.authoring.declarations.overlays,
            &mut self.collections,
        );
        presentation::flag(
            &mut commands,
            document,
            "settings-page-visible",
            self.authoring.declarations.settings_page.is_some(),
        );
        let game_cursor = self.viewport.game_cursor();
        self.viewport.game.publish(
            &mut commands,
            document,
            &snapshot.snapshot,
            &viewport_view.1,
            game_cursor,
            &mut self.collections,
            &self.elements,
        );
        self.viewport
            .game
            .fit(&mut commands, document, &snapshot.snapshot, game_stage);
        // A floating panel window keeps its menus, so their shortcuts still
        // work there, but only the main window shows a menu bar.
        let floating = dock_frame
            .as_ref()
            .is_some_and(|frame| matches!(frame.owner, acacia_editor::dock::controller::DockWindow::Floating(_)));
        let switcher_menu = menus::model::switcher(&snapshot.snapshot);
        self.menus.publish(
            &mut commands,
            document,
            &menu_model,
            &switcher_menu,
            !native_menus && !floating,
            text_focused,
            &mut self.collections,
        );
        let context = [
            Some(self.hierarchy.menu(&snapshot.snapshot, &self.authoring)),
            Some(self.structure_authoring.menu(&snapshot.snapshot)),
            Some(self.asset_actions.menu(&snapshot.snapshot)),
            self.inspector
                .menus
                .menu(&snapshot.snapshot, "inspector-component-menu"),
            self.inspector
                .menus
                .menu(&snapshot.snapshot, "inspector-overrides-menu"),
            self.inspector.menus.menu(&snapshot.snapshot, "inspector-more-menu"),
        ];
        let packages = self.panels.iter().flat_map(|panel| {
            panel
                .context_popups()
                .iter()
                .filter_map(move |popup| panel.context_menu(popup))
        });
        self.menus.publish_context(
            &mut commands,
            document,
            context.into_iter().flatten().chain(packages).collect(),
            &mut self.collections,
            &self.elements,
        );
        self.notifications
            .publish(&mut commands, document, &mut self.collections);
        browser::publish(
            &mut commands,
            document,
            &snapshot.snapshot,
            self.tree_drag.hierarchy_press(),
            &mut self.collections,
            &mut self.hierarchy.icons,
            &self.elements,
        );
        asset_structure::publish(
            &mut commands,
            document,
            &snapshot.snapshot,
            self.tree_drag.structure_press(),
            &mut self.collections,
        );
        self.assets.publish(
            &mut commands,
            document,
            generation,
            &snapshot.snapshot,
            &self.elements,
            &mut self.collections,
        );
        self.asset_drag.publish(&mut commands);
        self.rename.publish(&mut commands, &snapshot.snapshot, &self.elements);
        let skeleton = self
            .panels
            .iter()
            .any(|panel| panel.preview_shows_skeleton(&snapshot.snapshot));
        self.asset_preview
            .publish(&mut commands, document, &snapshot.snapshot, skeleton);
        if let Some(bridge) = designer_bridge.as_ref() {
            for panel in self.panels.iter_mut() {
                panel.publish_preview(
                    &mut commands,
                    document,
                    preview_visible,
                    preview_bounds,
                    preview_scale,
                    preview_pan,
                    &snapshot.snapshot,
                    &self.elements,
                    bridge,
                );
            }
            self.ui_designer_generation = bridge.snapshot.generation;
        }
        for panel in self.panels.iter_mut() {
            panel.publish(
                &mut commands,
                document,
                generation,
                &snapshot.snapshot,
                &self.elements,
                &mut self.collections,
            );
        }
        self.inspector.park(&snapshot.snapshot, window, text_focused);
        self.inspector.publish(
            &mut commands,
            document,
            &snapshot.snapshot,
            &gui_heights,
            &mut self.collections,
            &self.elements,
            &mut self.follow_up,
        );
        self.palette.publish(
            &mut commands,
            document,
            window.map(|window| window.0),
            &self.elements,
            &mut self.collections,
            &mut self.follow_up,
        );
        presentation::publish_transport(&mut commands, document, &snapshot.snapshot, &workflow);
        self.build.publish(
            &mut commands,
            document,
            &snapshot.snapshot,
            &workflow,
            &mut self.collections,
            &self.elements,
        );
        self.activity.publish(
            &mut commands,
            document,
            &snapshot.snapshot,
            &mut self.collections,
            &self.elements,
        );
        self.profiler.publish(
            &mut commands,
            document,
            &profiler,
            &snapshot.snapshot.presentation.profiler,
            &mut self.collections,
        );
        if let Some(frame) = &dock_frame {
            self.dock.publish(
                &mut commands,
                document,
                generation,
                frame,
                focused,
                snapshot.snapshot.play_session_state.is_active(),
                &self.authoring.declarations.windows,
                &self.elements,
                &mut self.collections,
            );
        }
        // Showing the log focuses its command field, as Slint does.
        let log_shown = dock_frame
            .as_ref()
            .is_some_and(|frame| frame.leaves.iter().any(|leaf| leaf.selected_panel == "log"));
        self.activity.reveal(&mut commands, log_shown, &self.elements);
        let playing = snapshot.snapshot.play_session_state.is_active();
        if settled && (!self.presented || self.presented_playing != playing) {
            let class = if playing { "playing" } else { "presented" };
            presentation::text(&mut commands, document, "editor-class", class);
            self.presented = true;
            self.presented_playing = playing;
        }
        self.workflow = workflow;
        self.document = Some((document, generation));
        self.revision = revision;
        self.component_guis_generation = component_guis_generation;
        self.viewport_view = viewport_view;
        self.viewport_follows_game_camera_effects = viewport_follows_game_camera_effects;
    }
}
