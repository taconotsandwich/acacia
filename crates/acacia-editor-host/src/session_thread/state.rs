use acacia_editor::{host::EditorHost, session::EditorSession};
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse};

use crate::editor_services::EditorServices;
use crate::render_coordinator::tick::EditorSurfaceMetrics;

use crate::presentation::SessionPresentation;

#[allow(clippy::large_enum_variant)]
pub(super) enum SessionState {
    Session(EditorSession),
    Live {
        services: std::rc::Rc<EditorServices>,
        metrics: std::rc::Rc<std::cell::Cell<EditorSurfaceMetrics>>,
        thumbnails: crate::thumbnails::ThumbnailCache<std::sync::Arc<image::RgbaImage>>,
    },
}

/// While it lives, managed code on the session thread reaches the live
/// session and presents through it.
pub(super) struct ManagedScope {
    _host: crate::managed_editor::live_host::HostScope,
}

impl SessionState {
    pub fn live(services: EditorServices) -> Self {
        Self::Live {
            services: std::rc::Rc::new(services),
            metrics: std::rc::Rc::new(std::cell::Cell::new(EditorSurfaceMetrics {
                world: None,
                asset_preview: None,
                game_view: None,
            })),
            thumbnails: crate::thumbnails::ThumbnailCache::new(std::sync::Arc::new),
        }
    }

    pub fn with_session<T>(&mut self, job: impl FnOnce(&mut EditorSession) -> T) -> T {
        match self {
            Self::Session(session) => job(session),
            Self::Live { services, .. } => job(&mut services.session().borrow_mut()),
        }
    }

    pub fn managed_scope(&self) -> Option<ManagedScope> {
        match self {
            Self::Live { services, metrics, .. } => Some(ManagedScope {
                _host: crate::managed_editor::live_host::HostScope::enter(services, metrics.clone()),
            }),
            Self::Session(_) => None,
        }
    }

    pub(super) fn presentation(&self) -> Option<&SessionPresentation> {
        match self {
            Self::Session(_) => None,
            Self::Live { services, .. } => Some(services.presentation()),
        }
    }

    /// Tell the editor code what the last tick or message changed.
    pub fn deliver_editor_events(&self) {
        if let Self::Live { services, metrics, .. } = self {
            crate::agentic::jobs::pump(services, metrics.get());
            services.deliver_editor_events();
        }
    }

    /// Have what reaches a live editor with nothing under way to wait for
    /// wake the session thread through `waker`: remote inspection session
    /// changes, what background work hears from other threads, and the work
    /// C# editor code this thread loads queues for its next tick.
    pub(super) fn set_waker(&mut self, waker: std::task::Waker) {
        match self {
            Self::Session(session) => {
                session.wake_on_remote_inspection(waker.clone());
                session.wake_on_launcher(waker);
            }
            Self::Live { services, .. } => {
                {
                    let mut session = services.session().borrow_mut();
                    session.wake_on_remote_inspection(waker.clone());
                    session.wake_on_launcher(waker.clone());
                }
                crate::managed_editor::live_host::set_session_waker(waker.clone());
                services.background().set_waker(waker);
            }
        }
    }

    pub fn agentic_pending(&self) -> bool {
        self.services()
            .is_some_and(|services| services.agentic_jobs.borrow().pending())
    }

    pub fn agentic_handlers_pending(&self) -> bool {
        self.services()
            .is_some_and(|services| services.agentic_jobs.borrow().handlers_pending())
    }

    pub fn services(&self) -> Option<&std::rc::Rc<EditorServices>> {
        match self {
            Self::Session(_) => None,
            Self::Live { services, .. } => Some(services),
        }
    }

    pub fn command(
        &mut self,
        job: impl FnOnce(&mut EditorSession) -> acacia_editor::session::EditorCommandResult,
    ) -> acacia_editor::session::EditorCommandResult {
        let result = match self {
            Self::Session(session) => job(session),
            Self::Live { services, .. } => services.command(job),
        };
        self.with_session(|session| session.publish_snapshot());
        result
    }

    pub fn set_metrics(&mut self, next: EditorSurfaceMetrics) {
        if let Self::Live { metrics, .. } = self {
            metrics.set(next);
        }
    }

    pub fn dispatch(&mut self, request: EditorHostRequest) -> EditorHostResponse {
        match self {
            Self::Session(session) => EditorHost.dispatch(session, request),
            Self::Live { services, metrics, .. } => services.dispatch(&EditorHost, metrics.get(), &request),
        }
    }
}

impl Drop for SessionState {
    fn drop(&mut self) {
        if let Some(services) = self.services() {
            services.shutdown_with_host();
        }
    }
}
