use super::*;

impl EditorServices {
    pub(crate) fn refresh_managed_windows(self: &Rc<Self>) -> Result<(), String> {
        let _scope = self.extension_scope();
        let (snapshot, invocations) = self.provider_window_snapshot()?;
        for prompt in &snapshot.close_prompts {
            if !snapshot
                .open
                .get(&prompt.id)
                .is_some_and(|window| window.instance == prompt.instance)
            {
                return Err(format!(
                    "Close prompt for '{}' does not name its open window instance.",
                    prompt.id
                ));
            }
        }
        let mut declarations = self.managed_editor.borrow().clone();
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
        acacia_script_manifest::editor::validate_declarations(&declarations)
            .map_err(|error| error.to_string())?;
        *self.managed_editor.borrow_mut() = declarations;
        *self.extension_invocations.borrow_mut() = invocations;
        {
            let mut windows = self.extension_windows.borrow_mut();
            let key =
                |prompt: &WindowClosePrompt| (prompt.id.clone(), prompt.instance, prompt.request);
            let live: BTreeSet<_> = snapshot.close_prompts.iter().map(key).collect();
            windows
                .close_requests
                .retain(|request| live.contains(request));
            windows
                .close_prompts
                .retain(|prompt| live.contains(&key(prompt)));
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
        let mut dock = self.dock.borrow_mut();
        let mut panels = crate::managed_editor::presentation::managed_window_panels(
            &self.managed_editor.borrow(),
        );
        for (id, content) in &open {
            if id != &content.declaration_id {
                if let Some(template) = panels
                    .iter()
                    .find(|panel| panel.id == content.declaration_id)
                    .cloned()
                {
                    panels.push(acacia_editor::dock::controller::ManagedPanelDescriptor {
                        id: id.clone(),
                        ..template
                    });
                }
            }
        }
        dock.set_managed_panels(panels);
        for id in open.keys() {
            if !dock.is_panel_mounted(id) && self.extension_window_provider(id).is_ok() {
                dock.open_or_select_panel(id);
                self.extension_windows
                    .borrow_mut()
                    .attempted
                    .insert(id.clone(), Ok(()));
            }
        }
        for id in previous.keys().filter(|id| !open.contains_key(*id)) {
            if dock.is_panel_mounted(id) {
                dock.toggle_panel(id);
            }
            self.extension_windows.borrow_mut().attempted.remove(id);
        }
        dock.resolve();
        Ok(())
    }
}
