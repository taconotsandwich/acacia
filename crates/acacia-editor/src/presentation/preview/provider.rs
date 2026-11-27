use std::path::Path;

use super::asset_has_preview;
use crate::presentation::assets::selected_asset;
use crate::state::{AssetEntry, EditorPanelSnapshot};

/// A declared asset preview provider, as the editor selects one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AssetPreviewProvider {
    pub id: String,
    pub display_name: String,
    /// The data types it previews. These alone select it for an asset with a
    /// data type, because all of those share the `.acaciadata` extension.
    pub data_types: Vec<String>,
    /// The source extensions it previews, for an asset with no data type.
    pub extensions: Vec<String>,
    /// The lowest order wins an asset several providers preview, then the
    /// lowest id.
    pub order: i32,
}

impl AssetPreviewProvider {
    fn previews(&self, asset: &AssetEntry) -> bool {
        match &asset.data_type_name {
            Some(data_type) => self.data_types.contains(data_type),
            None => Path::new(&asset.path)
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    self.extensions.iter().any(|declared| {
                        declared
                            .trim_start_matches('.')
                            .eq_ignore_ascii_case(extension)
                    })
                }),
        }
    }
}

/// The provider that previews `asset`. An asset the panel renders itself,
/// given whether the World View draws 3D, has none, so a provider never holds
/// resources for what it cannot show.
pub fn asset_preview_provider_for<'a>(
    providers: &'a [AssetPreviewProvider],
    asset: &AssetEntry,
    renders_3d: bool,
) -> Option<&'a AssetPreviewProvider> {
    providers
        .iter()
        .filter(|provider| provider.previews(asset))
        .min_by_key(|provider| (provider.order, provider.id.as_str()))
        .filter(|_| !asset_has_preview(asset, renders_3d))
}

/// One preview a provider opened, never reused while the owner lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AssetPreviewToken(pub u64);

/// What a provider is asked to preview. A preview lasts while this stays the
/// same, so a rename or a reimport opens a new one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPreviewRequest {
    pub project: String,
    pub asset_id: String,
    pub path: String,
    pub kind: String,
    pub data_type: Option<String>,
    pub revision: String,
}

impl AssetPreviewRequest {
    fn of(project: &str, asset: &AssetEntry) -> Self {
        Self {
            project: project.to_owned(),
            asset_id: asset.id.clone(),
            path: asset.path.clone(),
            kind: asset.kind.clone(),
            data_type: asset.data_type_name.clone(),
            revision: asset.import_action_sha256.clone(),
        }
    }
}

/// How far a preview has come.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssetPreviewOutcome {
    Pending,
    Ready { detail: String, message: String },
    Failed(String),
}

/// A provider's answer about the preview `token`. A provider working in the
/// background may answer for a preview it has since been told to release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPreviewReply {
    pub token: AssetPreviewToken,
    pub outcome: AssetPreviewOutcome,
}

/// The code behind the providers.
pub trait AssetPreviewBackend {
    fn open(
        &mut self,
        provider: &str,
        token: AssetPreviewToken,
        request: &AssetPreviewRequest,
    ) -> AssetPreviewReply;

    fn poll(&mut self, provider: &str, token: AssetPreviewToken) -> AssetPreviewReply;

    /// Free what the preview `token` holds. It may have failed, or been
    /// released already.
    fn release(&mut self, provider: &str, token: AssetPreviewToken);
}

/// What the editor shows of the provider preview of an asset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPreviewStatus {
    pub asset_id: String,
    pub provider: String,
    pub outcome: AssetPreviewOutcome,
}

impl AssetPreviewStatus {
    /// The panel's detail and message for this status.
    pub(super) fn panel_text(&self) -> (String, String) {
        let provider = &self.provider;
        match &self.outcome {
            AssetPreviewOutcome::Pending => (format!("Waiting for {provider}."), String::new()),
            AssetPreviewOutcome::Ready { detail, message } if detail.is_empty() => {
                (format!("Previewed by {provider}."), message.clone())
            }
            AssetPreviewOutcome::Ready { detail, message } => (detail.clone(), message.clone()),
            AssetPreviewOutcome::Failed(error) => (
                format!("{provider} could not preview this asset: {error}"),
                String::new(),
            ),
        }
    }
}

/// What the panel would preview now: the selected asset of the open project,
/// while the panel shows.
#[derive(Clone, Copy, Debug)]
pub struct AssetPreviewTarget<'a> {
    pub project_path: &'a str,
    pub asset: Option<&'a AssetEntry>,
    pub panel_visible: bool,
    /// Whether the World View draws 3D.
    pub renders_3d: bool,
}

