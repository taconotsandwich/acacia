use super::*;

impl EditorServices {
    pub(crate) fn refresh_managed_windows(self: &Rc<Self>) -> Result<(), super::super::ExtensionServiceError> {
        #[cfg(test)]
        self.managed_window_refreshes
            .set(self.managed_window_refreshes.get() + 1);
        let _scope = self.extension_scope();
        let snapshots = self.fetch_provider_window_snapshots()?;
        let coreclr_revision = snapshots
            .iter()
            .find(|(provider, _)| *provider == ExtensionProvider::CoreClr)
            .map(|(_, snapshot)| snapshot.declaration_revision);
        let synced_pending = self.managed_declarations_surface_refresh_due.replace(false);
        let revision_changed =
            coreclr_revision.is_some_and(|revision| revision != self.managed_declaration_revision.get());
        let mut declarations_refreshed = synced_pending;
        let (mut declarations, mut invocations) = if revision_changed {
            match self.compose_managed_declarations() {
                Ok((declarations, invocations)) => {
                    self.managed_declarations_rejected.set(false);
                    declarations_refreshed = true;
                    (declarations, invocations)
                }
                Err(error) => {
                    self.managed_declarations_rejected.set(true);
                    self.session
                        .borrow_mut()
                        .push_console_entry(acacia_editor::state::ConsoleEntry::error(
                            format!("Runtime editor declarations were ignored: {error}"),
                            "editor extensions",
                        ));
                    self.session.borrow_mut().publish_snapshot();
                    (
                        self.managed_editor.borrow().clone(),
                        self.extension_invocations.borrow().clone(),
                    )
                }
            }
        } else {
            (
                self.managed_editor.borrow().clone(),
                self.extension_invocations.borrow().clone(),
            )
        };
        let snapshots = if self.managed_declarations_rejected.get() {
            snapshots
                .into_iter()
                .map(|(provider, mut snapshot)| {
                    if provider == ExtensionProvider::CoreClr {
                        snapshot.registered.clear();
                        snapshot.open.retain(|id, content| {
                            invocations.window(&content.declaration_id).ok() == Some(ExtensionProvider::CoreClr)
                                && !invocations
                                    .window(id)
                                    .is_ok_and(|owner| owner != ExtensionProvider::CoreClr)
                        });
                        snapshot
                            .close_prompts
                            .retain(|prompt| snapshot.open.contains_key(&prompt.id));
                    }
                    (provider, snapshot)
                })
                .collect()
        } else {
            snapshots
        };
        let snapshot = self.merge_provider_window_snapshots(snapshots, &mut invocations)?;
        for prompt in &snapshot.close_prompts {
            if !snapshot
                .open
                .get(&prompt.id)
                .is_some_and(|window| window.instance == prompt.instance)
            {
                return Err(super::super::ExtensionServiceError::InvalidClosePromptInstance { id: prompt.id.clone() });
            }
        }
        for registered in snapshot.registered {
            if let Some(existing) = declarations
                .windows
                .iter_mut()
                .find(|window| window.id == registered.id)
            {
                *existing = registered;
            } else {
                declarations.windows.push(registered);
            }
        }
        acacia_script_manifest::editor::validate_declarations(&declarations)?;
        *self.managed_editor.borrow_mut() = declarations;
        *self.extension_invocations.borrow_mut() = invocations;
        if let Some(revision) = coreclr_revision.filter(|_| revision_changed) {
            self.managed_declaration_revision.set(revision);
        }
        {
            let mut windows = self.extension_windows.borrow_mut();
            let key = |prompt: &WindowClosePrompt| (prompt.id.clone(), prompt.instance, prompt.request);
            let live: BTreeSet<_> = snapshot.close_prompts.iter().map(key).collect();
            windows.close_requests.retain(|request| live.contains(request));
            windows.close_prompts.retain(|prompt| live.contains(&key(prompt)));
            for prompt in snapshot.close_prompts {
                if windows.close_requests.insert(key(&prompt)) {
                    windows.close_prompts.push(prompt);
                }
            }
        }
        let open = snapshot.open;
        let previous = self
            .extension_windows
            .borrow_mut()
            .managed_open
            .replace(open.clone())
            .unwrap_or_default();
        {
            let mut dock = self.dock.borrow_mut();
            let mut panels = crate::managed_editor::presentation::managed_window_panels(&self.managed_editor.borrow());
            for (id, content) in &open {
                if id != &content.declaration_id
                    && let Some(template) = panels.iter().find(|panel| panel.id == content.declaration_id).cloned()
                {
                    panels.push(acacia_editor::dock::controller::ManagedPanelDescriptor {
                        id: id.clone(),
                        ..template
                    });
                }
            }
            for panel in &mut panels {
                if let Some(content) = open.get(&panel.id) {
                    apply_runtime_window_properties(panel, content);
                }
            }
            if declarations_refreshed {
                let live_ids: BTreeSet<_> = panels.iter().map(|panel| panel.id.clone()).collect();
                for id in dock.mounted_extension_panels() {
                    if !live_ids.contains(&id) {
                        dock.toggle_panel(&id);
                        self.extension_windows.borrow_mut().attempted.remove(&id);
                    }
                }
            }
            dock.set_managed_panels(panels);
            for id in open.keys() {
                if !dock.is_panel_mounted(id) && self.extension_window_provider(id).is_ok() {
                    dock.open_or_select_panel(id);
                    self.extension_windows.borrow_mut().attempted.insert(id.clone(), Ok(()));
                }
            }
            for id in previous.keys().filter(|id| !open.contains_key(*id)) {
                if dock.is_panel_mounted(id) {
                    dock.toggle_panel(id);
                }
                self.extension_windows.borrow_mut().attempted.remove(id);
            }
            dock.resolve();
        }
        if declarations_refreshed {
            let declarations = self.managed_editor.borrow().clone();
            let linked_plugins = self.linked_plugins.borrow().clone();
            self.apply_declared_tools_for(&declarations, &linked_plugins);
            self.install_asset_preview_providers();
            self.editor_events.invalidate_menu_state();
            self.sync_viewport_overlays();
            self.session.borrow_mut().publish_snapshot();
        }
        Ok(())
    }

