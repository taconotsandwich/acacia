use super::RenderCoordinator;
use acacia_editor::session::FrameSlotExporter;
use std::sync::Arc;

impl RenderCoordinator {
    pub(crate) fn game_view_gpu_ready(&self) -> bool {
        self.views(|views| views.game_view.gpu_ready())
    }

    pub(crate) fn game_view_slot_exporter(&self) -> Option<Arc<dyn FrameSlotExporter>> {
        self.views(|views| views.game_view.frame_slot_exporter())
    }
}
