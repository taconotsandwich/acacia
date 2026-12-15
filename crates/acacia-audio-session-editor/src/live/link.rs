//! The session's one connection to the Play inspection host, shared across
//! audio editor panels: it follows PlayModeChanged, throttles `"acacia.audio"`
//! captures, and clears when Play returns to Edit.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use acacia_audio::{
    AUDIO_INSPECTION_DOMAIN, AudioLiveEdit, AudioLiveEditResult, decode_audio_command_records,
    decode_audio_inspection_record, encode_scoped_audio_edit, is_stale_audio_runtime_error,
};
use acacia_editor_protocol::routes::api;
use acacia_editor_rs::{EditorContext, EditorEventKind, Value, json};
use acacia_inspection::{GraphRevision, InspectionIdentity, InspectionRecord, PlaySessionId};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use uuid::Uuid;

use super::client::{LiveCommandId, LiveCommandState, LiveObservation, LiveOptions, LiveStatus, MIN_INSPECT_EVERY};

const MAX_ANSWERED: usize = 256;

thread_local! {
    static SHARED: RefCell<Weak<LinkState>> = const { RefCell::new(Weak::new()) };
}

#[derive(Default)]
struct LinkInner {
    playing: bool,
    session: Option<PlaySessionId>,
    status: Option<LiveStatus>,
    observation: Option<Arc<LiveObservation>>,
    sequence: u64,
    last_inspect_at: Option<Instant>,
    commands: VecDeque<(LiveCommandId, LiveCommandState)>,
    accepted_waiting_capture: Vec<(LiveCommandId, AudioLiveEditResult)>,
}

impl LinkInner {
    fn reset_play(&mut self, playing: bool) {
        self.playing = playing;
        self.session = None;
        self.status = playing.then_some(LiveStatus::Connecting);
        self.observation = None;
        self.last_inspect_at = None;
        self.commands.clear();
        self.accepted_waiting_capture.clear();
    }

    fn forget_old_answers(&mut self) {
        let answered = self.commands.iter().filter(|(_, state)| !state.is_pending()).count();
        let mut excess = answered.saturating_sub(MAX_ANSWERED);
        self.commands.retain(|(_, state)| {
            let forget = excess > 0 && !state.is_pending();
            excess -= usize::from(forget);
            !forget
        });
    }
}

struct LinkState {
    inner: RefCell<LinkInner>,
    subscription: Cell<Option<u64>>,
}

impl LinkState {
    fn follow(&self, state: Option<&str>) {
        let playing = state != Some("Edit");
        let mut inner = self.inner.borrow_mut();
        if !playing {
            inner.reset_play(false);
        } else if !inner.playing {
            inner.reset_play(true);
        }
    }
}

impl Drop for LinkState {
    fn drop(&mut self) {
        if let (Some(subscription), Ok(context)) = (self.subscription.get(), EditorContext::current()) {
            context.events.unsubscribe(subscription);
        }
    }
}

/// A handle on the session's connection. Clones and further
/// [`LiveLink::shared`] calls all reach the same one, and it closes with the
/// last of them.
#[derive(Clone)]
pub struct LiveLink {
    state: Rc<LinkState>,
}

impl LiveLink {
    /// The session's link, for use inside an editor callback.
    pub fn shared() -> Result<Self, super::LiveError> {
        if let Some(state) = SHARED.with(|shared| shared.borrow().upgrade()) {
            return Ok(Self { state });
        }
        let context = EditorContext::current().map_err(super::LiveError::Editor)?;
        let _project = context.project_root().ok_or(super::LiveError::NoProjectOpen)?;
        let state = Rc::new(LinkState {
            inner: RefCell::new(LinkInner::default()),
            subscription: Cell::new(None),
        });
        let play = context
            .invoke(api::EDITOR_APPLICATION_PLAY_MODE_STATE, json!({}))
            .map_err(super::LiveError::Editor)?;
        state.follow(play.as_str());
        let weak = Rc::downgrade(&state);
        let subscription = context
            .events
            .subscribe(EditorEventKind::PlayModeChanged, move |event| {
                if let Some(state) = weak.upgrade() {
                    state.follow(event.data.get("state").and_then(|state| state.as_str()));
                }
            })
            .map_err(super::LiveError::Editor)?;
        state.subscription.set(Some(subscription));
        SHARED.with(|shared| *shared.borrow_mut() = Rc::downgrade(&state));
        Ok(Self { state })
    }