    /// Recompose managed declarations in place when C# editor code has
    /// registered or disposed declarations since the last sync, without
    /// running a full managed window refresh.
    pub(in crate::editor_services) fn sync_managed_declarations_if_stale(&self) {
        if !self.uses_managed_extensions() {
            return;
        }
        let Ok(revision) = managed_editor::declaration_revision() else {
            return;
        };
        if revision == self.managed_declaration_revision.get() {
            return;
        }
        match self.compose_managed_declarations() {
            Ok((declarations, invocations)) => {
                self.managed_declarations_rejected.set(false);
                *self.managed_editor.borrow_mut() = declarations;
                *self.extension_invocations.borrow_mut() = invocations;
                self.managed_declaration_revision.set(revision);
                self.managed_declarations_surface_refresh_due.set(true);
            }
            Err(error) => {
                self.managed_declarations_rejected.set(true);
                self.managed_declaration_revision.set(revision);
                self.session
                    .borrow_mut()
                    .push_console_entry(acacia_editor::state::ConsoleEntry::error(
                        format!("Runtime editor declarations were ignored: {error}"),
                        "editor extensions",
                    ));
                self.session.borrow_mut().publish_snapshot();
            }
        }
    }

    fn compose_managed_declarations(
        &self,
    ) -> Result<
        (
            crate::managed_editor::ManagedEditorDeclarations,
            crate::managed_editor::ExtensionInvocations,
        ),
        super::super::ExtensionServiceError,
    > {
        let managed = managed_editor::managed_declarations()?;
        acacia_script_manifest::editor::validate_declarations(&managed)?;
        let mut composed = managed_editor::LoadedEditorDeclarations::from_provider(managed, ExtensionProvider::CoreClr);
        if let Some(linked) = self.linked_declarations.borrow().clone() {
            let mut linked_loaded =
                managed_editor::LoadedEditorDeclarations::from_provider(linked, ExtensionProvider::Linked);
            linked_loaded.linked_plugins = self.linked_plugins.borrow().clone();
            composed.append(linked_loaded, "managed editor", "package editors")?;
        }
        self.add_native_commands(&mut composed);
        Ok((composed.document, composed.invocations))
    }
}

fn apply_runtime_window_properties(
    panel: &mut acacia_editor::dock::controller::ManagedPanelDescriptor,
    content: &managed_editor::ManagedWindowContent,
) {
    if !content.title.trim().is_empty() {
        panel.title = content.title.clone();
    }
    panel.min_size = content.min_size.and_then(|[width, height]| {
        (width.is_finite() && height.is_finite() && (width > 0.0 || height > 0.0))
            .then_some([width.max(0.0), height.max(0.0)])
    });
    panel.max_size = content.max_size.and_then(|[width, height]| {
        let width = width.filter(|value| value.is_finite() && *value > 0.0);
        let height = height.filter(|value| value.is_finite() && *value > 0.0);
        (width.is_some() || height.is_some()).then_some([width, height])
    });
}