impl<'a> AssetPreviewTarget<'a> {
    pub fn from_snapshot(snapshot: &'a EditorPanelSnapshot, panel_visible: bool) -> Self {
        Self {
            project_path: &snapshot.project_path,
            asset: selected_asset(snapshot),
            panel_visible,
            renders_3d: snapshot.presentation.renders_3d,
        }
    }
}

#[derive(Debug)]
struct OpenAssetPreview {
    token: AssetPreviewToken,
    provider_id: String,
    provider_name: String,
    request: AssetPreviewRequest,
    outcome: AssetPreviewOutcome,
}

/// Owns the one provider preview the editor holds. It follows the panel's
/// target, releases a preview as soon as nothing shows it, and takes an answer
/// only for the preview it holds.
#[derive(Debug, Default)]
pub struct AssetPreviewOwner {
    providers: Vec<AssetPreviewProvider>,
    last_token: u64,
    open: Option<OpenAssetPreview>,
}

impl AssetPreviewOwner {
    /// Whether no provider could run and no preview is held, as in a project
    /// that declares none.
    pub fn is_idle(&self) -> bool {
        self.providers.is_empty() && self.open.is_none()
    }

    /// What the panel shows of the held preview.
    pub fn status(&self) -> Option<AssetPreviewStatus> {
        self.open.as_ref().map(|open| AssetPreviewStatus {
            asset_id: open.request.asset_id.clone(),
            provider: open.provider_name.clone(),
            outcome: open.outcome.clone(),
        })
    }

    /// Replace the declared providers: their code is about to change, so the
    /// held preview goes first. The next sync opens from the new declarations.
    pub fn set_providers(
        &mut self,
        providers: Vec<AssetPreviewProvider>,
        backend: &mut dyn AssetPreviewBackend,
    ) {
        self.release(backend);
        self.providers = providers;
    }

    /// Follow `target`: release a preview it no longer shows, open the one it
    /// does, and ask a pending one how far it has come.
    pub fn sync(&mut self, target: &AssetPreviewTarget<'_>, backend: &mut dyn AssetPreviewBackend) {
        let wanted = target
            .asset
            .filter(|_| target.panel_visible)
            .and_then(|asset| {
                let provider =
                    asset_preview_provider_for(&self.providers, asset, target.renders_3d)?;
                Some((
                    provider.clone(),
                    AssetPreviewRequest::of(target.project_path, asset),
                ))
            });
        let held = match (&self.open, &wanted) {
            (Some(open), Some((provider, request))) => {
                open.provider_id == provider.id && open.request == *request
            }
            (None, None) => true,
            _ => false,
        };
        if !held {
            self.release(backend);
            if let Some((provider, request)) = wanted {
                self.open_preview(provider, request, backend);
            }
            return;
        }
        let pending = self
            .open
            .as_ref()
            .filter(|open| open.outcome == AssetPreviewOutcome::Pending)
            .map(|open| (open.provider_id.clone(), open.token));
        if let Some((provider, token)) = pending {
            let reply = backend.poll(&provider, token);
            self.complete(&provider, reply, backend);
        }
    }

    /// Take a provider's answer. Only the held, unfinished preview takes one:
    /// an answer for any other preview cannot replace it, and what that answer
    /// produced is released. Returns whether the answer applied.
    pub fn complete(
        &mut self,
        provider: &str,
        reply: AssetPreviewReply,
        backend: &mut dyn AssetPreviewBackend,
    ) -> bool {
        let Some(open) = self.open.as_mut().filter(|open| open.token == reply.token) else {
            backend.release(provider, reply.token);
            return false;
        };
        if open.outcome != AssetPreviewOutcome::Pending {
            return false;
        }
        open.outcome = reply.outcome;
        true
    }

    /// Release the held preview.
    pub fn release(&mut self, backend: &mut dyn AssetPreviewBackend) {
        if let Some(open) = self.open.take() {
            backend.release(&open.provider_id, open.token);
        }
    }

    fn open_preview(
        &mut self,
        provider: AssetPreviewProvider,
        request: AssetPreviewRequest,
        backend: &mut dyn AssetPreviewBackend,
    ) {
        self.last_token += 1;
        let token = AssetPreviewToken(self.last_token);
        let reply = backend.open(&provider.id, token, &request);
        self.open = Some(OpenAssetPreview {
            token,
            provider_id: provider.id.clone(),
            provider_name: provider.display_name,
            request,
            outcome: AssetPreviewOutcome::Pending,
        });
        self.complete(&provider.id, reply, backend);
    }
}
