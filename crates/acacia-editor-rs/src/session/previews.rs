//! Asset preview providers: what an editor plugin implements to preview an
//! asset in the Asset Preview panel, and the session's dispatch to them.

use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

use acacia_editor_protocol::assets::{AssetPreviewAnswer, AssetPreviewRequest};
use serde_json::Value;

use super::{catch_callback, catch_panic};
use crate::{EditorSessionError, plugins::PluginScope};

/// Previews assets in the Asset Preview panel. Declare a Default-constructible
/// implementation with `#[asset_preview_provider]`. The session makes it the
/// first time a preview is opened and drops it as the session stops.
///
/// Every call runs on the editor's session thread and must not block: start
/// long work in `open` and report it from `poll`. An `Err` shows in the panel.
pub trait AssetPreviewProvider: 'static {
    /// Start previewing an asset. The editor holds one preview at a time and
    /// releases the last one first.
    fn open(
        &mut self,
        request: &AssetPreviewRequest,
    ) -> Result<AssetPreviewAnswer, Box<dyn std::error::Error + Send + Sync>>;

    /// Report how far the preview `request` has come, on each tick while it is
    /// pending.
    fn poll(&mut self, request: u64) -> Result<AssetPreviewAnswer, Box<dyn std::error::Error + Send + Sync>>;

    /// Free what the preview `request` holds. The asset changed, the panel
    /// closed, the project closed or this code is reloading. It may have failed
    /// or been released already.
    fn release(&mut self, request: u64) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;
}

#[doc(hidden)]
pub struct AssetPreviewFactory {
    pub id: &'static str,
    pub plugin: &'static str,
    pub create: fn() -> Box<dyn AssetPreviewProvider>,
}

#[acacia_script_rs::__private::linkme::distributed_slice]
#[linkme(crate = acacia_script_rs::__private::linkme)]
#[doc(hidden)]
pub static EDITOR_ASSET_PREVIEW_FACTORIES: [AssetPreviewFactory] = [..];

type Provider = Rc<RefCell<Box<dyn AssetPreviewProvider>>>;

/// The session's providers, made as they are first asked for.
#[derive(Default)]
pub(super) struct Previews(RefCell<BTreeMap<&'static str, Provider>>);

impl Previews {
    pub(super) fn call(
        &self,
        plugins: &PluginScope,
        operation: &str,
        arguments: &Value,
    ) -> Result<Value, EditorSessionError> {
        let id = arguments["provider"]
            .as_str()
            .ok_or(EditorSessionError::MissingArgument {
                name: "asset preview provider",
            })?;
        let provider = self.provider(plugins, id)?;
        catch_panic(
            || {
                let mut provider = provider.try_borrow_mut().map_err(|_| {
                    EditorSessionError::CallbackReentered {
                        kind: "asset preview provider",
                        id: id.to_owned(),
                    }
                })?;
                match operation {
                    "assetPreviewOpen" => {
                        let request =
                            serde_json::from_value(arguments.clone()).map_err(EditorSessionError::DecodeArguments)?;
                        let answer = provider
                            .open(&request)
                            .map_err(EditorSessionError::CallbackFailed)?;
                        serde_json::to_value(answer).map_err(EditorSessionError::EncodeResponse)
                    }
                    "assetPreviewPoll" => {
                        let answer = provider
                            .poll(request_of(arguments)?)
                            .map_err(EditorSessionError::CallbackFailed)?;
                        serde_json::to_value(answer).map_err(EditorSessionError::EncodeResponse)
                    }
                    "assetPreviewRelease" => {
                        provider
                            .release(request_of(arguments)?)
                            .map_err(EditorSessionError::CallbackFailed)?;
                        Ok(Value::Null)
                    }
                    _ => Err(EditorSessionError::UnknownOperation {
                        operation: operation.to_owned(),
                    }),
                }
            },
            EditorSessionError::CallbackPanicked,
        )
    }

    fn provider(&self, plugins: &PluginScope, id: &str) -> Result<Provider, EditorSessionError> {
        if let Some(provider) = self.0.borrow().get(id) {
            return Ok(Rc::clone(provider));
        }
        let mut factories = EDITOR_ASSET_PREVIEW_FACTORIES
            .iter()
            .filter(|factory| factory.id == id && plugins.admits(factory.plugin));
        let factory = factories.next().ok_or_else(|| EditorSessionError::MissingHandler {
            kind: "asset preview provider",
            id: id.to_owned(),
        })?;
        if factories.next().is_some() {
            return Err(EditorSessionError::DuplicateHandler {
                kind: "asset preview provider",
                id: id.to_owned(),
            });
        }
        let provider = Rc::new(RefCell::new(catch_panic(
            || Ok((factory.create)()),
            EditorSessionError::CallbackPanicked,
        )?));
        self.0.borrow_mut().insert(factory.id, Rc::clone(&provider));
        Ok(provider)
    }

    /// Drop the providers while the session's context is current, because
    /// dropping one runs its code.
    pub(super) fn retire(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.borrow_mut())
            .into_iter()
            .filter_map(|(id, provider)| {
                catch_callback(|| {
                    drop(provider);
                    Ok(())
                })
                .err()
                .map(|error| format!("Asset preview provider '{id}' failed to stop: {error}"))
            })
            .collect()
    }
}

fn request_of(arguments: &Value) -> Result<u64, EditorSessionError> {
    arguments["request"].as_u64().ok_or(EditorSessionError::MissingArgument {
        name: "asset preview request",
    })
}

#[cfg(test)]
#[path = "../tests/previews.rs"]
mod tests;
