use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::Instant;

use super::EditorServices;
use crate::managed_editor::{self, ExtensionProvider, ManagedWindowContent, WindowClosePrompt};

#[derive(Default)]
pub(super) struct ExtensionWindows {
    attempted: BTreeMap<String, Result<(), String>>,
    managed_open: Option<BTreeMap<String, ManagedWindowContent>>,
    visible: BTreeMap<String, u64>,
    clock_origin: Option<Instant>,
    close_requests: BTreeSet<(String, u64, u64)>,
    close_prompts: Vec<WindowClosePrompt>,
}

impl EditorServices {
    /// Failed native creation can retire a window without a user close.
    pub fn complete_floating_window(self: &Rc<Self>, panel: &str, result: Result<(), String>) {
        let failed = result.is_err();
        crate::dock_windows::complete_floating_window(
            &mut self.dock.borrow_mut(),
            &mut self.session.borrow_mut(),
            panel,
            result,
        );
        if failed
            && !self.dock.borrow().is_panel_mounted(panel)
            && self.extension_window_content(panel).is_some()
        {
            let _scope = self.extension_scope();
            if let Err(error) = managed_editor::retire_window(panel) {
                self.report_window_error(error.to_string());
            }
            if let Err(error) = self.refresh_managed_windows() {
                self.report_window_error(error);
            }
        }
    }

    pub fn take_window_close_prompts(&self) -> Vec<WindowClosePrompt> {
        std::mem::take(&mut self.extension_windows.borrow_mut().close_prompts)
    }

    /// Keep the dock placement while a managed window answers a user close.
    pub fn request_extension_window_close(self: &Rc<Self>, id: &str) -> Result<bool, String> {
        self.sync_extension_windows();
        if self.extension_window_content(id).is_none() {
            return Ok(false);
        }
        self.extension_window_provider(id)?;
        let _scope = self.extension_scope();
        managed_editor::close_window(id).map_err(|error| error.to_string())?;
        self.refresh_managed_windows()?;
        Ok(true)
    }

    /// Dialog seam: the frontend supplies an answer, with the instance and
    /// request tokens of the question it showed. A stale answer changes nothing.
    pub fn complete_window_close(
        self: &Rc<Self>,
        prompt: &WindowClosePrompt,
        decision: crate::document_workflow::SaveDecision,
    ) -> Result<(), String> {
        if !self
            .extension_window_content(&prompt.id)
            .is_some_and(|window| window.instance == prompt.instance)
        {
            return Ok(());
        }
        let _scope = self.extension_scope();
        let result = managed_editor::complete_window_close(prompt, decision)
            .map_err(|error| error.to_string());
        let refreshed = self.refresh_managed_windows();
        result.and(refreshed)
    }

    pub(crate) fn update_extension_windows(self: &Rc<Self>, now: Instant) -> bool {
        if !self.extension_invocations.borrow().uses_coreclr()
            || self.extension_windows.borrow().visible.is_empty()
        {
            return false;
        }
        let millis = {
            let mut windows = self.extension_windows.borrow_mut();
            let origin = *windows.clock_origin.get_or_insert(now);
            now.saturating_duration_since(origin).as_secs_f64() * 1000.0
        };
        let _scope = self.extension_scope();
        match managed_editor::update_windows(millis) {
            Ok(updated) => {
                if updated {
                    if let Err(error) = self.refresh_managed_windows() {
                        self.report_window_error(error);
                    }
                }
                updated
            }
            Err(error) => {
                self.report_window_error(error.to_string());
                false
            }
        }
    }

    pub fn load_window_document(
        &self,
        path: &str,
        previous: Option<(acacia_core::AssetId, u64)>,
    ) -> Result<
        Option<(
            acacia_core::AssetId,
            crate::editor_ui_documents::EditorUiDocument,
        )>,
        String,
    > {
        let root = self.project_root().ok_or("No project is open")?;
        let store =
            acacia_asset::ProjectImportStore::open(&root).map_err(|error| error.to_string())?;
        let id = store
            .registry()
            .lookup_by_path(path)
            .ok_or_else(|| format!("Editor UI document '{path}' is not in the asset registry"))?
            .id();
        let mut documents = self.editor_ui_documents().borrow_mut();
        if previous.is_some_and(|(old_id, revision)| {
            old_id == id && documents.revision(id) == Some(revision)
        }) {
            return Ok(None);
        }
        documents
            .load(&root, id)
            .map(|document| Some((id, document)))
    }

    /// What the open extension window `id` presents, as of the last time the
    /// managed host was asked; `None` while the window is not open.
    pub fn extension_window_content(&self, id: &str) -> Option<ManagedWindowContent> {
        self.extension_windows
            .borrow()
            .managed_open
            .as_ref()?
            .get(id)
            .cloned()
    }

    pub fn extension_window_error(&self, id: &str) -> Option<String> {
        self.extension_windows
            .borrow()
            .attempted
            .get(id)
            .and_then(|result| result.as_ref().err())
            .cloned()
            .or_else(|| self.extension_window_provider(id).err())
    }

    pub(crate) fn extension_window_ids(&self) -> Vec<String> {
        let mut ids: Vec<_> = self
            .managed_editor
            .borrow()
            .windows
            .iter()
            .map(|window| window.id.clone())
            .collect();
        if let Some(open) = &self.extension_windows.borrow().managed_open {
            for id in open.keys() {
                if !ids.contains(id) {
                    ids.push(id.clone());
                }
            }
        }
        ids
    }

