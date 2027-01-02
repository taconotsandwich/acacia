use super::*;

pub(super) struct PresentationFrame {
    pub changed: bool,
    pub dock_frame: Option<dock::DockFrame>,
    /// Whether the document's layout fits its window.
    pub settled: bool,
    pub window: Option<acacia_core::WindowId>,
    pub text_focused: bool,
}

impl EditorShell {
    pub(super) fn publish_shell(&mut self, cx: &mut ScriptCtx, session: &SessionHandle, frame: PresentationFrame) {
        let PresentationFrame {
            mut changed,
            dock_frame,
            settled,
            window,
            text_focused,
        } = frame;
        changed |= self.notifications.take_dirty();
        let doc = cx.ui_document(cx.entity());
        let (Some(document), Some(generation)) = (doc.document_instance(), document_generation(&doc)) else {
            return;
        };
        if self.document != Some((document, generation)) {
            changed |= self.assets.cancel(session);
            changed |= self.cancel_panels(cx.elapsed_time(), session);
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
        let game_stage = viewport::game_view::GameView::stage(&doc, game_display_scale);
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
            && self.workflow == workflow
            && self.dock.matches(dock_frame.as_ref(), focused_panel, playing)
            && (self.presented || !settled)
        {
            // Profiler updates stream in on every tick while it records, and
            // change nothing but the profiler panel.
            if !self.profiler.current(&profiler) {
                self.profiler.publish(
                    &doc,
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
            .is_some_and(|platform| platform.modal_open())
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
        if self.document != Some((document, generation)) {
            self.hierarchy.icons.clear();
            self.inspector = inspector::Inspector::default();
            self.collections.clear();
            self.menus = menus::Menus::default();
            self.palette = crate::command_palette::CommandPalette::default();
            self.projects.reset_dialog();
            self.rename = rename::Rename::default();
            self.build = build::Build::default();
            self.plans = play_plans::PlanMenu::default();
            self.viewport.game = Default::default();
            self.viewport.tools = Default::default();
            self.activity.clear();
            self.presented = false;
            self.presented_playing = false;
        }
        if let Some(window) = window {
            self.projects.publish(&doc, window.value(), &mut self.collections);
        }
        presentation::publish(&doc, &snapshot.snapshot);
        viewport::toolbar::publish(
            &doc,
            &snapshot.snapshot,
            viewport_view.0,
            viewport_follows_game_camera_effects,
        );
        self.viewport
            .tools
            .publish(&doc, &snapshot.snapshot, viewport_view.0.0, &mut self.collections);
        viewport::overlays::publish(&doc, &self.authoring.declarations.overlays, &mut self.collections);
        presentation::flag(
            &doc,
            "settings-page-visible",
            self.authoring.declarations.settings_page.is_some(),
        );
        let game_cursor = self.viewport.game_cursor();
        self.viewport.game.publish(
            &doc,
            &snapshot.snapshot,
            &viewport_view.1,
            game_cursor,
            &mut self.collections,
        );
        self.viewport.game.fit(&doc, &snapshot.snapshot, game_stage);
        // A floating panel window keeps its menus, so their shortcuts still
        // work there, but only the main window shows a menu bar.
        let floating = dock_frame
            .as_ref()
            .is_some_and(|frame| matches!(frame.owner, acacia_editor::dock::controller::DockWindow::Floating(_)));
        let switcher_menu = menus::model::switcher(&snapshot.snapshot);
        self.menus.publish(
            &doc,
            &menu_model,
            &switcher_menu,
            !native_menus && !floating,
            text_focused,
            &mut self.collections,
        );
        let context = [
            Some(self.hierarchy.menu(&snapshot.snapshot, &self.authoring)),
            Some(self.structure_authoring.menu(&snapshot.snapshot)),
            Some(self.asset_actions.menu(&snapshot.snapshot, &self.authoring)),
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
            &doc,
            context.into_iter().flatten().chain(packages).collect(),
            &mut self.collections,
        );
        self.notifications.publish(&doc, &mut self.collections);
        browser::publish(
            &doc,
            &snapshot.snapshot,
            self.tree_drag.hierarchy_press(),
            &mut self.collections,
            &mut self.hierarchy.icons,
        );
        asset_structure::publish(
            &doc,
            &snapshot.snapshot,
            self.tree_drag.structure_press(),
            &mut self.collections,
        );
        self.assets.publish(&doc, &snapshot.snapshot, &mut self.collections);
        self.asset_drag.publish(&doc);
        self.rename.publish(&doc, &snapshot.snapshot);
        let skeleton = self
            .panels
            .iter()
            .any(|panel| panel.preview_shows_skeleton(&snapshot.snapshot));
        self.asset_preview.publish(&doc, &snapshot.snapshot, skeleton);
        if let Some(bridge) = designer_bridge.as_ref() {
            for panel in self.panels.iter_mut() {
                panel.publish_preview(
                    &doc,
                    preview_visible,
                    preview_bounds,
                    preview_scale,
                    preview_pan,
                    &snapshot.snapshot,
                    bridge,
                );
            }
            self.ui_designer_generation = bridge.snapshot.generation;
        }
        for panel in self.panels.iter_mut() {
            panel.publish(&doc, generation, &snapshot.snapshot, &mut self.collections);
        }
        self.inspector.park(&snapshot.snapshot, window, text_focused);
        self.inspector.publish(
            &doc,
            &snapshot.snapshot,
            &gui_heights,
            &mut self.collections,
            &mut self.follow_up,
        );
        self.palette.publish(
            &doc,
            window.map(|window| window.value()),
            &mut self.collections,
            &mut self.follow_up,
        );
        presentation::publish_transport(&doc, &snapshot.snapshot, &workflow);
        self.build
            .publish(&doc, &snapshot.snapshot, &workflow, &mut self.collections);
        self.plans.publish(&doc, &snapshot.snapshot, &mut self.collections);
        self.activity.publish(&doc, &snapshot.snapshot, &mut self.collections);
        self.profiler.publish(
            &doc,
            &profiler,
            &snapshot.snapshot.presentation.profiler,
            &mut self.collections,
        );
        if let Some(frame) = &dock_frame {
            self.dock.publish(
                &doc,
                frame,
                focused,
                snapshot.snapshot.play_session_state.is_active(),
                &self.authoring.declarations.windows,
                &mut self.collections,
            );
        }
        // Showing the log focuses its command field, as Slint does.
        let log_shown = dock_frame
            .as_ref()
            .is_some_and(|frame| frame.leaves.iter().any(|leaf| leaf.selected_panel == "log"));
        self.activity.reveal(&doc, log_shown);
        let playing = snapshot.snapshot.play_session_state.is_active();
        if settled && (!self.presented || self.presented_playing != playing) {
            let class = if playing { "playing" } else { "presented" };
            presentation::text(&doc, "editor-class", class);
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
