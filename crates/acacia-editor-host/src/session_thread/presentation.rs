use crate::presentation::{EditorDomForward, EditorDomOp, PresentationPayload, SessionPresentation};

fn present_surfaces(
    state: &super::SessionState,
    presentation: &SessionPresentation,
    forward: Option<PresentationPayload>,
    canvases: &std::collections::BTreeMap<String, acacia_core::Entity>,
    overlays: &OverlayCanvasMap,
    settings_page: Option<(u64, acacia_core::Entity)>,
) {
    let mounts_changed = forward
        .as_deref()
        .and_then(|payload| payload.downcast_ref::<EditorDomForward>())
        .is_some_and(EditorDomForward::mounts_changed);
    if let Some(forward) = forward {
        presentation.receive(forward);
    }
    let Some(services) = state.services() else {
        return;
    };
    if (!canvases.is_empty() || mounts_changed)
        && let Err(error) = services.present_extension_windows(canvases)
    {
        tracing::error!(%error, "editor window presentation failed");
    }
    if (!overlays.is_empty() || mounts_changed)
        && let Err(error) = services.present_extension_overlays(overlays)
    {
        tracing::error!(%error, "editor overlay presentation failed");
    }
    if let Some((instance, canvas)) = settings_page {
        if let Err(error) = services.present_extension_settings(instance, canvas) {
            tracing::error!(%error, "editor settings page presentation failed");
        }
    } else if mounts_changed && let Err(error) = services.unmount_extension_settings() {
        tracing::error!(%error, "editor settings page presentation failed");
    }
}

impl super::SessionHandle {
    /// Hand the session thread what the shell's world presents to it, and
    /// wait for its window, overlay and settings page handlers. Their
    /// presentation batches return with the reply, after the batches a frame
    /// not taken yet carries: those are older, and landing with that frame
    /// would take back what the handlers wrote. `None` means no live session
    /// took the delivery.
    pub fn present(
        &self,
        forward: Option<PresentationPayload>,
        canvases: std::collections::BTreeMap<String, acacia_core::Entity>,
        overlays: OverlayCanvasMap,
        settings_page: Option<(u64, acacia_core::Entity)>,
    ) -> Option<Vec<EditorDomOp>> {
        let (taken, took) = std::sync::mpsc::channel();
        let feed = self.feed.clone();
        self.run_state(move |state| {
            if let Some(presentation) = state.presentation() {
                present_surfaces(state, presentation, forward, &canvases, &overlays, settings_page);
                let mut batches = feed.take_presentation();
                batches.extend(presentation.take());
                let _ = taken.send(batches);
            }
            acacia_editor_protocol::EditorHostResponse::success(None)
        });
        took.try_recv().ok()
    }

    /// Hand the session thread a mount change without waiting on the main
    /// thread, presenting the mounted surfaces right after `receive` so no
    /// editor code runs between the new document landing and `Present`.
    pub fn present_mounts(
        &self,
        forward: PresentationPayload,
        canvases: std::collections::BTreeMap<String, acacia_core::Entity>,
        overlays: OverlayCanvasMap,
        settings_page: Option<(u64, acacia_core::Entity)>,
    ) {
        let _ = self.queue_state(move |state| {
            if let Some(presentation) = state.presentation() {
                present_surfaces(state, presentation, Some(forward), &canvases, &overlays, settings_page);
            }
            acacia_editor_protocol::EditorHostResponse::success(None)
        });
    }

    /// Hand the session thread a delivery that raises nothing there, without
    /// waiting: no handler runs for it, so nothing comes back, and its proxy
    /// still follows the action stream and the presented canvases in order.
    pub fn pass_on_presentation(&self, forward: PresentationPayload) {
        let _ = self.queue_state(move |state| {
            if let Some(presentation) = state.presentation() {
                presentation.receive(forward);
            }
            acacia_editor_protocol::EditorHostResponse::success(None)
        });
    }
}

#[derive(Default)]
pub struct EditorWindowCanvases(pub std::collections::BTreeMap<String, acacia_core::Entity>);

impl acacia_ecs::Resource for EditorWindowCanvases {}

/// Overlay panel canvases by viewport id, then overlay id.
pub type OverlayCanvasMap = std::collections::BTreeMap<String, std::collections::BTreeMap<String, acacia_core::Entity>>;

/// The canvases the shell mounted in the viewports' overlay panels.
#[derive(Default)]
pub struct EditorOverlayCanvases(pub OverlayCanvasMap);

impl acacia_ecs::Resource for EditorOverlayCanvases {}

/// The canvas the shell mounted in the Inspector's settings page area, with
/// the showing of the page it was mounted for.
#[derive(Default)]
pub struct EditorSettingsPageCanvas(pub Option<(u64, acacia_core::Entity)>);

impl acacia_ecs::Resource for EditorSettingsPageCanvas {}
