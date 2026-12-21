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
        Some(id) => VideoSurfaceId::authored(element.canvas, id),
        None => VideoSurfaceId::positional(element.canvas, dom_position(world, element.canvas, element.node)),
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

pub(super) fn authored_surface(
    world: &World,
    elements: &UIExtensionElements<'_>,
    element: UIExtensionElement,
) -> AuthoredSurface {
    let attr = |name| elements.value(world, element, name).ok().flatten();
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
