//! The running session's side of inspection: each domain registers a provider
//! that reads the live world, and a request reaches only the provider it names,
//! only for the session it names.

use acacia_ecs::World;
use acacia_editor_play::{
    InspectionRecord, InspectionReply, InspectionRequest, InspectionSnapshot, InspectionUnavailable,
};

use super::RuntimePlayBackend;

/// One domain's way of reading the running world for a panel in the editor.
///
/// A provider reads and does not write: looking at a game must not change it.
pub trait InspectionProvider: Send {
    /// The name a request asks this domain by.
    fn domain(&self) -> &str;

    /// Capture what `query` asks of `world`. The query and the payloads of the
    /// records are in the domain's own format, for its panel alone to read.
    fn capture(&self, world: &World, query: &[u8]) -> Result<Vec<InspectionRecord>, String>;
}

impl RuntimePlayBackend {
    /// Let sessions of this backend be inspected for `provider`'s domain.
    pub fn with_inspection_provider(mut self, provider: impl InspectionProvider + 'static) -> Self {
        self.inspection_providers.push(Box::new(provider));
        self
    }

    pub(super) fn answer_inspection(&self, request: InspectionRequest) -> InspectionReply {
        let session = self
            .session
            .as_ref()
            .ok_or(InspectionUnavailable::NoSession)?;
        if request.session != session.id {
            return Err(InspectionUnavailable::StaleSession {
                requested: request.session,
                answered_by: session.id,
            });
        }
        let InspectionRequest { domain, query, .. } = request;
        let Some(provider) = self
            .inspection_providers
            .iter()
            .find(|provider| provider.domain() == domain)
        else {
            return Err(InspectionUnavailable::UnknownDomain { domain });
        };
        match provider.capture(&session.app.world, &query) {
            Ok(records) => Ok(InspectionSnapshot {
                session: session.id,
                domain,
                frame: session.frame,
                records,
            }),
            Err(detail) => Err(InspectionUnavailable::ProviderFailed { domain, detail }),
        }
    }
}
