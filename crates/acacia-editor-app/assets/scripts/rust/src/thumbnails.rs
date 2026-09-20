use acacia_core::{Entity, Resource};
use acacia_ui_api::UiElementId;

#[derive(Clone)]
pub struct ThumbnailTarget {
    pub canvas: Entity,
    pub image: UiElementId,
    pub container: UiElementId,
    pub project: String,
    pub asset: String,
}

#[derive(Default)]
pub struct EditorThumbnails {
    pub targets: Vec<ThumbnailTarget>,
}

impl Resource for EditorThumbnails {}
