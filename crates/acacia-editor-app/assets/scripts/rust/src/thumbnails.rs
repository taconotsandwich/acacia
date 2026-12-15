use acacia_core::{Entity, Resource};
use acacia_ui_api::{UIElementId, UIElementRect};
use acacia_ui_script::UIPresentationSnapshot;

#[derive(Clone)]
pub struct ThumbnailTarget {
    pub canvas: Entity,
    pub image: UIElementId,
    pub container: UIElementId,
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
pub fn clip(snapshot: &UIPresentationSnapshot, view: Option<UIElementId>) -> Option<UIElementRect> {
    let record = snapshot.element(view?)?;
    record.rect.get().filter(|_| record.visible.get())
}

/// Whether `container` is laid out, visible and inside `clip`, so an image
/// drawn into it would be seen.
pub fn shown(snapshot: &UIPresentationSnapshot, clip: &UIElementRect, container: UIElementId) -> bool {
    snapshot
        .element(container)
        .and_then(|record| record.rect.get().filter(|_| record.visible.get()))
        .is_some_and(|rect| {
            rect.width.get() > 0.0
                && rect.height.get() > 0.0
                && rect.x < clip.x + clip.width.get()
                && rect.x + rect.width.get() > clip.x
                && rect.y < clip.y + clip.height.get()
                && rect.y + rect.height.get() > clip.y
        })
}
