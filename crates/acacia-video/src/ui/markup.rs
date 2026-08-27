//! Reading a `<video>` element and writing back to it.
//!
//! The presenter's two edges with the document, kept together and away from
//! what it does in between: what the markup asks for on the way in, and the
//! attributes a game reads on the way out.

use acacia_core::Entity;
use acacia_ui::DomNode;

use crate::instance::VideoSurfaceId;
use crate::presentation::{parse_alignment, VideoFit};
use crate::session::{PlaybackSession, PlaybackState};

/// Name the surface behind a `<video>` node.
///
/// An authored `id` is what the document's author controls and what survives a
/// reorder or a hot reload, so it wins whenever the node carries one. Position
/// is the fallback, and a playback keyed that way moves with the index -- which
/// is why `VideoSurfaceId::is_stable` reports the difference rather than hiding
/// it.
pub(super) fn surface_id(entity: Entity, node: &DomNode, dom_index: u32) -> VideoSurfaceId {
    match node.id.as_deref().filter(|id| !id.is_empty()) {
        Some(id) => VideoSurfaceId::authored(entity, id),
        None => VideoSurfaceId::positional(entity, dom_index),
    }
}

pub(super) fn attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

pub(super) fn state_str(state: PlaybackState) -> &'static str {
    match state {
        PlaybackState::Stopped => "stopped",
        PlaybackState::Playing => "playing",
        PlaybackState::Paused => "paused",
    }
}

/// Set (or replace) a DOM node attribute.
pub(super) fn set_node_attr(node: &mut DomNode, key: &str, value: String) {
    if let Some(existing) = node.attributes.iter_mut().find(|(k, _)| k == key) {
        existing.1 = value;
    } else {
        node.attributes.push((key.to_string(), value));
    }
}

/// Remove a DOM node attribute, returning its value if present (one-shot reads).
pub(super) fn take_node_attr(node: &mut DomNode, key: &str) -> Option<String> {
    let pos = node.attributes.iter().position(|(k, _)| k == key)?;
    Some(node.attributes.remove(pos).1)
}

pub(super) fn clear_transport_status(node: &mut DomNode) {
    node.attributes
        .retain(|(key, _)| key != "data-position" && key != "data-duration");
}

/// What a `<video>` node's attributes ask of its session this frame.
///
/// Kept from one frame to the next so that markup is applied when the author
/// changes it rather than on every frame. Deriving `PartialEq` rather than
/// comparing `speed` by hand is deliberate: the question is whether the
/// attribute says something different, and two parses of the same text do not.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AuthoredSurface {
    pub(super) src: String,
    pub(super) looping: bool,
    pub(super) autoplay: bool,
    pub(super) speed: f32,
    pub(super) playing: Option<String>,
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

pub(super) fn authored_surface(attrs: &[(String, String)]) -> AuthoredSurface {
    AuthoredSurface {
        src: attr(attrs, "src").unwrap_or("").to_string(),
        looping: attr(attrs, "loop") == Some("true"),
        autoplay: attr(attrs, "autoplay") == Some("true"),
        speed: attr(attrs, "playback-speed")
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|speed| speed.is_finite())
            .unwrap_or(1.0),
        playing: attr(attrs, "data-playing").map(str::to_owned),
        fit: attr(attrs, "object-fit").and_then(VideoFit::from_name),
        align: attr(attrs, "object-position").and_then(parse_alignment),
        poster: attr(attrs, "poster").map(str::to_owned),
        error_poster: attr(attrs, "error-poster").map(str::to_owned),
        poster_when_stopped: attr(attrs, "poster-when-stopped").map(|value| value == "true"),
    }
}

/// Apply the `data-playing` command. What the transport does with it is
/// reported by the session's own transport events, not from here.
pub(super) fn apply_play_state(session: &mut PlaybackSession, playing_attr: Option<&str>) {
    match playing_attr {
        Some("true") => session.play(),
        Some("false") => session.pause(),
        Some("stopped") => session.stop(),
        _ => {}
    }
}
