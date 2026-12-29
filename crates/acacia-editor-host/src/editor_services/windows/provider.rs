use super::super::ExtensionServiceError;
use super::*;
use crate::managed_editor::{ExtensionInvocations, ManagedWindowSnapshot};
use serde_json::{Value, json};

impl EditorServices {
    pub(super) fn window_operation(&self, id: &str, operation: &str) -> Result<(), ExtensionServiceError> {
        match self.extension_window_provider(id)? {
            ExtensionProvider::CoreClr => {
                match operation {
                    "open" => managed_editor::open_window(id)?,
                    "close" => managed_editor::close_window(id)?,
                    "retire" => managed_editor::retire_window(id)?,
                    _ => return Err(ExtensionServiceError::UnknownWindowOperation),
                }
                Ok(())
            }
            provider => {
                if self.rust_editor(provider).is_none() {
                    return Err(ExtensionServiceError::MissingRustWindowHandler { id: id.to_owned() });
                }
                let operation = match operation {
                    "open" => "windowOpen",
                    "close" => "windowClose",
                    "retire" => "windowRetire",
                    _ => return Err(ExtensionServiceError::UnknownWindowOperation),
                };
                self.call_rust_editor_typed(provider, operation, id.into())?;
                Ok(())
            }
        }
    }
    pub(super) fn provider_window_asset_opened(
        &self,
        id: &str,
        asset: &str,
        path: &str,
    ) -> Result<(), ExtensionServiceError> {
        match self.extension_window_provider(id)? {
            ExtensionProvider::CoreClr => Ok(managed_editor::window_asset_opened(id, asset, path)?),
            provider => {
                self.call_rust_editor_typed(
                    provider,
                    "windowAssetOpened",
                    json!({"id": id, "asset": asset, "path": path}),
                )?;
                Ok(())
            }
        }
    }
    pub(super) fn complete_provider_window_close(
        &self,
        prompt: &WindowClosePrompt,
        decision: crate::document_workflow::SaveDecision,
    ) -> Result<(), ExtensionServiceError> {
        match self.extension_window_provider(&prompt.id)? {
            ExtensionProvider::CoreClr => Ok(managed_editor::complete_window_close(prompt, decision)?),
            provider => {
                use crate::document_workflow::SaveDecision;
                let decision = match decision {
                    SaveDecision::Save => "save",
                    SaveDecision::Discard => "discard",
                    SaveDecision::Cancel => "cancel",
                };
                self.call_rust_editor_typed(provider, "windowCompleteClose", json!({"id": prompt.id, "instance": prompt.instance, "request": prompt.request, "decision": decision}))?;
                Ok(())
            }
        }
    }
    pub(super) fn update_provider_windows(&self, now: f64) -> Result<bool, ExtensionServiceError> {
        let mut updated = false;
        for provider in self.extension_providers() {
            updated |= match provider {
                ExtensionProvider::CoreClr => managed_editor::update_windows(now)?,
                provider => self
                    .call_rust_editor_typed(provider, "windowUpdate", json!(now))?
                    .as_bool()
                    .ok_or(ExtensionServiceError::InvalidRustWindowUpdate)?,
            };
        }
        Ok(updated)
    }
    pub(super) fn focus_provider_windows(
        &self,
        previous: Option<&str>,
        current: Option<&str>,
    ) -> Result<(), ExtensionServiceError> {
        for provider in self.extension_providers() {
            let owns = |id: &&str| self.extension_window_provider(id).ok() == Some(provider);
            let previous = previous.filter(owns);
            let current = current.filter(owns);
            match provider {
                ExtensionProvider::CoreClr => managed_editor::focus_window(previous, current)?,
                provider => {
                    self.call_rust_editor_typed(
                        provider,
                        "windowFocus",
                        json!({"previous": previous, "current": current}),
                    )?;
                }
            }
        }
        Ok(())
    }
    pub(super) fn visibility_provider_windows(&self, ids: &[String]) -> Result<(), ExtensionServiceError> {
        for provider in self.extension_providers() {
            let ids: Vec<_> = ids
                .iter()
                .filter(|id| self.extension_window_provider(id).ok() == Some(provider))
                .cloned()
                .collect();
            match provider {
                ExtensionProvider::CoreClr => managed_editor::set_window_visibility(&ids)?,
                provider => {
                    self.call_rust_editor_typed(provider, "windowVisibility", json!(ids))?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn present_extension_windows(
        self: &Rc<Self>,
        canvases: &BTreeMap<String, acacia_core::Entity>,
    ) -> Result<(), ExtensionServiceError> {
        let _scope = self.extension_scope();
        for provider in self.extension_providers() {
            let canvases: BTreeMap<_, _> = canvases
                .iter()
                .filter(|(id, _)| {
                    self.extension_window_provider(id)
                        .ok()
                        .or_else(|| self.extension_component_gui_provider(id).ok())
                        == Some(provider)
                })
                .map(|(id, canvas)| (id.clone(), *canvas))
                .collect();
            if canvases.is_empty() && provider != ExtensionProvider::CoreClr {
                continue;
            }
            match provider {
                ExtensionProvider::CoreClr => managed_editor::present_windows(&canvases)?,
                provider => {
                    let inspector_canvases: BTreeMap<_, _> = canvases
                        .iter()
                        .filter(|(id, _)| self.extension_component_gui_provider(id) == Ok(provider))
                        .map(|(id, canvas)| (id.clone(), *canvas))
                        .collect();
                    self.call_rust_editor_typed(provider, "windowPresent", serde_json::to_value(canvases)?)?;
                    self.call_rust_editor_typed(
                        provider,
                        "inspectorPresent",
                        serde_json::to_value(inspector_canvases)?,
                    )?;
                    self.report_rust_result(self.call_rust_editor(provider, "inspectorFailures", Value::Null));
                }
            }
        }
        self.sync_component_editor_guis();
        self.refresh_managed_windows()
    }

    pub(super) fn fetch_provider_window_snapshots(
        &self,
    ) -> Result<Vec<(ExtensionProvider, ManagedWindowSnapshot)>, ExtensionServiceError> {
        let mut snapshots = Vec::new();
        for provider in self.extension_providers() {
            let snapshot = match provider {
                ExtensionProvider::CoreClr => managed_editor::window_snapshot()?,
                provider => serde_json::from_value::<ManagedWindowSnapshot>(self.call_rust_editor_typed(
                    provider,
                    "windowSnapshot",
                    Value::Null,
                )?)?,
            };
            snapshots.push((provider, snapshot));
        }
        Ok(snapshots)
    }

    pub(super) fn merge_provider_window_snapshots(
        &self,
        snapshots: Vec<(ExtensionProvider, ManagedWindowSnapshot)>,
        invocations: &mut ExtensionInvocations,
    ) -> Result<ManagedWindowSnapshot, ExtensionServiceError> {
        let mut merged = ManagedWindowSnapshot::default();
        for (provider, snapshot) in snapshots {
            invocations.register_windows(&snapshot.registered, provider)?;
            for (id, content) in snapshot.open {
                if invocations.window(&content.declaration_id)? != provider
                    || invocations.window(&id).is_ok_and(|owner| owner != provider)
                {
                    return Err(ExtensionServiceError::WindowOwnedByAnotherProvider { id });
                }
                if merged.open.insert(id.clone(), content).is_some() {
                    return Err(ExtensionServiceError::DuplicateOpenWindow { id });
                }
            }
            merged.registered.extend(snapshot.registered);
            merged.close_prompts.extend(snapshot.close_prompts);
            for failure in snapshot.failures {
                self.report_window_error(failure);
            }
        }
        Ok(merged)
    }
}
