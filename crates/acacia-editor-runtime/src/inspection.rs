//! The running session's side of inspection: each domain registers a provider
//! that reads the live world, and a request reaches only the provider it names,
//! only for the session it names.

use acacia_app::App;
use acacia_binary::typed_payload;
use acacia_core::playback::{PLAYBACK_HISTORY_PAYLOAD, PlaybackHistory};
use acacia_ecs::World;
use acacia_editor_play::{GraphRevision, InspectionIdentity};
use acacia_editor_play::{
    InspectionRecord, InspectionReply, InspectionRequest, InspectionSnapshot,
    InspectionUnavailable, PlaySessionId,
};
use uuid::Uuid;

use super::RuntimePlayBackend;

pub fn identity(entity: Uuid, graph_revision: Option<GraphRevision>) -> InspectionIdentity {
    InspectionIdentity {
        entity,
        graph_revision,
        execution: None,
        source_node: None,
    }
}

pub fn history_record(history: &PlaybackHistory) -> Result<InspectionRecord, String> {
    Ok(InspectionRecord {
        identity: identity(Uuid::nil(), None),
        payload: typed_payload::encode(PLAYBACK_HISTORY_PAYLOAD, &history.entries())
            .map_err(|error| error.to_string())?,
    })
}

/// The providers a play child serves every session with. A package's domain
/// adds its own here, so carrying the package is all a child does about the
/// domain.
#[linkme::distributed_slice]
pub static INSPECTION_PROVIDERS: [fn() -> Box<dyn InspectionProvider>];

/// One domain's way of reading the running world for a panel in the editor.
///
/// Capturing reads and does not write: looking at a game must not change it. A
/// domain whose panel can also change the game takes that apart, as a command.
pub trait InspectionProvider: Send {
    /// The name a request asks this domain by.
    fn domain(&self) -> &str;

    /// Set up what `capture` will read, in a session about to start.
    fn prepare(&self, _app: &mut App) {}

    /// Capture what `query` asks of `world`. The query and the payloads of the
    /// records are in the domain's own format, for its panel alone to read.
    fn capture(&self, world: &World, query: &[u8]) -> Result<Vec<InspectionRecord>, String>;

    /// Do what `command` asks of `world`, in the domain's own format, and report
    /// what it changed. A domain takes no commands unless it says otherwise.
    fn command(&self, world: &mut World, command: &[u8]) -> Result<Vec<InspectionRecord>, String> {
        let _ = (world, command);
        Err(format!("the {} domain takes no commands", self.domain()))
    }
}

impl RuntimePlayBackend {
    /// Let sessions of this backend be inspected for `provider`'s domain.
    pub fn with_inspection_provider(mut self, provider: impl InspectionProvider + 'static) -> Self {
        self.inspection_providers.push(Box::new(provider));
        self
    }

    /// Serve every provider the image linked into [`INSPECTION_PROVIDERS`].
    pub fn with_linked_inspection_providers(mut self) -> Self {
        self.inspection_providers
            .extend(INSPECTION_PROVIDERS.iter().map(|provider| provider()));
        self
    }

    pub(super) fn answer_inspection(&self, request: InspectionRequest) -> InspectionReply {
        let session = self
            .session
            .as_ref()
            .ok_or(InspectionUnavailable::NoSession)?;
        check_session(&request, session.id)?;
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

    pub(super) fn answer_inspection_command(
        &mut self,
        request: InspectionRequest,
    ) -> InspectionReply {
        let session = self
            .session
            .as_mut()
            .ok_or(InspectionUnavailable::NoSession)?;
        check_session(&request, session.id)?;
        let InspectionRequest { domain, query, .. } = request;
        let Some(provider) = self
            .inspection_providers
            .iter()
            .find(|provider| provider.domain() == domain)
        else {
            return Err(InspectionUnavailable::UnknownDomain { domain });
        };
        match provider.command(&mut session.app.world, &query) {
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

fn check_session(
    request: &InspectionRequest,
    running: PlaySessionId,
) -> Result<(), InspectionUnavailable> {
    if request.session == running {
        return Ok(());
    }
    Err(InspectionUnavailable::StaleSession {
        requested: request.session,
        answered_by: running,
    })
}
