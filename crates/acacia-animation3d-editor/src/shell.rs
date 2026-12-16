use acacia_editor::state::{EditorPanelSnapshot, SkeletonPreviewMode};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::{UIEventId, UIEventPhase};
use acacia_ui_script::UIActionEvent;

use acacia_editor_ui::panels::{SHELL_PANELS, ShellPanel, ShellPanelProvider};

use crate::{
    montage_authoring::MontageEditorSnapshot, motion_database_authoring::MotionDatabaseEditorSnapshot,
    presentation::clip_preview::selected_clip_preview, retarget_authoring::RetargetEditorSnapshot,
};

// The Animation panel authors sprite clips and graph-driven 3D previews.
#[cfg(feature = "animation2d")]
mod animation;

/// The asset preview's skeleton: whether the selected 3D animation asset
/// shows one, and how it is drawn.
#[derive(Clone, Default)]
struct SkeletonPreview;

#[linkme::distributed_slice(SHELL_PANELS)]
static SKELETON_PREVIEW: ShellPanelProvider = ShellPanelProvider {
    package: "acacia-animation3d",
    create: || Box::new(SkeletonPreview),
};

impl ShellPanel for SkeletonPreview {
    fn clone_panel(&self) -> Box<dyn ShellPanel> {
        Box::new(self.clone())
    }

    fn dock_panel(&self) -> &'static str {
        "asset-preview"
    }

    fn handle_preview(
        &mut self,
        event: &UIActionEvent,
        _bounds: [f32; 4],
        session: &SessionHandle,
    ) -> Option<Result<(), acacia_editor_ui::actions::ShellActionError>> {
        if event.what() != (UIEventId::Command, UIEventPhase::End) {
            return None;
        }
        let mode = match event.authored_id() {
            "preview-skeleton-rest" => SkeletonPreviewMode::Rest,
            "preview-skeleton-bind" => SkeletonPreviewMode::Bind,
            "preview-skeleton-overlay" => SkeletonPreviewMode::Overlay,
            _ => return None,
        };
        session.with_session(move |session| session.presentation_mut().skeleton_preview_mode = mode)?;
        session.with_services(|services| services.render().request_asset_preview(3));
        Some(Ok(()))
    }

    fn preview_shows_skeleton(&self, snapshot: &EditorPanelSnapshot) -> bool {
        let selected = &snapshot.selected_asset_id;
        #[cfg(feature = "graph")]
        if snapshot
            .extensions
            .get::<crate::ik_authoring::IKPanelView>()
            .is_some_and(|view| view.asset_id.to_string() == *selected)
        {
            return true;
        }
        snapshot
            .extensions
            .get::<RetargetEditorSnapshot>()
            .is_some_and(|view| view.asset_id.to_string() == *selected)
            || selected_clip_preview(snapshot).is_some()
            || snapshot
                .extensions
                .get::<MontageEditorSnapshot>()
                .is_some_and(|view| view.asset_id.to_string() == *selected)
            || snapshot
                .extensions
                .get::<MotionDatabaseEditorSnapshot>()
                .is_some_and(|view| view.asset_id.to_string() == *selected)
    }
}
