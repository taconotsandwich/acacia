//! Asking a running session what it holds, without reaching into its world.
//!
//! A panel asks through the [`PlayModeBackend`](crate::PlayModeBackend), so the
//! session may run in this process or behind a pipe. What a domain captures is
//! opaque bytes from the provider that writes them to the panel that reads them;
//! all the transport reads is who a record is about and which session it came
//! from.
//!
//! A request names the session it means and a snapshot names the session it came
//! from. Whoever owns the running world mints the id, a fresh one for every
//! `enter`, so an answer from before a restart cannot pass for one from the
//! session running now. Every way of not answering is an
//! [`InspectionUnavailable`], so a panel always gets an answer it can show.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// One play session, from its `enter` to its end. Never reused, so it also tells
/// apart the sessions of children that each count from the beginning.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Deserialize, Serialize)]
pub struct PlaySessionId(Uuid);

impl PlaySessionId {
    pub fn fresh() -> Self {
        Self(Uuid::new_v4())
    }
}

impl std::str::FromStr for PlaySessionId {
    type Err = uuid::Error;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        text.parse().map(Self)
    }
}

impl std::fmt::Display for PlaySessionId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(formatter)
    }
}

/// What a panel asks one domain of one session.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct InspectionRequest {
    pub session: PlaySessionId,
    /// The domain to ask, by the name its provider answers to.
    pub domain: String,
    /// What to capture, in the domain's own format. Opaque to the transport.
    pub query: Vec<u8>,
}

/// A graph as it was when a record's state came from it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct GraphRevision {
    pub graph: Uuid,
    pub revision: u64,
}

/// Who one record is about. Only `entity` is always known: a domain whose state
/// does not come from a graph leaves the other three empty.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct InspectionIdentity {
    /// The node the state lives on, by the id it has in the running world.
    pub entity: Uuid,
    /// The graph the state comes from, for a panel to tell whether it still
    /// shows the revision that is running.
    pub graph_revision: Option<GraphRevision>,
    /// Which run of that graph this is, numbered by the domain.
    pub execution: Option<u64>,
    /// The node of that graph the state comes from.
    pub source_node: Option<Uuid>,
}

/// One piece of a domain's state.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct InspectionRecord {
    pub identity: InspectionIdentity,
    /// The state itself, in the domain's own format. Opaque to the transport.
    pub payload: Vec<u8>,
}

/// What a domain captured of a session at one frame.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct InspectionSnapshot {
    pub session: PlaySessionId,
    pub domain: String,
    /// The frame the session had reached when it was captured.
    pub frame: u64,
    pub records: Vec<InspectionRecord>,
}

impl InspectionSnapshot {
    /// This snapshot, unless it came from a session other than `requested`.
    pub fn scoped_to(self, requested: PlaySessionId) -> InspectionReply {
        if self.session == requested {
            Ok(self)
        } else {
            Err(InspectionUnavailable::StaleSession {
                requested,
                answered_by: self.session,
            })
        }
    }
}

/// Why a request got no snapshot.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error, Deserialize, Serialize)]
pub enum InspectionUnavailable {
    #[error("this play backend does not support inspection")]
    Unsupported,
    #[error("no play session is running")]
    NoSession,
    /// The session asked about and the session that answered are not the same
    /// one. A panel that still wants an answer reads which session is running
    /// and asks again.
    #[error("play session {requested} was asked, but play session {answered_by} answered")]
    StaleSession {
        requested: PlaySessionId,
        answered_by: PlaySessionId,
    },
    /// The session's process ended or stopped answering with the request open.
    #[error("the play session ended before it answered: {detail}")]
    SessionEnded { detail: String },
    #[error("nothing in the play session answers for {domain}")]
    UnknownDomain { domain: String },
    #[error("{domain} could not answer: {detail}")]
    ProviderFailed { domain: String, detail: String },
}

/// The answer to an [`InspectionRequest`].
pub type InspectionReply = Result<InspectionSnapshot, InspectionUnavailable>;
