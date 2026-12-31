use acacia_editor_protocol::startup::{StartupEvent, StartupProgress, StartupStep};

use super::*;
use crate::managed_editor::{
    EditorCodeTick, ExtensionProvider, LoadedEditorDeclarations, ManagedEditorLoadError, apply_declared_tools,
    apply_startup_component_editors, apply_startup_settings_pages, load_builtin_editor_declarations_with,
    load_project_editor_declarations,
};

/// Editor extension code running: the live host it calls back through, and
/// how many undo operation scopes were open when it began. Any scope the code
/// begins and leaves open is closed, and reported, when it returns.
pub struct ExtensionScope<'a> {
    services: &'a EditorServices,
    operation_scope_depth: Option<usize>,
    _host: crate::managed_editor::live_host::HostScope,
}

impl ExtensionScope<'_> {
    pub(crate) fn retain_operation_scopes(&mut self) {
        self.operation_scope_depth = None;
    }
}

impl Drop for ExtensionScope<'_> {
    fn drop(&mut self) {
        // Extension code reaches the session through this same cell, so it
        // is free whenever the code could have begun a scope.
        let Some(depth) = self.operation_scope_depth else {
            return;
        };
        if let Ok(mut session) = self.services.session.try_borrow_mut() {
            session.close_operation_scopes(depth, "the editor extension code returned");
        }
    }
}

fn extension_scope(services: &Rc<EditorServices>) -> ExtensionScope<'_> {
    ExtensionScope {
        services,
        operation_scope_depth: services
            .session
            .try_borrow()
            .ok()
            .map(|session| session.operation_scope_depth()),
        _host: crate::managed_editor::live_host::HostScope::enter(
            services,
            Rc::new(Cell::new(crate::render_coordinator::tick::EditorSurfaceMetrics {
                world: None,
                asset_preview: None,
                game_view: None,
            })),
        ),
    }
}

fn layout_step() -> StartupEvent {
    StartupEvent::Step {
        step: StartupStep::Layout,
        detail: String::new(),
    }
}