    /// Take in what the Play inspection session currently reports. Call once a frame.
    pub fn update(&self) {
        let interval = LiveOptions::default().inspect_every.max(MIN_INSPECT_EVERY);
        {
            let inner = self.state.inner.borrow();
            if !inner.playing {
                return;
            }
            if inner.last_inspect_at.is_some_and(|at| at.elapsed() < interval) {
                return;
            }
        }
        let Ok(context) = EditorContext::current() else {
            return;
        };
        let session = match self.ensure_session(&context) {
            Ok(Some(session)) => session,
            Ok(None) => {
                let mut inner = self.state.inner.borrow_mut();
                inner.last_inspect_at = Some(Instant::now());
                inner.status = Some(LiveStatus::Connecting);
                return;
            }
            Err(reason) => {
                let mut inner = self.state.inner.borrow_mut();
                inner.last_inspect_at = Some(Instant::now());
                inner.status = Some(LiveStatus::Waiting {
                    reason: Some(reason.to_string()),
                });
                return;
            }
        };

        let result = context.invoke(
            api::EDITOR_APPLICATION_PLAY_INSPECT,
            json!({
                "session": session.to_string(),
                "domain": AUDIO_INSPECTION_DOMAIN,
                "query": "",
            }),
        );
        let mut inner = self.state.inner.borrow_mut();
        inner.last_inspect_at = Some(Instant::now());
        let value = match result {
            Ok(value) => value,
            Err(reason) => {
                inner.status = Some(LiveStatus::Waiting {
                    reason: Some(reason.to_string()),
                });
                return;
            }
        };
        match parse_route_records(&value) {
            Ok(records) if records.is_empty() => {
                inner.status = Some(LiveStatus::Waiting {
                    reason: Some("Audio is not enabled in this Play session.".to_owned()),
                });
            }
            Ok(records) => match decode_audio_inspection_record(&records[0]) {
                Ok((runtime, snapshot)) => {
                    inner.sequence += 1;
                    let sequence = inner.sequence;
                    inner.observation = Some(Arc::new(LiveObservation {
                        sequence,
                        runtime,
                        received_at: Instant::now(),
                        snapshot: Box::new(snapshot),
                    }));
                    inner.status = Some(LiveStatus::Connected { runtime });
                    let promoted = std::mem::take(&mut inner.accepted_waiting_capture);
                    for (id, edit_result) in promoted {
                        if let Some((_, slot)) = inner.commands.iter_mut().find(|(known, _)| *known == id) {
                            *slot = LiveCommandState::Observed {
                                result: edit_result,
                                sequence,
                            };
                        }
                    }
                    inner.forget_old_answers();
                }
                Err(reason) => {
                    inner.status = Some(LiveStatus::Waiting {
                        reason: Some(reason.to_string()),
                    });
                }
            },
            Err(RouteUnavailable { clear_session, detail }) => {
                if clear_session {
                    inner.session = None;
                }
                inner.status = Some(LiveStatus::Waiting { reason: Some(detail) });
            }
        }
    }

    fn ensure_session(&self, context: &EditorContext) -> Result<Option<PlaySessionId>, super::LiveError> {
        if let Some(session) = self.state.inner.borrow().session {
            return Ok(Some(session));
        }
        let value = context
            .invoke(api::EDITOR_APPLICATION_PLAY_INSPECTION_SESSION, json!({}))
            .map_err(super::LiveError::Editor)?;
        let Some(raw) = value.get("session").and_then(Value::as_str) else {
            return Ok(None);
        };
        let parsed = raw
            .parse::<PlaySessionId>()
            .map_err(|err| super::LiveError::InvalidSessionId {
                raw: raw.into(),
                detail: err.to_string(),
            })?;
        self.state.inner.borrow_mut().session = Some(parsed);
        Ok(Some(parsed))
    }

    /// How the connection stands, or `None` when no game is playing.
    pub fn status(&self) -> Option<LiveStatus> {
        self.state.inner.borrow().status.clone()
    }

    /// The latest inspection of the game playing now.
    pub fn observation(&self) -> Option<Arc<LiveObservation>> {
        self.state.inner.borrow().observation.clone()
    }

