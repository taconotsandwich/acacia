use acacia_core::{Entity, Resource};
use acacia_ui_api::DomRect;
use acacia_ui_mount::dom::Document;
use acacia_ui_mount::engine::element_layout_rect;

use crate::presentation;

#[derive(Clone)]
pub struct ThumbnailTarget {
    pub canvas: Entity,
    pub image: Entity,
    pub container: Entity,
    pub project: String,
    pub asset: String,
}

#[derive(Default)]
pub struct EditorThumbnails {
    pub targets: Vec<ThumbnailTarget>,
}

impl Resource for EditorThumbnails {}

/// The rect of the scroll view `view` while it shows, which the images
/// drawn inside it are clipped to.
pub fn clip(doc: &Document<'_>, view: Option<Entity>) -> Option<DomRect> {
    let el = doc.get_element(view?)?;
    el.check_visibility(presentation::shown())
        .then(|| element_layout_rect(&el))
        .flatten()
}

/// Whether `container` is laid out, visible and inside `clip`, so an image
/// drawn into it would be seen.
pub fn shown(doc: &Document<'_>, clip: &DomRect, container: Entity) -> bool {
    doc.get_element(container)
        .filter(|el| el.check_visibility(presentation::shown()))
        .and_then(|el| element_layout_rect(&el))
        .is_some_and(|rect| {
            rect.width > 0.0
                && rect.height > 0.0
                && rect.x < clip.x + clip.width
                && rect.x + rect.width > clip.x
                && rect.y < clip.y + clip.height
                && rect.y + rect.height > clip.y
        })
}
