use crate::instance::VideoSurfaceId;
use acacia_ui_mount::{UiExtensionElement, UiExtensionElements};

pub(super) fn surface_id(elements: &UiExtensionElements<'_>, element: UiExtensionElement) -> VideoSurfaceId {
    match elements.authored_id(element).ok().flatten().filter(|id| !id.is_empty()) {
        Some(id) => VideoSurfaceId::authored(element.canvas, id),
        None => VideoSurfaceId::positional(element.canvas, element.node),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AuthoredSurface {
    pub(super) src: String,
    pub(super) looping: bool,
    pub(super) autoplay: bool,
    pub(super) speed: f32,
    /// The stills the element shows when it has no picture, and whether a stop
    /// is one of the moments it has none. `None` where the markup names none,
    /// so removing the attribute changes back to the default.
    pub(super) poster: Option<String>,
    pub(super) error_poster: Option<String>,
    pub(super) poster_when_stopped: Option<bool>,
}

pub(super) fn authored_surface(elements: &UiExtensionElements<'_>, element: UiExtensionElement) -> AuthoredSurface {
    let attr = |name| elements.value(element, name).ok().flatten();
    AuthoredSurface {
        src: attr("src").unwrap_or("").to_string(),
        looping: attr("loop") == Some("true"),
        autoplay: attr("autoplay") == Some("true"),
        speed: attr("playbackrate")
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|speed| speed.is_finite())
            .unwrap_or(1.0),
        poster: attr("poster").map(str::to_owned),
        error_poster: attr("error-poster").map(str::to_owned),
        poster_when_stopped: attr("poster-when-stopped").map(|value| value == "true"),
    }
}