impl EditorServices {
    pub(super) fn extension_providers(&self) -> Vec<ExtensionProvider> {
        ExtensionProvider::CODE_START_ORDER
            .into_iter()
            .filter(|provider| match provider {
                ExtensionProvider::CoreClr => self.extension_invocations.borrow().uses_coreclr(),
                ExtensionProvider::Linked => self.rust_editor(ExtensionProvider::Linked).is_some(),
                ExtensionProvider::Native => false,
            })
            .collect()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn extension_scope(self: &Rc<Self>) -> ExtensionScope<'_> {
        extension_scope(self)
    }

    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn extension_scope(self: &Rc<Self>) -> ExtensionScope<'_> {
        extension_scope(self)
    }

    /// Activate plugins only after their live host exists, without holding a
    /// session borrow across callbacks into user code.
    pub fn initialize_extensions(
        self: &Rc<Self>,
        strict: bool,
        progress: StartupProgress,
    ) -> Result<(), super::ExtensionServiceError> {
        self.initialize_extensions_with(strict, progress, &|| self.linked_declarations())
    }

    /// [`Self::initialize_extensions`] with the package editors `linked`
    /// declares running, in place of those the project's packages pick.
    pub(crate) fn initialize_extensions_with(
        self: &Rc<Self>,
        strict: bool,
        progress: StartupProgress,
        linked: &dyn Fn() -> Result<crate::managed_editor::LinkedDeclarations, ManagedEditorLoadError>,
    ) -> Result<(), super::ExtensionServiceError> {
        let _host = self.extension_scope();
        let phase = |done, label: &str| {
            progress(StartupEvent::Item {
                done,
                total: Some(2),
                label: label.into(),
            })
        };
        progress(StartupEvent::Step {
            step: StartupStep::Extensions,
            detail: String::new(),
        });
        phase(0, "editor declarations");
        let user_paths = self.dock.borrow().user_paths().cloned();
        let loaded = linked().and_then(|linked| match self.project_root() {
            Some(project) => load_project_editor_declarations(
                &project,
                None,
                user_paths.as_ref(),
                &linked,
                crate::managed_editor::ReloadHooks {
                    before_stop: &|| self.retire_asset_previews(),
                    retire_rust: &|| self.retire_rust_editor_for_reload(),
                    replace_native_plugins: &|| self.replace_native_plugins(),
                },
            ),
            None => load_builtin_editor_declarations_with(
                &linked,
                &|| {
                    self.retire_asset_previews();
                    self.retire_rust_editor_for_reload()
                },
                &|| {
                    self.stop_native_plugins();
                    Ok(Default::default())
                },
            ),
        });
        let (declarations, preserve_unloaded_tabs) = match loaded {
            Ok(declarations) => (declarations, false),
            Err(error) if strict => return Err(error.into()),
            Err(error) => {
                self.session.borrow_mut().push_console_entry(ConsoleEntry::error(
                    format!("Project editor extensions are unavailable: {error}. Rebuild the project's scripts or plugins to load its editor extensions."),
                    "scripting",
                ));
                match load_builtin_editor_declarations_with(
                    &Default::default(),
                    &|| {
                        self.retire_asset_previews();
                        self.retire_rust_editor_for_reload()
                    },
                    &|| {
                        self.stop_native_plugins();
                        Ok(Default::default())
                    },
                ) {
                    Ok(declarations) => (declarations, true),
                    Err(error) => {
                        self.session.borrow_mut().push_console_entry(ConsoleEntry::error(
                            format!("Built-in editor declarations are unavailable: {error}. Repair the editor installation to restore its authoring menus."),
                            "editor",
                        ));
                        progress(layout_step());
                        crate::startup::initialize_dock(&mut self.session.borrow_mut(), &mut self.dock.borrow_mut());
                        self.session.borrow_mut().publish_snapshot();
                        return Ok(());
                    }
                }
            }
        };
        phase(1, "editor extensions");
        self.install_extensions_inner(declarations, preserve_unloaded_tabs)?;
        progress(layout_step());
        // The managed startup has restored its extra instances. Register all
        // their panel ids before the saved layout validates its panel set.
        self.refresh_managed_windows()?;
        crate::startup::initialize_dock(&mut self.session.borrow_mut(), &mut self.dock.borrow_mut());
        // A missing layout still reopens the saved instances in their homes.
        self.refresh_managed_windows()?;
        if !preserve_unloaded_tabs {
            self.prune_undeclared_extension_tabs();
        }
        Ok(())
    }

    pub fn reload_extensions(
        self: &Rc<Self>,
        assembly: Option<&std::path::Path>,
    ) -> Result<Option<acacia_api_manifest::DescriptorManifest>, ManagedEditorLoadError> {
        self.reload_extensions_with(assembly, crate::managed_editor::default_declaration_producer(), &|| {
            self.linked_declarations()
        })
    }

    /// Reloads project extensions using `managed` to load and swap the C#
    /// session and `linked` to supply the linked package editor declarations.
    pub(crate) fn reload_extensions_with(
        self: &Rc<Self>,
        assembly: Option<&std::path::Path>,
        managed: &dyn crate::managed_editor::DeclarationProducer,
        linked: &dyn Fn() -> Result<crate::managed_editor::LinkedDeclarations, ManagedEditorLoadError>,
    ) -> Result<Option<acacia_api_manifest::DescriptorManifest>, ManagedEditorLoadError> {
        self.agentic_jobs.borrow_mut().cancel_handlers();
        if self.extension_reload_blocked() {
            *self.pending_extension_reload.borrow_mut() = Some(crate::builds::EditorExtensionReload {
                assembly: assembly.map(std::path::Path::to_path_buf),
            });
            return Ok(None);
        }
        self.pending_extension_reload.borrow_mut().take();
        let stop_started = Cell::new(false);
        let result = (|| -> Result<acacia_api_manifest::DescriptorManifest, ManagedEditorLoadError> {
            let manifest = match self.session.borrow().component_manifest().cloned() {
                Some(manifest) => manifest,
                None => acacia_editor_manifest::build_builtin_manifest()
                    .map_err(|error| ManagedEditorLoadError::Project(error.to_string()))?,
            };
            let project = self
                .project_root()
                .ok_or_else(|| ManagedEditorLoadError::Project("No project is open".into()))?;
            let _host = self.extension_scope();
            let user_paths = self.dock.borrow().user_paths().cloned();
            let linked = linked()?;
            let declarations = crate::managed_editor::load_project_startup_declarations(
                &project,
                Some(managed),
                assembly,
                user_paths.as_ref(),
                &linked,
                crate::managed_editor::ReloadHooks {
                    before_stop: &|| {
                        stop_started.set(true);
                        self.retire_asset_previews();
                    },
                    retire_rust: &|| self.retire_rust_editor_for_reload(),
                    replace_native_plugins: &|| self.replace_native_plugins(),
                },
            )?;
            self.install_extensions(declarations)
                .map_err(|error| ManagedEditorLoadError::Project(error.to_string()))?;
            Ok(manifest)
        })();
        match result {
            Ok(manifest) => Ok(Some(manifest)),
            Err(error) => {
                if stop_started.get() {
                    self.fall_back_to_builtin_extensions(&error);
                } else {
                    self.session.borrow_mut().push_console_entry(ConsoleEntry::warn(
                        format!("Reloading editor plugins failed: {error}. Previously loaded code keeps running."),
                        "editor extensions",
                    ));
                }
                Err(error)
            }
        }
    }

    fn fall_back_to_builtin_extensions(&self, error: &ManagedEditorLoadError) {
        self.retire_asset_previews();
        self.render.set_extension_gizmos(None);
        self.editor_events.disconnect();
        for provider in ExtensionProvider::CODE_STOP_ORDER {
            match provider {
                ExtensionProvider::Linked => {
                    self.shutdown_rust_editor_with(acacia_editor_rs::CodeUnloadReason::Reload);
                    self.rust_window_reload.borrow_mut().clear();
                }
                ExtensionProvider::CoreClr => {
                    self.settings_pages.borrow_mut().reset_session();
                    self.session.borrow_mut().replace_custom_operation_commands(None);
                }
                ExtensionProvider::Native => {}
            }
        }
        let message = format!("Editor extensions fell back to built-in declarations after reload failed: {error}");
        self.session
            .borrow_mut()
            .push_console_entry(ConsoleEntry::error(message.clone(), "editor extensions"));
        self.notifications
            .borrow_mut()
            .push(crate::notifications::EditorNotification {
                kind: crate::notifications::NotificationKind::Error,
                message,
            });
        if let Err(fallback_error) = load_builtin_editor_declarations_with(&Default::default(), &|| Ok(()), &|| {
            self.stop_native_plugins();
            Ok(Default::default())
        })
        .map_err(super::ExtensionServiceError::from)
        .and_then(|declarations| self.install_extensions_inner(declarations, true))
        {
            self.session.borrow_mut().push_console_entry(ConsoleEntry::error(
                format!("Built-in editor declarations are unavailable: {fallback_error}"),
                "editor",
            ));
            *self.managed_editor.borrow_mut() = Default::default();
            *self.extension_invocations.borrow_mut() = Default::default();
            *self.linked_declarations.borrow_mut() = None;
            self.managed_declaration_revision.set(0);
            self.managed_declarations_rejected.set(false);
            self.managed_declarations_surface_refresh_due.set(false);
            *self.extension_windows.borrow_mut() = Default::default();
            self.viewport_overlays.borrow_mut().reset_session();
            if self.extensions_active.replace(false) {
                self.shutdown_managed_session();
            }
            self.stop_native_plugins();
            self.session.borrow_mut().publish_snapshot();
        }
    }

    fn extension_reload_blocked(&self) -> bool {
        self.background.is_building()
            || self.editor_events.build_pending()
            || self.agentic_pumping.get()
            || self.agentic_jobs.borrow().handlers_pending()
    }

    pub(crate) fn take_pending_extension_reload(&self) -> Option<crate::builds::EditorExtensionReload> {
        if self.extension_reload_blocked() {
            return None;
        }
        self.pending_extension_reload.borrow_mut().take()
    }

    pub fn install_extensions(&self, loaded: LoadedEditorDeclarations) -> Result<(), super::ExtensionServiceError> {
        self.install_extensions_inner(loaded, false)
    }

    fn install_extensions_inner(
        &self,
        mut loaded: LoadedEditorDeclarations,
        preserve_unloaded_tabs: bool,
    ) -> Result<(), super::ExtensionServiceError> {
        if self.agentic_pumping.get() || self.agentic_jobs.borrow().handlers_pending() {
            return Err(super::ExtensionServiceError::AgenticPending);
        }
        self.add_native_commands(&mut loaded);
        self.abort_active_handle_drag_without_delivery();
        self.session
            .borrow_mut()
            .close_operation_scopes(0, "the editor extension code reloaded");
        let custom_operations = loaded
            .invocations
            .uses_coreclr()
            .then(|| Box::new(crate::managed_editor::ManagedCustomOperations) as _);
        self.session
            .borrow_mut()
            .replace_custom_operation_commands(custom_operations);
        let rust = self.installed_rust_editors(&loaded.linked_plugins);
        let result = apply_startup_component_editors(&mut self.session.borrow_mut(), &loaded, &rust);
        if !result.is_success() {
            return Err(super::ExtensionServiceError::ComponentEditors(result.message));
        }
        let linked_document = loaded.linked_document.clone();
        let declarations = loaded.document;
        apply_startup_settings_pages(&mut self.session.borrow_mut(), &declarations);
        self.apply_declared_tools_for(&declarations, &loaded.linked_plugins);
        {
            let mut dock = self.dock.borrow_mut();
            let mut panels = crate::managed_editor::presentation::managed_window_panels(&declarations);
            for id in dock.mounted_non_builtin_panels() {
                let (declaration_id, permitted) = self.extension_panel_permission(&id, &declarations);
                if !permitted {
                    if !preserve_unloaded_tabs {
                        dock.toggle_panel(&id);
                    }
                } else if id != declaration_id
                    && !panels.iter().any(|panel| panel.id == id)
                    && let Some(template) = panels.iter().find(|panel| panel.id == declaration_id).cloned()
                {
                    panels.push(acacia_editor::dock::controller::ManagedPanelDescriptor { id, ..template });
                }
            }
            dock.set_managed_panels(panels);
            dock.resolve();
        }
        self.render
            .set_extension_gizmos(crate::render_coordinator::gizmos::ExtensionGizmos::new(
                &declarations.gizmos,
                loaded.invocations.gizmos(),
                Box::new(crate::managed_editor::EditorGizmoDrawing::new(rust)),
            ));
        *self.managed_editor.borrow_mut() = declarations;
        *self.extension_invocations.borrow_mut() = loaded.invocations;
        *self.linked_declarations.borrow_mut() = linked_document;
        self.managed_declaration_revision.set(0);
        self.managed_declarations_rejected.set(false);
        self.managed_declarations_surface_refresh_due.set(false);
        for warning in loaded.window_state_warnings {
            self.session.borrow_mut().push_console_entry(ConsoleEntry::warn(
                format!("Acacia editor window state could not be loaded: {warning}"),
                "editor extensions",
            ));
        }
        self.replace_rust_editor(&loaded.linked_plugins, loaded.window_state);
        self.install_extension_hooks();
        self.install_asset_preview_providers();
        self.connect_extension_events();
        *self.extension_windows.borrow_mut() = Default::default();
        self.viewport_overlays.borrow_mut().reset_session();
        self.settings_pages.borrow_mut().reset_session();
        self.load_overlay_choices();
        self.reset_extension_tool();
        self.extensions_active.set(true);
        self.session.borrow_mut().publish_snapshot();
        Ok(())
    }

    fn extension_panel_permission(
        &self,
        id: &str,
        declarations: &crate::managed_editor::ManagedEditorDeclarations,
    ) -> (String, bool) {
        let declaration_id = self
            .extension_window_content(id)
            .map(|content| content.declaration_id)
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| {
                if declarations.windows.iter().any(|window| window.id == id) {
                    id.to_owned()
                } else {
                    id.split_once(':')
                        .map_or_else(|| id.to_owned(), |(declaration, _)| declaration.to_owned())
                }
            });
        let declaration = declarations.windows.iter().find(|window| window.id == declaration_id);
        let permitted = declaration.is_some_and(|window| {
            id == declaration_id || window.instances == acacia_script_manifest::editor::EditorWindowInstances::Multiple
        });
        (declaration_id, permitted)
    }

    fn prune_undeclared_extension_tabs(&self) {
        let declarations = self.managed_editor.borrow();
        let mut dock = self.dock.borrow_mut();
        let mut changed = false;
        for id in dock.mounted_non_builtin_panels() {
            let (_, permitted) = self.extension_panel_permission(&id, &declarations);
            if !permitted {
                dock.toggle_panel(&id);
                changed = true;
            }
        }
        if changed {
            dock.resolve();
        }
    }

    pub(super) fn apply_declared_tools_for(
        &self,
        declarations: &crate::managed_editor::ManagedEditorDeclarations,
        linked_plugins: &std::collections::BTreeSet<String>,
    ) {
        let package_icon = |icon: &str| {
            let linked = self.linked_editor.as_ref()?;
            linked.package_asset(linked_plugins, icon).ok()
        };
        apply_declared_tools(&mut self.session.borrow_mut(), declarations, &package_icon);
    }

    fn install_extension_hooks(&self) {
        let rust: Vec<_> = self
            .rust_providers()
            .into_iter()
            .filter_map(|provider| self.rust_editor(provider))
            .collect();
        let failures: Vec<_> = acacia_editor_protocol::editor_registry()
            .entries::<crate::extension_hooks::EditorExtensionHooks>()
            .iter()
            .flat_map(|hooks| {
                (hooks.install)(
                    &mut self.session.borrow_mut(),
                    &self.extension_invocations.borrow(),
                    &rust,
                )
            })
            .collect();
        self.report_rust_result(Ok(serde_json::json!(failures)));
    }

    pub fn extension_command_availability(&self, id: &str) -> Result<(), super::ExtensionServiceError> {
        if !self
            .managed_editor
            .borrow()
            .commands
            .iter()
            .any(|command| command.id == id)
        {
            return Err(super::ExtensionServiceError::CommandNotRegistered { id: id.to_owned() });
        }
        match self.extension_invocations.borrow().command(id)? {
            ExtensionProvider::CoreClr => Ok(()),
            ExtensionProvider::Native => self.native_command_available(id),
            provider => {
                if let Some(editor) = self.rust_editor(provider)
                    && editor.call("hasCommand", id.into())?.as_bool() == Some(true)
                {
                    return Ok(());
                }
                Err(super::ExtensionServiceError::MissingRustCommandHandler { id: id.to_owned() })
            }
        }
    }

    /// Whether no `[MenuItem(Validate = true)]` validator disables the
    /// command, as of the last delivery of editor events.
    pub fn extension_command_enabled(&self, id: &str) -> bool {
        self.editor_events.command_enabled(id)
    }

    pub fn execute_extension_command(self: &Rc<Self>, id: &str) -> Result<(), super::ExtensionServiceError> {
        self.extension_command_availability(id)?;
        if !self.extension_command_enabled(id) {
            return Err(super::ExtensionServiceError::CommandDisabled { id: id.to_owned() });
        }
        let asset_action = self
            .managed_editor
            .borrow()
            .asset_actions
            .iter()
            .find(|action| action.command_id.as_deref() == Some(id))
            .map(|action| (action.id.clone(), action.extensions.clone()));
        let selected_asset = asset_action.as_ref().and_then(|_| {
            let snapshot = self.session.borrow().snapshot();
            acacia_editor::presentation::assets::selected_asset(&snapshot)
                .map(|asset| (asset.id.clone(), asset.path.clone()))
        });
        if let Some((_, extensions)) = &asset_action {
            let selected_path = selected_asset.as_ref().map(|(_, path)| path.as_str());
            if !extensions.is_empty()
                && !crate::managed_editor::presentation::asset_path_matches_extensions(extensions, selected_path)
            {
                return Err(super::ExtensionServiceError::CommandDisabled { id: id.to_owned() });
            }
        }
        let result = {
            let _host = self.extension_scope();
            let provider = self.extension_invocations.borrow().command(id)?;
            match provider {
                ExtensionProvider::CoreClr => {
                    if let (Some((action_id, _)), Some((asset_id, asset_path))) = (asset_action, selected_asset) {
                        crate::managed_editor::execute_asset_action(&action_id, &asset_id, &asset_path)
                            .map_err(Into::into)
                    } else {
                        crate::managed_editor::execute_command(id).map_err(Into::into)
                    }
                }
                ExtensionProvider::Native => self.run_native_command(id),
                provider => self
                    .call_rust_editor_typed(provider, "command", id.into())
                    .map(|_| ())
                    .map_err(Into::into),
            }
        };
        self.editor_events.invalidate_menu_state();
        let windows = self.refresh_managed_windows();
        result.and(windows)
    }

    /// Invoke a declared `Create/` node entry: runs its `command_id` when the
    /// declaration carries one, otherwise spawns the preset node (applying
    /// `transform2d` / `transform3d` viewport-center placement when declared)
    /// and refreshes the editor.
    pub fn create_node_from_declaration(
        self: &Rc<Self>,
        key: &str,
    ) -> Result<acacia_editor::session::EditorCommandResult, super::ExtensionServiceError> {
        let entry = self
            .managed_editor
            .borrow()
            .node_creations
            .iter()
            .find(|entry| entry.id == key)
            .map(|entry| (entry.command_id.clone(), entry.placement.clone()));
        if let Some((Some(command), _)) = entry {
            self.execute_extension_command(&command)?;
            return Ok(acacia_editor::session::EditorCommandResult::succeeded(
                format!("Executed node creation command '{command}'."),
                "world nodes",
                Vec::new(),
            ));
        }
        let viewport_focus = entry
            .as_ref()
            .filter(|(_, placement)| matches!(placement.as_str(), "transform2d" | "transform3d"))
            .map(|_| self.render.viewport_center_drop_position());
        let mut session = self.session.borrow_mut();
        let result = crate::managed_editor::create_node_from_declaration(
            &mut session,
            &self.managed_editor.borrow(),
            key,
            viewport_focus,
        );
        self.render.refresh_editor(&mut session, &result.refresh_hints);
        Ok(result)
    }

    /// Run a route in the C# editor code. The windows it opened, closed or
    /// changed show at the next [`Self::deliver_editor_events`].
    pub(crate) fn dispatch_managed_route(
        &self,
        request: &acacia_editor_protocol::EditorHostRequest,
    ) -> acacia_editor_protocol::EditorHostResponse {
        self.dispatch_managed_route_inner(request, true)
    }

    /// Run a package route in the C# editor code without marking menus or
    /// windows stale; writes still mark them through session events or the
    /// managed write hook.
    pub(crate) fn dispatch_package_managed_route(
        &self,
        request: &acacia_editor_protocol::EditorHostRequest,
    ) -> acacia_editor_protocol::EditorHostResponse {
        self.dispatch_managed_route_inner(request, false)
    }

    fn dispatch_managed_route_inner(
        &self,
        request: &acacia_editor_protocol::EditorHostRequest,
        mark_dirty: bool,
    ) -> acacia_editor_protocol::EditorHostResponse {
        use acacia_editor_protocol::{EditorHostErrorKind, EditorHostResponse};
        if !self.uses_managed_extensions() {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("C# editor code serves '{}', and none is loaded", request.api),
            );
        }
        let depth = self.session.borrow().operation_scope_depth();
        let response = acacia_editor_protocol::encode_request(request)
            .map_err(|error| error.to_string())
            .and_then(|request| {
                crate::managed_editor::invoke_startup_json("DispatchStartupRoute", &request)
                    .map_err(|error| error.to_string())
            });
        self.session
            .borrow_mut()
            .close_operation_scopes(depth, "the editor extension code returned");
        if mark_dirty {
            self.editor_events.invalidate_menu_state();
            self.window_refresh_due.set(true);
        }
        response.unwrap_or_else(|error| EditorHostResponse::error(EditorHostErrorKind::HostFailure, error))
    }

    /// Run the C# editor code's work that is due this tick, in the host
    /// scope: its delayed calls, its update handlers and the awaits that
    /// resumed since the last one, on the session thread that owns the code.
    /// Returns whether the session changed: a route the code called, a
    /// C#-served write signal, or the tick failing. Beside it comes what the
    /// tick left behind, which is nothing when no C# code is loaded or the
    /// tick failed.
    pub(crate) fn tick_editor_code(self: &Rc<Self>) -> (bool, EditorCodeTick) {
        if !self.uses_managed_extensions() {
            return (false, EditorCodeTick::default());
        }
        let dispatches = self.route_dispatches.get();
        let tick = {
            let _scope = self.extension_scope();
            crate::managed_editor::tick_session()
        };
        let managed_refresh = self.take_managed_refresh();
        match tick {
            Ok(tick) => {
                let routed = self.route_dispatches.get() != dispatches;
                if tick.ran || routed {
                    self.editor_events.invalidate_menu_state();
                    self.window_refresh_due.set(true);
                }
                (routed || managed_refresh, tick)
            }
            Err(error) => {
                self.session.borrow_mut().push_console_entry(ConsoleEntry::error(
                    format!("Editor code could not resume: {error}"),
                    "editor extensions",
                ));
                (true, EditorCodeTick::default())
            }
        }
    }

    pub fn shutdown_with_host(self: &Rc<Self>) {
        let _host = self.extension_scope();
        self.shutdown();
    }

    pub(super) fn shutdown_extensions(&self) {
        self.abort_active_handle_drag_without_delivery();
        let metrics = crate::render_coordinator::tick::EditorSurfaceMetrics {
            world: None,
            asset_preview: None,
            game_view: None,
        };
        self.agentic_jobs.borrow_mut().cancel_all();
        crate::agentic::jobs::pump(self, metrics);
        self.agentic_jobs.borrow_mut().abandon_all();
        crate::agentic::jobs::pump(self, metrics);
        self.retire_asset_previews();
        self.render.set_extension_gizmos(None);
        self.editor_events.disconnect();
        for provider in ExtensionProvider::CODE_STOP_ORDER {
            match provider {
                ExtensionProvider::Linked => {
                    self.shutdown_rust_editor();
                    self.rust_window_reload.borrow_mut().clear();
                }
                ExtensionProvider::CoreClr => {
                    // The managed session deactivates its shown page as it stops.
                    self.settings_pages.borrow_mut().reset_session();
                    self.session.borrow_mut().replace_custom_operation_commands(None);
                    if self.extensions_active.replace(false) && self.extension_invocations.borrow().uses_coreclr() {
                        self.shutdown_managed_session();
                    }
                }
                ExtensionProvider::Native => {}
            }
        }
        self.stop_native_plugins();
    }

    fn shutdown_managed_session(&self) {
        if let Err(error) = crate::managed_editor::shutdown_startup_session() {
            self.session.borrow_mut().push_console_entry(ConsoleEntry::error(
                format!("Editor extension shutdown failed: {error}"),
                "editor extensions",
            ));
        }
    }
}

#[cfg(test)]
#[path = "../tests/editor_services/extensions.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/editor_services/undo_commands.rs"]
mod undo_commands;
