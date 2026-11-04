use std::rc::Rc;

use acacia_editor::presentation::preview::provider::{
    AssetPreviewBackend, AssetPreviewOutcome, AssetPreviewOwner, AssetPreviewProvider,
    AssetPreviewReply, AssetPreviewRequest, AssetPreviewTarget, AssetPreviewToken,
};
use acacia_editor::state::EditorPanelSnapshot;
use serde_json::{Value, json};

use super::EditorServices;
use crate::managed_editor::ExtensionProvider;

/// Reaches the code behind a preview provider through the extension call
/// bridge.
struct ExtensionPreviews<'a> {
    services: &'a EditorServices,
}

impl ExtensionPreviews<'_> {
    fn call(&self, provider: &str, operation: &str, arguments: Value) -> Result<Value, String> {
        let route = self
            .services
            .extension_invocations
            .borrow()
            .asset_preview_provider(provider)?;
        if route == ExtensionProvider::CoreClr {
            return call_managed(operation, arguments);
        }
        self.services.call_rust_editor(route, operation, arguments)
    }
}

/// Run a preview operation on the managed session. What a managed provider
/// threw comes back as an `error` field, so the panel shows its message and not
/// the stack trace a failing entry point reports.
fn call_managed(operation: &str, arguments: Value) -> Result<Value, String> {
    let call = json!({ "operation": operation, "arguments": arguments }).to_string();
    let reply =
        crate::managed_editor::call_asset_preview(&call).map_err(|error| error.to_string())?;
    match reply["error"].as_str() {
        Some(error) => Err(error.to_owned()),
        None => Ok(reply),
    }
}

impl AssetPreviewBackend for ExtensionPreviews<'_> {
    fn open(
        &mut self,
        provider: &str,
        token: AssetPreviewToken,
        request: &AssetPreviewRequest,
    ) -> AssetPreviewReply {
        let arguments = json!({
            "provider": provider,
            "request": token.0,
            "project": request.project,
            "asset": {
                "id": request.asset_id,
                "path": request.path,
                "kind": request.kind,
                "dataType": request.data_type,
                "revision": request.revision,
            },
        });
        reply_of(token, self.call(provider, "assetPreviewOpen", arguments))
    }

    fn poll(&mut self, provider: &str, token: AssetPreviewToken) -> AssetPreviewReply {
        let arguments = json!({ "provider": provider, "request": token.0 });
        reply_of(token, self.call(provider, "assetPreviewPoll", arguments))
    }

    fn release(&mut self, provider: &str, token: AssetPreviewToken) {
        let arguments = json!({ "provider": provider, "request": token.0 });
        if let Err(error) = self.call(provider, "assetPreviewRelease", arguments) {
            self.services.report_rust_result(Err(error));
        }
    }
}

/// A provider's answer to asking about the preview `asked`. An answer names
/// the preview it is about, which may be one released since.
fn reply_of(asked: AssetPreviewToken, answer: Result<Value, String>) -> AssetPreviewReply {
    let failed = |error: String| AssetPreviewReply {
        token: asked,
        outcome: AssetPreviewOutcome::Failed(error),
    };
    let answer = match answer {
        Ok(answer) => answer,
        Err(error) => return failed(error),
    };
    let Some(token) = answer["request"].as_u64() else {
        return failed(format!("Its answer names no request: {answer}"));
    };
    let text = |key: &str| answer[key].as_str().unwrap_or_default().to_owned();
    let outcome = match answer["status"].as_str() {
        Some("pending") => AssetPreviewOutcome::Pending,
        Some("ready") => AssetPreviewOutcome::Ready {
            detail: text("detail"),
            message: text("message"),
        },
        _ => return failed(format!("Its answer has no known status: {answer}")),
    };
    AssetPreviewReply {
        token: AssetPreviewToken(token),
        outcome,
    }
}

impl EditorServices {
    /// Have the provider preview follow the selection, the project and the
    /// Asset Preview panel, which runs the provider's code. Returns whether
    /// the panel has something new to show.
    pub(crate) fn sync_asset_preview(self: &Rc<Self>, published: &EditorPanelSnapshot) -> bool {
        if self.asset_previews.borrow().is_idle() {
            return false;
        }
        let visible = self.dock.borrow().is_asset_preview_visible();
        let target = AssetPreviewTarget::from_snapshot(published, visible);
        let _host = self.extension_scope();
        self.with_asset_previews(|owner, backend| owner.sync(&target, backend))
    }

    /// Release the provider preview and forget the providers, whose code is
    /// about to stop, so nothing opens against it.
    pub(super) fn retire_asset_previews(&self) {
        self.with_asset_previews(|owner, backend| owner.set_providers(Vec::new(), backend));
    }

    /// Take the providers the installed declarations name.
    pub(super) fn install_asset_preview_providers(&self) {
        let providers = self
            .managed_editor
            .borrow()
            .asset_preview_providers
            .iter()
            .map(|declaration| AssetPreviewProvider {
                id: declaration.id.clone(),
                display_name: declaration.display_name.clone(),
                data_types: declaration.data_types.clone(),
                extensions: declaration.extensions.clone(),
                order: declaration.order,
            })
            .collect();
        self.with_asset_previews(|owner, backend| owner.set_providers(providers, backend));
    }

    /// Run `change` on the preview owner, and give the session what the panel
    /// should show after it. The owner leaves its cell meanwhile, so provider
    /// code that reaches back into the host finds no preview and no borrow.
    fn with_asset_previews(
        &self,
        change: impl FnOnce(&mut AssetPreviewOwner, &mut ExtensionPreviews<'_>),
    ) -> bool {
        let mut owner = self.asset_previews.take();
        change(&mut owner, &mut ExtensionPreviews { services: self });
        let status = owner.status();
        *self.asset_previews.borrow_mut() = owner;
        let Ok(mut session) = self.session.try_borrow_mut() else {
            return false;
        };
        if session.presentation().asset_preview == status {
            return false;
        }
        session.presentation_mut().asset_preview = status;
        true
    }
}

#[cfg(test)]
#[path = "../tests/editor_services/asset_preview.rs"]
mod tests;
