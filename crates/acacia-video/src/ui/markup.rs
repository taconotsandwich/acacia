use crate::instance::VideoSurfaceId;
use crate::presentation::{VideoFit, parse_alignment};
use acacia_ui_mount::{UiExtensionElement, UiExtensionElements};

pub(super) fn surface_id(
    elements: &UiExtensionElements<'_>,
    element: UiExtensionElement,
) -> VideoSurfaceId {
    match elements
        .authored_id(element)
        .ok()
        .flatten()
        .filter(|id| !id.is_empty())
    {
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
    /// `None` where the markup names none, so that removing the attribute is a
    /// change back to the default rather than indistinguishable from never
    /// having written one.
    pub(super) fit: Option<VideoFit>,
    pub(super) align: Option<[f32; 2]>,
    /// The stills the element shows when it has no picture, and whether a stop
    /// is one of the moments it has none. `None` for the same reason as above.
    pub(super) poster: Option<String>,
    pub(super) error_poster: Option<String>,
    pub(super) poster_when_stopped: Option<bool>,
}

pub(super) fn authored_surface(
    elements: &UiExtensionElements<'_>,
    element: UiExtensionElement,
) -> AuthoredSurface {
    let attr = |name| elements.value(element, name).ok().flatten();
    AuthoredSurface {
        src: attr("src").unwrap_or("").to_string(),
        looping: attr("loop") == Some("true"),
        autoplay: attr("autoplay") == Some("true"),
        speed: attr("playback-speed")
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|speed| speed.is_finite())
            .unwrap_or(1.0),
        fit: attr("object-fit").and_then(VideoFit::from_name),
        align: attr("object-position").and_then(parse_alignment),
        poster: attr("poster").map(str::to_owned),
        error_poster: attr("error-poster").map(str::to_owned),
        poster_when_stopped: attr("poster-when-stopped").map(|value| value == "true"),
    }
}
