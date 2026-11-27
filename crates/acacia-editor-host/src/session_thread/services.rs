use std::sync::mpsc::{self, Receiver, Sender};
use std::task::Waker;

use acacia_editor_protocol::EditorHostResponse;

use super::{SessionHandle, SessionReply};
use crate::editor_services::EditorServices;

impl SessionHandle {
    pub fn query_services<T, F>(&self, job: F) -> Option<T>
    where
        F: FnOnce(&std::rc::Rc<EditorServices>) -> T + Send + 'static,
        T: Send + 'static,
    {
        let (produced, values) = mpsc::channel();
        self.run_state(move |state| {
            if let Some(services) = state.services() {
                let _ = produced.send(job(services));
            }
            EditorHostResponse::success(None)
        });
        values.try_recv().ok()
    }

    /// Execute a frontend operation with services confined to their owning thread.
    pub fn with_services<T, F>(&self, job: F) -> Option<T>
    where
        F: FnOnce(&std::rc::Rc<EditorServices>) -> T + Send + 'static,
        T: Send + 'static,
    {
        let (values, completed) = self.queue_services(job, Waker::noop().clone())?;
        completed.recv().ok()?;
        values.try_recv().ok()
    }

    /// Queue a frontend operation and wake its caller after the reply is ready.
    pub fn request_services<T, F>(&self, job: F, waker: Waker) -> Option<Receiver<T>>
    where
        F: FnOnce(&std::rc::Rc<EditorServices>) -> T + Send + 'static,
        T: Send + 'static,
    {
        self.queue_services(job, waker).map(|(values, _)| values)
    }

    fn queue_services<T, F>(
        &self,
        job: F,
        waker: Waker,
    ) -> Option<(Receiver<T>, Receiver<SessionReply>)>
    where
        F: FnOnce(&std::rc::Rc<EditorServices>) -> T + Send + 'static,
        T: Send + 'static,
    {
        let (produced, values) = mpsc::channel();
        struct Completion<T> {
            produced: Option<Sender<T>>,
            waker: Waker,
        }
        impl<T> Drop for Completion<T> {
            fn drop(&mut self) {
                drop(self.produced.take());
                self.waker.wake_by_ref();
            }
        }
        let mut completion = Completion {
            produced: Some(produced),
            waker,
        };
        let completed = self.queue_state(move |state| {
            if let Some(services) = state.services() {
                let value = job(services);
                services.session().borrow_mut().publish_snapshot();
                let _ = completion.produced.take().unwrap().send(value);
            }
            drop(completion);
            EditorHostResponse::success(None)
        })?;
        Some((values, completed))
    }
}
