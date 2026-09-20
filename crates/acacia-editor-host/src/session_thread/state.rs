use acacia_editor::{host::EditorHost, session::EditorSession};
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse};

use crate::editor_services::EditorServices;
use crate::render_coordinator::tick::EditorSurfaceMetrics;

pub(super) enum SessionState {
    Session(EditorSession),
    Live {
        services: Box<EditorServices>,
        metrics: EditorSurfaceMetrics,
        thumbnails: crate::thumbnails::ThumbnailCache<std::sync::Arc<image::RgbaImage>>,
    },
}

impl SessionState {
    pub fn live(services: EditorServices) -> Self {
        Self::Live {
            services: Box::new(services),
            metrics: EditorSurfaceMetrics {
                world: None,
                asset_preview: None,
                game_view: None,
            },
            thumbnails: crate::thumbnails::ThumbnailCache::new(std::sync::Arc::new),
        }
    }

    pub fn with_session<T>(&mut self, job: impl FnOnce(&mut EditorSession) -> T) -> T {
        match self {
            Self::Session(session) => job(session),
            Self::Live { services, .. } => job(&mut services.session().borrow_mut()),
        }
    }

    pub fn services(&self) -> Option<&EditorServices> {
        match self {
            Self::Session(_) => None,
            Self::Live { services, .. } => Some(services),
        }
    }

    pub fn set_metrics(&mut self, next: EditorSurfaceMetrics) {
        if let Self::Live { metrics, .. } = self {
            *metrics = next;
        }
    }

    pub fn dispatch(&mut self, request: EditorHostRequest) -> EditorHostResponse {
        match self {
            Self::Session(session) => EditorHost.dispatch(session, request),
            Self::Live {
                services, metrics, ..
            } => {
                let response =
                    crate::live_routes::dispatch_request(&EditorHost, services, *metrics, &request)
                        .response;
                services.session().borrow_mut().publish_snapshot();
                response
            }
        }
    }
}
