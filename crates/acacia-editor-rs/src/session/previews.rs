//! Asset preview providers: what an editor plugin implements to preview an
//! asset in the Asset Preview panel, and the session's dispatch to them.

use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

use serde::Deserialize;
use serde_json::{Value, json};

use super::catch_callback;
use crate::plugins::PluginScope;

/// The asset a provider is asked to preview.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AssetPreviewAsset {
    pub id: String,
    /// The asset's path in the project.
    pub path: String,
    pub kind: String,
    /// The data type of a data asset, and `None` for a source file.
    pub data_type: Option<String>,
    /// Changes when the asset is imported again.
    pub revision: String,
}

/// One preview to open.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct AssetPreviewRequest {
    /// Names this preview in every later call and answer. It is never reused.
    pub request: u64,
    /// The open project's root directory.
    pub project: String,
    pub asset: AssetPreviewAsset,
}

/// How far a preview has come.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AssetPreviewState {
    /// Not done yet: the editor polls on every tick.
    Pending,
    /// Done: the panel shows this text. An empty `detail` shows the provider's
    /// name instead.
    Ready { detail: String, message: String },
}

/// A provider's answer about one preview. A provider working in the background
/// may name a preview it was told to release: the editor does not show that
/// one, and releases it again.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AssetPreviewAnswer {
    pub request: u64,
    pub state: AssetPreviewState,
}

impl AssetPreviewAnswer {
    pub fn pending(request: u64) -> Self {
        Self {
            request,
            state: AssetPreviewState::Pending,
        }
    }

    pub fn ready(request: u64, detail: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            request,
            state: AssetPreviewState::Ready {
                detail: detail.into(),
                message: message.into(),
            },
        }
    }

    fn to_json(&self) -> Value {
        match &self.state {
            AssetPreviewState::Pending => json!({ "request": self.request, "status": "pending" }),
            AssetPreviewState::Ready { detail, message } => json!({
                "request": self.request,
                "status": "ready",
                "detail": detail,
                "message": message,
            }),
        }
    }
}

/// Previews assets in the Asset Preview panel. Declare a Default-constructible
/// implementation with `#[asset_preview_provider]`. The session makes it the
/// first time a preview is opened and drops it as the session stops.
///
/// Every call runs on the editor's session thread and must not block: start
/// long work in `open` and report it from `poll`. An `Err` shows in the panel.
pub trait AssetPreviewProvider: 'static {
    /// Start previewing an asset. The editor holds one preview at a time and
    /// releases the last one first.
    fn open(&mut self, request: &AssetPreviewRequest) -> Result<AssetPreviewAnswer, String>;

    /// Report how far the preview `request` has come, on each tick while it is
    /// pending.
    fn poll(&mut self, request: u64) -> Result<AssetPreviewAnswer, String>;

    /// Free what the preview `request` holds. The asset changed, the panel
    /// closed, the project closed or this code is reloading. It may have failed
    /// or been released already.
    fn release(&mut self, request: u64) -> Result<(), String>;
}

#[doc(hidden)]
pub struct AssetPreviewFactory {
    pub id: &'static str,
    pub plugin: &'static str,
    pub create: fn() -> Box<dyn AssetPreviewProvider>,
}

#[acacia_script_rs::editor::linkme::distributed_slice]
#[linkme(crate = acacia_script_rs::editor::linkme)]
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
    ) -> Result<Value, String> {
        let id = arguments["provider"]
            .as_str()
            .ok_or("Missing asset preview provider")?;
        let provider = self.provider(plugins, id)?;
        catch_callback(|| {
            let mut provider = provider
                .try_borrow_mut()
                .map_err(|_| format!("Asset preview provider '{id}' is already in a callback"))?;
            match operation {
                "assetPreviewOpen" => {
                    let request = serde_json::from_value(arguments.clone())
                        .map_err(|error| format!("Invalid asset preview request: {error}"))?;
                    Ok(provider.open(&request)?.to_json())
                }
                "assetPreviewPoll" => Ok(provider.poll(request_of(arguments)?)?.to_json()),
                "assetPreviewRelease" => {
                    provider.release(request_of(arguments)?)?;
                    Ok(Value::Null)
                }
                _ => Err(format!("Unknown asset preview operation '{operation}'")),
            }
        })
    }

    fn provider(&self, plugins: &PluginScope, id: &str) -> Result<Provider, String> {
        if let Some(provider) = self.0.borrow().get(id) {
            return Ok(Rc::clone(provider));
        }
        let mut factories = EDITOR_ASSET_PREVIEW_FACTORIES
            .iter()
            .filter(|factory| factory.id == id && plugins.admits(factory.plugin));
        let factory = factories
            .next()
            .ok_or_else(|| format!("No executable Rust asset preview provider '{id}'"))?;
        if factories.next().is_some() {
            return Err(format!("More than one Rust asset preview provider '{id}'"));
        }
        let provider = Rc::new(RefCell::new(catch_callback(|| Ok((factory.create)()))?));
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

fn request_of(arguments: &Value) -> Result<u64, String> {
    arguments["request"]
        .as_u64()
        .ok_or_else(|| "Missing asset preview request".to_owned())
}

#[cfg(test)]
#[path = "../tests/previews.rs"]
mod tests;
