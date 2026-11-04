//! The session's one connection to the game it is playing, shared by everything
//! that wants one: it opens when Play starts, closes on Stop, and starts afresh
//! with the next Play. The inspection rate is bounded here once, however many
//! windows look.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use acacia_audio::AudioLiveEdit;
use acacia_editor_protocol::routes::api;
use acacia_editor_rs::{EditorContext, EditorEventKind, json};

use super::LiveStatus;
use super::client::{LiveClient, LiveCommandId, LiveCommandState, LiveObservation, LiveOptions};

thread_local! {
    static SHARED: RefCell<Weak<LinkState>> = const { RefCell::new(Weak::new()) };
}

struct LinkState {
    project: PathBuf,
    client: RefCell<Option<LiveClient>>,
    subscription: Cell<Option<u64>>,
    /// Why a connection could not start, for whoever looks next.
    failure: RefCell<Option<String>>,
}

impl LinkState {
    fn follow(&self, state: Option<&str>) {
        let playing = state != Some("Edit");
        let mut client = self.client.borrow_mut();
        if !playing {
            *client = None;
            *self.failure.borrow_mut() = None;
        } else if client.is_none() {
            match LiveClient::follow_project(&self.project, LiveOptions::default()) {
                Ok(started) => *client = Some(started),
                Err(error) => *self.failure.borrow_mut() = Some(error),
            }
        }
    }
}

impl Drop for LinkState {
    fn drop(&mut self) {
        if let (Some(subscription), Ok(context)) =
            (self.subscription.get(), EditorContext::current())
        {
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
    pub fn shared() -> Result<Self, String> {
        if let Some(state) = SHARED.with(|shared| shared.borrow().upgrade()) {
            return Ok(Self { state });
        }
        let context = EditorContext::current()?;
        let project = context
            .project_root()
            .ok_or_else(|| "No project is open.".to_owned())?
            .to_path_buf();
        let state = Rc::new(LinkState {
            project,
            client: RefCell::new(None),
            subscription: Cell::new(None),
            failure: RefCell::new(None),
        });
        let play = context.invoke(api::EDITOR_APPLICATION_PLAY_MODE_STATE, json!({}))?;
        state.follow(play.as_str());
        let weak = Rc::downgrade(&state);
        let subscription =
            context
                .events
                .subscribe(EditorEventKind::PlayModeChanged, move |event| {
                    if let Some(state) = weak.upgrade() {
                        state.follow(event.data.get("state").and_then(|state| state.as_str()));
                    }
                })?;
        state.subscription.set(Some(subscription));
        SHARED.with(|shared| *shared.borrow_mut() = Rc::downgrade(&state));
        Ok(Self { state })
    }

    /// Take in what the connection has heard. Call once a frame from anything
    /// that reads it; more often does no harm. Never waits on the game.
    pub fn update(&self) {
        if let Some(client) = self.state.client.borrow_mut().as_mut() {
            client.update();
        }
    }

    /// How the connection stands, or `None` when no game is playing.
    pub fn status(&self) -> Option<LiveStatus> {
        if let Some(failure) = self.state.failure.borrow().as_ref() {
            return Some(LiveStatus::Waiting {
                reason: Some(failure.clone()),
            });
        }
        self.state
            .client
            .borrow()
            .as_ref()
            .map(|client| client.status().clone())
    }

    /// The latest inspection of the game playing now. See
    /// [`LiveClient::observation`].
    pub fn observation(&self) -> Option<Arc<LiveObservation>> {
        self.state
            .client
            .borrow()
            .as_ref()
            .and_then(|client| client.observation().cloned())
    }

    /// See [`LiveClient::send`].
    pub fn send(&self, edit: AudioLiveEdit) -> Result<LiveCommandId, String> {
        self.state
            .client
            .borrow_mut()
            .as_mut()
            .ok_or_else(|| "No game is playing.".to_owned())?
            .send(edit)
    }

    /// See [`LiveClient::command`]. Commands from an earlier Play are gone.
    pub fn command(&self, id: LiveCommandId) -> Option<LiveCommandState> {
        self.state
            .client
            .borrow()
            .as_ref()
            .and_then(|client| client.command(id).cloned())
    }
}
