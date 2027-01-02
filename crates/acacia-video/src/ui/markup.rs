use acacia_core::engine::EntityBits;
use acacia_ecs::World;
use acacia_ui_mount::{UIExtensionElement, UIExtensionElements};

use crate::instance::VideoSurfaceId;

fn dom_position(world: &World, canvas: acacia_core::Entity, target: acacia_core::Entity) -> u32 {
    let Some(root) = world
        .get::<acacia_ecs::Children>(canvas)
        .and_then(|c| c.0.first().copied())
    else {
        return target.index();
    };
    let mut stack = vec![root];
    let mut pos = 0u32;
    while let Some(node) = stack.pop() {
        if node == target {
            return pos;
        }
        pos += 1;
        if let Some(children) = world.get::<acacia_ecs::Children>(node) {
            stack.extend(children.0.iter().copied().rev());
        }
    }
    target.index()
}

pub(super) fn surface_id(
    world: &World,
    elements: &UIExtensionElements<'_>,
    element: UIExtensionElement,
) -> VideoSurfaceId {
    match elements
        .authored_id(world, element)
        .ok()
        .flatten()
        .filter(|id| !id.is_empty())
    {
        Some(id) => VideoSurfaceId::authored(element.canvas, &id),
        None => VideoSurfaceId::positional(element.canvas, dom_position(world, element.canvas, element.element)),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AuthoredSurface {
    pub(super) src: String,
    pub(super) looping: bool,
    pub(super) autoplay: bool,
    pub(super) speed: f32,
    /// The still the element shows whenever it has no picture: while a source
    /// loads, before one is named, and after a stop `poster_when_stopped` asks
    /// for.
    pub(super) poster: Option<String>,
    /// The still shown instead when the source failed, falling back to
    /// `poster` when unset, so an author who wants one image for both writes
    /// one attribute.
    pub(super) error_poster: Option<String>,
    /// Whether a stop returns the element to its poster rather than leaving
    /// the clip's first frame on it. Pausing holds the frame either way.
    pub(super) poster_when_stopped: bool,
}

pub(super) fn authored_surface(
    world: &World,
    elements: &UIExtensionElements<'_>,
    element: UIExtensionElement,
) -> AuthoredSurface {
    let attr = |name| elements.value(world, element, name).ok().flatten();
    AuthoredSurface {
        src: attr("src").unwrap_or_default(),
        looping: attr("loop").as_deref() == Some("true"),
        autoplay: attr("autoplay").as_deref() == Some("true"),
        speed: attr("playbackrate")
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|speed| speed.is_finite())
            .unwrap_or(1.0),
        poster: attr("poster"),
        error_poster: attr("error-poster"),
        poster_when_stopped: attr("poster-when-stopped").as_deref() == Some("true"),
    }
}
