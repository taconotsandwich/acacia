use std::sync::{Arc, Mutex};

use super::*;
use crate::world_view::extensions::WorldViewExtension;

struct RecordingExtension(Arc<Mutex<Vec<Option<String>>>>);

impl WorldViewExtension for RecordingExtension {
    fn set_ui_selection(&mut self, id: Option<String>) {
        self.0.lock().unwrap().push(id);
    }
}

#[test]
fn set_ui_selection_highlight_forwards_selection_to_extensions() {
    crate::initialize_editor_registry();
    let mut view = ContributionView::new(64, 64);
    let recorded = Arc::new(Mutex::new(Vec::new()));
    view.extensions
        .push(Box::new(RecordingExtension(Arc::clone(&recorded))));

    view.set_ui_selection_highlight(Some("elem-1".to_string()));
    view.set_ui_selection_highlight(None);

    assert_eq!(*recorded.lock().unwrap(), vec![Some("elem-1".to_string()), None]);
}

struct RecordingProjectionExtension(Arc<Mutex<Vec<Option<[f32; 4]>>>>);

impl WorldViewExtension for RecordingProjectionExtension {
    fn element_at(&self, context: &WorldViewContext<'_>, _point: [f32; 2]) -> Option<String> {
        self.0.lock().unwrap().push(context.projection.rect_2d());
        None
    }
}

#[test]
fn contribution_view_reports_no_2d_projection_rect() {
    crate::initialize_editor_registry();
    let mut view = ContributionView::new(64, 64);
    assert_eq!(view.rect_2d(), None);

    let seen = Arc::new(Mutex::new(Vec::new()));
    view.extensions
        .push(Box::new(RecordingProjectionExtension(Arc::clone(&seen))));
    assert_eq!(view.ui_document_element_at_normalized([0.5, 0.5]), None);
    assert_eq!(*seen.lock().unwrap(), vec![None]);
}

#[test]
fn contribution_view_projects_nothing_without_a_renderer() {
    crate::initialize_editor_registry();
    let view = ContributionView::new(64, 64);
    assert_eq!(view.view_projection_3d(), Mat4::IDENTITY);
    assert_eq!(view.screen_camera_preview_rect(), None);
    assert_eq!(view.screen_camera_rect(Entity::PLACEHOLDER), None);
    assert_eq!(view.viewport_frame_rect(), None);
    assert_eq!(view.screen_point(glam::Vec3::ZERO), None);
}
