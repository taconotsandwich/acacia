//! Telling what became of a queued write, once its caller has gone on.

use std::fmt::Display;

use acacia_core::Entity;
use acacia_ecs::World;

use crate::UIDocumentStore;
use crate::components::UIElement;

/// Log that the queued `operation` on `canvas`, or on an `element` of it, was
/// refused with `error` when it ran.
pub fn log_refused_write(world: &World, operation: &str, canvas: Entity, element: Option<Entity>, error: impl Display) {
    log_refused_write_for(world, None, operation, canvas, element, error);
}

/// Log that the queued `operation` on `canvas`, or on an `element` of it, was
/// refused with `error` when it ran, naming `owner` when known.
pub fn log_refused_write_for(
    world: &World,
    owner: Option<&str>,
    operation: &str,
    canvas: Entity,
    element: Option<Entity>,
    error: impl Display,
) {
    let document = world
        .get_resource::<UIDocumentStore>()
        .and_then(|store| Some(store.get(canvas)?.ui_document().source_document.clone()))
        .unwrap_or_else(|| format!("canvas {canvas:?}, which mounts no document"));
    let target = match element.map(|element| (element, world.get::<UIElement>(element))) {
        None => String::new(),
        Some((_, Some(node))) => match node.authored_id() {
            Some(id) => format!(" on <{} id=\"{id}\">", node.tag),
            None => format!(" on a <{}>", node.tag),
        },
        Some((element, None)) => format!(" on {element:?}, which is gone,"),
    };
    match owner {
        Some(owner) => tracing::error!(
            target: "acacia_ui::dom",
            "{owner}: UI write {operation}{target} in {document} failed: {error}"
        ),
        None => tracing::error!(
            target: "acacia_ui::dom",
            "UI write {operation}{target} in {document} failed: {error}"
        ),
    }
}
