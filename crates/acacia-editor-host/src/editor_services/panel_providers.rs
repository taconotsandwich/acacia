use super::EditorServices;
use crate::managed_editor::{self, ExtensionProvider, SettingsPageState, ViewportOverlayState};
use acacia_core::engine::EntityBits;
use serde_json::{Value, json};
use std::rc::Rc;

impl EditorServices {
    pub(super) fn overlay_operation(&self, viewport: &str, open: bool) -> Result<(), String> {
        let mut failures = vec![];
        for provider in self.extension_providers() {
            let result = match provider {
                ExtensionProvider::CoreClr => if open {
                    managed_editor::open_viewport(viewport)
                } else {
                    managed_editor::close_viewport(viewport)
                }
                .map_err(|error| error.to_string()),
                provider => self
                    .call_rust_editor(
                        provider,
                        if open { "overlayOpen" } else { "overlayClose" },
                        json!(viewport),
                    )
                    .map(|_| ()),
            };
            failures.extend(result.err());
        }
        acacia_editor_protocol::join_failures(failures).map_err(|error| error.to_string())
    }
    pub(super) fn register_rust_overlays(&self) -> Result<(), String> {
        let providers = self.rust_providers();
        if providers.is_empty() {
            return Ok(());
        }
        let mut invocations = self.extension_invocations.borrow().clone();
        let mut declarations = self.managed_editor.borrow().clone();
        for provider in providers {
            let registered = serde_json::from_value::<Vec<managed_editor::EditorOverlayDeclaration>>(
                self.call_rust_editor(provider, "overlayRegistered", Value::Null)?,
            )
            .map_err(|error| error.to_string())?;
            invocations.register_overlays(&registered, provider)?;
            for overlay in registered {
                if let Some(old) = declarations.overlays.iter_mut().find(|entry| entry.id == overlay.id) {
                    *old = overlay;
                } else {
                    declarations.overlays.push(overlay);
                }
            }
        }
        declarations.overlays.sort_by(|left, right| left.id.cmp(&right.id));
        acacia_script_manifest::editor::validate_declarations(&declarations).map_err(|error| error.to_string())?;
        *self.extension_invocations.borrow_mut() = invocations;
        *self.managed_editor.borrow_mut() = declarations;
        Ok(())
    }
    pub(super) fn provider_overlay_snapshot(&self) -> Result<Vec<ViewportOverlayState>, String> {
        let mut live = vec![];
        for provider in self.extension_providers() {
            let state: Vec<ViewportOverlayState> = match provider {
                ExtensionProvider::CoreClr => managed_editor::viewport_overlays().map_err(|error| error.to_string())?,
                provider => serde_json::from_value(self.call_rust_editor(provider, "overlaySnapshot", Value::Null)?)
                    .map_err(|error| error.to_string())?,
            };
            for overlay in state {
                if self
                    .extension_invocations
                    .borrow()
                    .overlay(&overlay.id)
                    .map_err(|error| error.to_string())?
                    != provider
                {
                    return Err(format!("Editor overlay '{}' is owned by another provider", overlay.id));
                }
                live.push(overlay);
            }
        }
        self.report_panel_failures();
        Ok(live)
    }
    pub(super) fn provider_show_settings(&self, previous: Option<&str>, wanted: Option<&str>) -> Result<(), String> {
        let owner = |path: &str| {
            self.extension_invocations
                .borrow()
                .settings_page(path)
                .map_err(|error| error.to_string())
        };
        let previous_owner = previous.map(owner).transpose()?;
        let wanted_owner = wanted.map(owner).transpose()?;
        let mut failures = vec![];
        if previous_owner != wanted_owner
            && let Some(provider) = previous_owner
        {
            failures.extend(self.settings_show(provider, None).err());
        }
        if let Some(provider) = wanted_owner {
            failures.extend(self.settings_show(provider, wanted).err());
        }
        acacia_editor_protocol::join_failures(failures).map_err(|error| error.to_string())
    }
    fn settings_show(&self, provider: ExtensionProvider, path: Option<&str>) -> Result<(), String> {
        match provider {
            ExtensionProvider::CoreClr => managed_editor::show_settings_page(path).map_err(|error| error.to_string()),
            provider => self.call_rust_editor(provider, "settingsShow", json!(path)).map(|_| ()),
        }
    }
    pub(super) fn provider_settings_snapshot(&self, path: &str) -> Result<Option<SettingsPageState>, String> {
        let live = match self
            .extension_invocations
            .borrow()
            .settings_page(path)
            .map_err(|error| error.to_string())?
        {
            ExtensionProvider::CoreClr => managed_editor::settings_page().map_err(|error| error.to_string())?,
            provider => serde_json::from_value(self.call_rust_editor(provider, "settingsSnapshot", Value::Null)?)
                .map_err(|error| error.to_string())?,
        };
        self.report_panel_failures();
        Ok(live)
    }
    fn report_panel_failures(&self) {
        for provider in self.rust_providers() {
            self.report_rust_result(self.call_rust_editor(provider, "panelFailures", Value::Null));
        }
    }
    pub(crate) fn present_extension_overlays(
        self: &Rc<Self>,
        canvases: &crate::session_thread::OverlayCanvasMap,
    ) -> Result<(), String> {
        let _scope = self.extension_scope();
        let mut failures = vec![];
        for provider in self.extension_providers() {
            let canvases = canvases
                .iter()
                .map(|(viewport, overlays)| {
                    (
                        viewport.clone(),
                        overlays
                            .iter()
                            .filter(|(id, _)| self.extension_invocations.borrow().overlay(id) == Ok(provider))
                            .map(|(id, canvas)| (id.clone(), *canvas))
                            .collect(),
                    )
                })
                .collect();
            let result = match provider {
                ExtensionProvider::CoreClr => {
                    managed_editor::present_overlays(&canvases).map_err(|error| error.to_string())
                }
                provider => self
                    .call_rust_editor(
                        provider,
                        "overlayPresent",
                        serde_json::to_value(&canvases).map_err(|error| error.to_string())?,
                    )
                    .map(|_| ()),
            };
            failures.extend(result.err());
        }
        self.refresh_viewport_overlays();
        acacia_editor_protocol::join_failures(failures).map_err(|error| error.to_string())
    }
    pub(crate) fn present_extension_settings(
        self: &Rc<Self>,
        instance: u64,
        canvas: acacia_core::Entity,
    ) -> Result<(), String> {
        let Some(page) = self.settings_page().filter(|page| page.instance == instance) else {
            return Ok(());
        };
        let _scope = self.extension_scope();
        let provider = self
            .extension_invocations
            .borrow()
            .settings_page(&page.path)
            .map_err(|error| error.to_string())?;
        let result = match provider {
            ExtensionProvider::CoreClr => {
                managed_editor::present_settings_page(instance, canvas).map_err(|error| error.to_string())
            }
            provider => self
                .call_rust_editor(
                    provider,
                    "settingsPresent",
                    json!({"instance": instance, "canvas": canvas}),
                )
                .map(|_| ()),
        };
        self.refresh_settings_page();
        result
    }

    pub(crate) fn unmount_extension_settings(self: &Rc<Self>) -> Result<(), String> {
        let Some(page) = self.settings_page() else {
            return Ok(());
        };
        let _scope = self.extension_scope();
        let provider = self
            .extension_invocations
            .borrow()
            .settings_page(&page.path)
            .map_err(|error| error.to_string())?;
        if provider == ExtensionProvider::CoreClr {
            managed_editor::present_settings_page(0, acacia_core::Entity::PLACEHOLDER)
                .map_err(|error| error.to_string())?;
            self.refresh_settings_page();
        }
        Ok(())
    }
}
