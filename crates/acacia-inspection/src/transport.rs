//! Transport port decoupling inspection callers from where the session runs.

use std::task::Waker;

use crate::{InspectionReply, InspectionRequest, InspectionUnavailable, PlaySessionId};

/// Port for inspecting a running session regardless of where it lives
/// (in-process runtime, IPC play child, or a remote device transport).
pub trait InspectionTransport {
    /// The session currently running behind this transport, which requests must
    /// name. `None` while no inspectable session is running.
    fn session(&self) -> Option<PlaySessionId> {
        None
    }

    /// Wake `waker` when [`Self::session`] changes, after any lock guarding it
    /// is released. If a session is already running when `set_waker` is called,
    /// `waker` is woken once for it.
    fn set_waker(&self, waker: Waker) {
        let _ = waker;
    }

    /// Capture one domain's snapshot for `request.session`.
    fn capture(&mut self, request: InspectionRequest) -> InspectionReply {
        let _ = request;
        Err(InspectionUnavailable::Unsupported)
    }

    /// Deliver one domain command for `request.session` and capture the result.
    fn command(&mut self, request: InspectionRequest) -> InspectionReply {
        let _ = request;
        Err(InspectionUnavailable::Unsupported)
    }
}

impl<T: InspectionTransport + ?Sized> InspectionTransport for &mut T {
    fn session(&self) -> Option<PlaySessionId> {
        (**self).session()
    }

    fn set_waker(&self, waker: Waker) {
        (**self).set_waker(waker);
    }

    fn capture(&mut self, request: InspectionRequest) -> InspectionReply {
        (**self).capture(request)
    }

    fn command(&mut self, request: InspectionRequest) -> InspectionReply {
        (**self).command(request)
    }
}

impl<T: InspectionTransport + ?Sized> InspectionTransport for Box<T> {
    fn session(&self) -> Option<PlaySessionId> {
        (**self).session()
    }

    fn set_waker(&self, waker: Waker) {
        (**self).set_waker(waker);
    }

    fn capture(&mut self, request: InspectionRequest) -> InspectionReply {
        (**self).capture(request)
    }

    fn command(&mut self, request: InspectionRequest) -> InspectionReply {
        (**self).command(request)
    }
}

/// Forward a capture through `transport`, enforcing that any returned snapshot
/// matches `request.session`.
pub fn capture_scoped<T: InspectionTransport + ?Sized>(
    transport: &mut T,
    request: InspectionRequest,
) -> InspectionReply {
    let requested = request.session;
    transport.capture(request)?.scoped_to(requested)
}

/// Forward a command through `transport`, enforcing that any returned snapshot
/// matches `request.session`.
pub fn command_scoped<T: InspectionTransport + ?Sized>(
    transport: &mut T,
    request: InspectionRequest,
) -> InspectionReply {
    let requested = request.session;
    transport.command(request)?.scoped_to(requested)
}