    fn extension_window_provider(&self, id: &str) -> Result<(), String> {
        let declaration_id = self
            .extension_window_content(id)
            .map(|content| content.declaration_id)
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| id.to_owned());
        if !self
            .managed_editor
            .borrow()
            .windows
            .iter()
            .any(|window| window.id == declaration_id)
        {
            return Err(format!(
                "Editor window '{id}' is not registered in this session."
            ));
        }
        match self
            .extension_invocations
            .borrow()
            .window(&declaration_id)?
        {
            ExtensionProvider::CoreClr => Ok(()),
            ExtensionProvider::Rust => Err(format!(
                "Editor window '{id}' has Rust metadata but no executable Rust window handler."
            )),
        }
    }

    /// Whether every mounted extension panel's window was opened, or failed to
    /// open, and every other one closed, so that
    /// [`Self::sync_extension_windows`] would do nothing.
    pub(crate) fn extension_windows_settled(&self) -> bool {
        let windows = self.extension_windows.borrow();
        let mounted = self.dock.borrow().mounted_extension_panels();
        windows.managed_open.is_some()
            && windows.attempted.len() == mounted.len()
            && mounted.iter().all(|id| windows.attempted.contains_key(id))
            && windows.visible == self.visible_windows(&windows)
    }

    fn visible_windows(&self, windows: &ExtensionWindows) -> BTreeMap<String, u64> {
        let dock = self.dock.borrow();
        windows
            .managed_open
            .iter()
            .flat_map(|open| open.iter())
            .filter(|(id, _)| dock.is_panel_visible(id))
            .map(|(id, content)| (id.clone(), content.instance))
            .collect()
    }

    pub fn focus_extension_window(
        self: &Rc<Self>,
        previous: Option<&str>,
        current: Option<&str>,
    ) -> Result<(), String> {
        self.sync_extension_windows();
        if !self.extension_invocations.borrow().uses_coreclr() {
            return Ok(());
        }
        let current = current.filter(|id| self.extension_window_provider(id).is_ok());
        let _scope = self.extension_scope();
        managed_editor::focus_window(previous, current).map_err(|error| error.to_string())?;
        self.refresh_managed_windows()
    }

    /// Reconcile mounts, not tab visibility: moving a panel keeps its instance alive.
    pub fn sync_extension_windows(self: &Rc<Self>) -> bool {
        let before = self.dock.borrow().mounted_extension_panels();
        if self.extension_windows.borrow().managed_open.is_none() {
            if let Err(error) = self.refresh_managed_windows() {
                self.report_window_error(error);
                self.extension_windows.borrow_mut().managed_open = Some(BTreeMap::new());
            }
        }
        let mounted = self.dock.borrow().mounted_extension_panels();
        let removed = self
            .extension_windows
            .borrow()
            .attempted
            .keys()
            .filter(|id| !mounted.contains(id))
            .cloned()
            .collect::<Vec<_>>();
        let mut invoked = false;
        for id in removed {
            let previous = self.extension_windows.borrow_mut().attempted.remove(&id);
            if previous.is_some_and(|result| result.is_ok())
                && self.extension_window_provider(&id).is_ok()
            {
                let _scope = self.extension_scope();
                if let Err(error) = managed_editor::close_window(&id) {
                    self.report_window_error(format!(
                        "Editor window '{id}' could not close: {error}"
                    ));
                }
                invoked = true;
            }
        }
        for id in mounted {
            if self.extension_windows.borrow().attempted.contains_key(&id) {
                continue;
            }
            let result = self.extension_window_provider(&id).and_then(|_| {
                invoked = true;
                let _scope = self.extension_scope();
                managed_editor::open_window(&id).map_err(|error| error.to_string())
            });
            if let Err(error) = &result {
                self.report_window_error(format!("Editor window '{id}' could not open: {error}"));
            } else {
                // Include this mount in the next comparison even if OnEnable
                // immediately closed it. The managed instance owns that decision.
                self.extension_windows
                    .borrow_mut()
                    .managed_open
                    .get_or_insert_default()
                    .entry(id.clone())
                    .or_default();
            }
            self.extension_windows
                .borrow_mut()
                .attempted
                .insert(id, result);
        }
        if invoked {
            if let Err(error) = self.refresh_managed_windows() {
                self.report_window_error(error);
            }
        }
        let visible = self.visible_windows(&self.extension_windows.borrow());
        if self.extension_windows.borrow().visible != visible {
            self.extension_windows.borrow_mut().visible = visible.clone();
            if self.extension_invocations.borrow().uses_coreclr() {
                let ids = visible.into_keys().collect::<Vec<_>>();
                let _scope = self.extension_scope();
                if let Err(error) = managed_editor::set_window_visibility(&ids) {
                    self.report_window_error(error.to_string());
                }
                if let Err(error) = self.refresh_managed_windows() {
                    self.report_window_error(error);
                }
            }
        }
        before != self.dock.borrow().mounted_extension_panels()
    }

    pub(crate) fn refresh_managed_windows(self: &Rc<Self>) -> Result<(), String> {
        if !self.extension_invocations.borrow().uses_coreclr() {
            self.extension_windows.borrow_mut().managed_open = Some(BTreeMap::new());
            return Ok(());
        }
        let _scope = self.extension_scope();
        let snapshot = managed_editor::window_snapshot().map_err(|error| error.to_string())?;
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
        let mut invocations = self.extension_invocations.borrow().clone();
        invocations.register_managed_windows(&snapshot.registered)?;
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

    pub(super) fn report_window_error(&self, error: String) {
        self.session
            .borrow_mut()
            .push_console_entry(acacia_editor::state::ConsoleEntry::error(
                error,
                "editor windows",
            ));
    }
}