    /// Send an edit against the runtime of the latest observation.
    pub fn send(&self, edit: AudioLiveEdit) -> Result<LiveCommandId, super::LiveError> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let runtime = {
            let inner = self.state.inner.borrow();
            if !inner.playing {
                return Err(super::LiveError::NotPlaying);
            }
            inner
                .observation
                .as_ref()
                .ok_or(super::LiveError::NotInspected)?
                .runtime
        };
        let context = EditorContext::current().map_err(super::LiveError::Editor)?;
        let session = self
            .ensure_session(&context)?
            .ok_or(super::LiveError::SessionUnavailable)?;
        let encoded = encode_scoped_audio_edit(runtime, &edit)?;
        let id = LiveCommandId(NEXT.fetch_add(1, Ordering::Relaxed));
        let response = context.invoke(
            api::EDITOR_APPLICATION_PLAY_INSPECTION_COMMAND,
            json!({
                "session": session.to_string(),
                "domain": AUDIO_INSPECTION_DOMAIN,
                "command": STANDARD.encode(&encoded),
            }),
        );
        let mut inner = self.state.inner.borrow_mut();
        let command_state = match response {
            Ok(value) => match parse_route_records(&value) {
                Ok(records) => match decode_audio_command_records(&records) {
                    Ok((_, _, result)) => {
                        inner.accepted_waiting_capture.push((id, result.clone()));
                        LiveCommandState::Accepted { result }
                    }
                    Err(error) => LiveCommandState::Rejected {
                        stale_runtime: false,
                        message: error.to_string(),
                    },
                },
                Err(RouteUnavailable { clear_session, detail }) => {
                    if clear_session {
                        inner.session = None;
                        LiveCommandState::Lost { reason: detail }
                    } else {
                        LiveCommandState::Rejected {
                            stale_runtime: is_stale_audio_runtime_error(&detail),
                            message: detail,
                        }
                    }
                }
            },
            Err(reason) => LiveCommandState::Lost { reason },
        };
        inner.commands.push_back((id, command_state));
        inner.forget_old_answers();
        Ok(id)
    }

    /// Where an edit has got to, or `None` once it is too old to remember.
    pub fn command(&self, id: LiveCommandId) -> Option<LiveCommandState> {
        self.state
            .inner
            .borrow()
            .commands
            .iter()
            .find(|(known, _)| *known == id)
            .map(|(_, state)| state.clone())
    }
}

struct RouteUnavailable {
    clear_session: bool,
    detail: String,
}

fn parse_route_records(value: &Value) -> Result<Vec<InspectionRecord>, RouteUnavailable> {
    let status = value.get("status").and_then(Value::as_str).unwrap_or("unavailable");
    if status != "ok" {
        let reason = value.get("reason").and_then(Value::as_str).unwrap_or("unavailable");
        let detail = value.get("detail").and_then(Value::as_str).unwrap_or(reason).to_owned();
        let clear_session = matches!(reason, "no_session" | "stale_session" | "session_ended");
        return Err(RouteUnavailable { clear_session, detail });
    }
    let Some(items) = value.get("records").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut records = Vec::with_capacity(items.len());
    for item in items {
        let entity = item
            .get("entity")
            .and_then(Value::as_str)
            .and_then(|s| s.parse::<Uuid>().ok())
            .unwrap_or_else(Uuid::nil);
        let graph = item
            .get("graph")
            .and_then(Value::as_str)
            .and_then(|s| s.parse::<Uuid>().ok());
        let revision = item.get("revision").and_then(Value::as_u64);
        let graph_revision = graph
            .zip(revision)
            .map(|(graph, revision)| GraphRevision { graph, revision });
        let execution = item.get("execution").and_then(Value::as_u64);
        let source_node = item
            .get("sourceNode")
            .and_then(Value::as_str)
            .and_then(|s| s.parse::<Uuid>().ok());
        let payload_b64 = item.get("payload").and_then(Value::as_str).unwrap_or("");
        let payload = STANDARD.decode(payload_b64).map_err(|err| RouteUnavailable {
            clear_session: false,
            detail: format!("Invalid base64 payload from inspection route: {err}"),
        })?;
        records.push(InspectionRecord {
            identity: InspectionIdentity {
                entity,
                graph_revision,
                execution,
                source_node,
            },
            payload,
        });
    }
    Ok(records)
}
