//! Commands a frontend sends without waiting for them.
//!
//! [`SessionHandle::command`] holds its caller until the session thread has
//! run the command. That is right for a command that answers at once and
//! wrong for one that imports: creating an asset writes it and runs its
//! import, and a window whose thread waits for that stops drawing. Such a
//! command is submitted instead. It runs in its turn on the session thread
//! like any other message, its result waits in the feed, and the frontend is
//! woken once it ran, to take the result and show what changed.

use acacia_editor::session::{EditorCommandErrorKind, EditorCommandResult, EditorSession};

use super::*;

impl SessionHandle {
    /// Run an authoring command and its renderer refresh on the session
    /// thread, as [`Self::command`] does, without waiting for it. Its result
    /// arrives in [`Self::take_submitted`].
    pub fn submit<F>(&self, job: F)
    where
        F: FnOnce(&mut EditorSession) -> EditorCommandResult + Send + 'static,
    {
        self.submit_state(move |state| state.command(job));
    }

    /// [`Self::submit`] for a command that needs the services, which refreshes
    /// the renderer itself. A session without services refuses it.
    pub fn submit_services<F>(&self, job: F)
    where
        F: FnOnce(&std::rc::Rc<EditorServices>) -> EditorCommandResult + Send + 'static,
    {
        self.submit_state(move |state| {
            let result = match state.services() {
                Some(services) => job(services),
                None => EditorCommandResult::failed(
                    "The editor services are unavailable.",
                    "editor",
                    EditorCommandErrorKind::State,
                    Vec::new(),
                ),
            };
            state.with_session(|session| session.publish_snapshot());
            result
        });
    }

    fn submit_state(&self, job: impl FnOnce(&mut SessionState) -> EditorCommandResult + Send + 'static) {
        let feed = Arc::clone(&self.feed);
        self.feed.queue();
        #[cfg(feature = "test-support")]
        let observers = Arc::clone(&self.command_observers);
        let queued = self
            .commands
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(SessionMessage::Submit(Box::new(move |state| {
                let result = job(state);
                #[cfg(feature = "test-support")]
                observers
                    .lock()
                    .unwrap()
                    .retain(|observer| observer.send(result.clone()).is_ok());
                feed.submit(result);
            })));
        if queued.is_err() {
            self.feed.submit(EditorCommandResult::failed(
                SESSION_THREAD_CLOSED,
                "editor",
                EditorCommandErrorKind::State,
                Vec::new(),
            ));
        }
    }

    /// Whether a submitted command has not run yet. A frontend that must not
    /// wait for the session thread skips its reads meanwhile.
    pub fn submitting(&self) -> bool {
        self.feed.pending()
    }

    /// The results of the submitted commands that ran since the last call,
    /// oldest first.
    pub fn take_submitted(&self) -> Vec<EditorCommandResult> {
        self.feed.take_submitted()
    }
}
