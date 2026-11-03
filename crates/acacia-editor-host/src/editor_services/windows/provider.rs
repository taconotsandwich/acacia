use super::*;
use crate::managed_editor::{ExtensionInvocations, ManagedWindowSnapshot};
use serde_json::{Value, json};

impl EditorServices {
    fn window_providers(&self) -> Vec<ExtensionProvider> {
        let mut providers = vec![];
        if self.extension_invocations.borrow().uses_coreclr() {
            providers.push(ExtensionProvider::CoreClr);
        }
        providers.extend(self.rust_providers());
        providers
    }

    pub(super) fn window_operation(&self, id: &str, operation: &str) -> Result<(), String> {
        match self.extension_window_provider(id)? {
            ExtensionProvider::CoreClr => match operation {
                "open" => managed_editor::open_window(id),
                "close" => managed_editor::close_window(id),
                "retire" => managed_editor::retire_window(id),
                _ => return Err("Unknown editor window operation".into()),
            }
            .map_err(|error| error.to_string()),
            provider => {
                if self.rust_editor(provider).is_none() {
                    return Err(format!(
                        "Editor window '{id}' has Rust metadata but no executable Rust window handler."
                    ));
                }
                let operation = match operation {
                    "open" => "windowOpen",
                    "close" => "windowClose",
                    "retire" => "windowRetire",
                    _ => return Err("Unknown editor window operation".into()),
                };
                self.call_rust_editor(provider, operation, id.into())
                    .map(|_| ())
            }
        }
    }
    pub(super) fn provider_window_asset_opened(
        &self,
        id: &str,
        asset: &str,
        path: &str,
    ) -> Result<(), String> {
        match self.extension_window_provider(id)? {
            ExtensionProvider::CoreClr => managed_editor::window_asset_opened(id, asset, path)
                .map_err(|error| error.to_string()),
            provider => self
                .call_rust_editor(
                    provider,
                    "windowAssetOpened",
                    json!({"id": id, "asset": asset, "path": path}),
                )
                .map(|_| ()),
        }
    }
    pub(super) fn complete_provider_window_close(
        &self,
        prompt: &WindowClosePrompt,
        decision: crate::document_workflow::SaveDecision,
    ) -> Result<(), String> {
        match self.extension_window_provider(&prompt.id)? {
            ExtensionProvider::CoreClr => managed_editor::complete_window_close(prompt, decision)
                .map_err(|error| error.to_string()),
            provider => {
                use crate::document_workflow::SaveDecision;
                let decision = match decision {
                    SaveDecision::Save => "save",
                    SaveDecision::Discard => "discard",
                    SaveDecision::Cancel => "cancel",
                };
                self.call_rust_editor(provider, "windowCompleteClose", json!({"id": prompt.id, "instance": prompt.instance, "request": prompt.request, "decision": decision})).map(|_| ())
            }
        }
    }
    pub(super) fn update_provider_windows(&self, now: f64) -> Result<bool, String> {
        let mut updated = false;
        for provider in self.window_providers() {
            updated |= match provider {
                ExtensionProvider::CoreClr => {
                    managed_editor::update_windows(now).map_err(|error| error.to_string())?
                }
                provider => self
                    .call_rust_editor(provider, "windowUpdate", json!(now))?
                    .as_bool()
                    .ok_or("Invalid Rust window update result")?,
            };
        }
        Ok(updated)
    }
    pub(super) fn focus_provider_windows(
        &self,
        previous: Option<&str>,
        current: Option<&str>,
    ) -> Result<(), String> {
        for provider in self.window_providers() {
            let owns = |id: &&str| self.extension_window_provider(id) == Ok(provider);
            let previous = previous.filter(owns);
            let current = current.filter(owns);
            match provider {
                ExtensionProvider::CoreClr => managed_editor::focus_window(previous, current)
                    .map_err(|error| error.to_string())?,
                provider => {
                    self.call_rust_editor(
                        provider,
                        "windowFocus",
                        json!({"previous": previous, "current": current}),
                    )?;
                }
            }
        }
        Ok(())
    }
    pub(super) fn visibility_provider_windows(&self, ids: &[String]) -> Result<(), String> {
        for provider in self.window_providers() {
            let ids: Vec<_> = ids
                .iter()
                .filter(|id| self.extension_window_provider(id) == Ok(provider))
                .cloned()
                .collect();
            match provider {
                ExtensionProvider::CoreClr => managed_editor::set_window_visibility(&ids)
                    .map_err(|error| error.to_string())?,
                provider => {
                    self.call_rust_editor(provider, "windowVisibility", json!(ids))?;
                }
            }
        }
        Ok(())
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    pub(crate) fn present_extension_windows(
        self: &Rc<Self>,
        canvases: &BTreeMap<String, acacia_core::Entity>,
    ) -> Result<(), String> {
        let _scope = self.extension_scope();
        for provider in self.window_providers() {
            let canvases: BTreeMap<_, _> = canvases
                .iter()
                .filter(|(id, _)| {
                    self.extension_window_provider(id)
                        .or_else(|_| self.extension_component_gui_provider(id))
                        == Ok(provider)
                })
                .map(|(id, canvas)| (id.clone(), *canvas))
                .collect();
            if canvases.is_empty() {
                continue;
            }
            match provider {
                ExtensionProvider::CoreClr => {
                    managed_editor::present_windows(&canvases).map_err(|error| error.to_string())?
                }
                provider => {
                    let inspector_canvases: BTreeMap<_, _> = canvases
                        .iter()
                        .filter(|(id, _)| self.extension_component_gui_provider(id) == Ok(provider))
                        .map(|(id, canvas)| (id.clone(), *canvas))
                        .collect();
                    self.call_rust_editor(
                        provider,
                        "windowPresent",
                        serde_json::to_value(canvases).map_err(|error| error.to_string())?,
                    )?;
                    self.call_rust_editor(
                        provider,
                        "inspectorPresent",
                        serde_json::to_value(inspector_canvases)
                            .map_err(|error| error.to_string())?,
                    )?;
                    self.report_rust_result(self.call_rust_editor(
                        provider,
                        "inspectorFailures",
                        Value::Null,
                    ));
                }
            }
        }
        self.sync_component_editor_guis();
        self.refresh_managed_windows()
    }

    pub(super) fn provider_window_snapshot(
        &self,
    ) -> Result<(ManagedWindowSnapshot, ExtensionInvocations), String> {
        let mut merged = ManagedWindowSnapshot::default();
        let mut invocations = self.extension_invocations.borrow().clone();
        for provider in self.window_providers() {
            let snapshot = match provider {
                ExtensionProvider::CoreClr => {
                    managed_editor::window_snapshot().map_err(|error| error.to_string())?
                }
                provider => serde_json::from_value::<ManagedWindowSnapshot>(
                    self.call_rust_editor(provider, "windowSnapshot", Value::Null)?,
                )
                .map_err(|error| error.to_string())?,
            };
            invocations.register_windows(&snapshot.registered, provider)?;
            for (id, content) in snapshot.open {
                if invocations.window(&content.declaration_id)? != provider
                    || invocations.window(&id).is_ok_and(|owner| owner != provider)
                {
                    return Err(format!("Editor window '{id}' is owned by another provider"));
                }
                if merged.open.insert(id.clone(), content).is_some() {
                    return Err(format!("Both editor providers opened '{id}'"));
                }
            }
            merged.registered.extend(snapshot.registered);
            merged.close_prompts.extend(snapshot.close_prompts);
            for failure in snapshot.failures {
                self.report_window_error(failure);
            }
        }
        Ok((merged, invocations))
    }
}
