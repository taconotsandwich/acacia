//! Editor code on the session thread presenting into the shell's UI world.
//!
//! An editor window presents with the same retained UI surface a game does,
//! and a canvas lives in the world that lays it out: the shell's, on the main
//! thread. The session thread runs no such world, so every job and tick that
//! runs managed code there has a presentation proxy bound. What that code
//! writes is recorded and rides the next [`SessionFrame`] to the shell, which
//! applies it before its layout.
//!
//! The other way, the shell hands the session thread the documents of the
//! canvases it presents to it and the actions they raised, once a frame
//! during `Update`, and waits until the session thread took them in -- the
//! route viewport pointer input takes. Code reading actions on the session
//! thread in that frame reads them as the shell's world would answer. A
//! delivery that raises nothing there, with no action and no editor surface
//! to present, is handed over without waiting, so a session busy with a long
//! command does not hold up the shell's frames for it.
//!
//! [`SessionFrame`]: super::SessionFrame

#[cfg(feature = "editor-package-acacia-ui")]
use acacia_ui::script::{
    UiPresentationForward, UiPresentationForwarder, UiPresentationProxy, UiPresentationProxyBinding,
};

/// The session thread's side of presenting into the shell's world.
#[derive(Default)]
pub(super) struct SessionPresentation {
    #[cfg(feature = "editor-package-acacia-ui")]
    proxy: UiPresentationProxy,
}

/// Keeps the session's presentation reachable from managed code on this
/// thread until it is dropped.
#[cfg(feature = "editor-package-acacia-ui")]
pub(super) type PresentationBinding = UiPresentationProxyBinding;
#[cfg(not(feature = "editor-package-acacia-ui"))]
pub(super) type PresentationBinding = ();

#[cfg(feature = "editor-package-acacia-ui")]
impl SessionPresentation {
    /// Have managed code on this thread present through this session.
    pub(super) fn bind(&self) -> PresentationBinding {
        self.proxy.bind()
    }

    /// The command batches recorded since the last frame, oldest first.
    pub(super) fn take(&self) -> Vec<Vec<u8>> {
        self.proxy.take_recorded()
    }

    fn receive(&self, forward: UiPresentationForward) {
        self.proxy.receive(forward);
    }
}

#[cfg(not(feature = "editor-package-acacia-ui"))]
impl SessionPresentation {
    pub(super) fn bind(&self) -> PresentationBinding {}

    pub(super) fn take(&self) -> Vec<Vec<u8>> {
        Vec::new()
    }
}

#[cfg(feature = "editor-package-acacia-ui")]
impl super::SessionHandle {
    /// Hand the session thread what the shell's world presents to it, and
    /// wait for its window, overlay and settings page handlers. Their
    /// presentation batches return with the reply, after the batches a frame
    /// not taken yet carries: those are older, and landing with that frame
    /// would take back what the handlers wrote. `None` means no live session
    /// took the delivery.
    pub fn present(
        &self,
        forward: Option<UiPresentationForward>,
        canvases: std::collections::BTreeMap<String, acacia_core::Entity>,
        overlays: OverlayCanvasMap,
        settings_page: Option<(u64, acacia_core::Entity)>,
    ) -> Option<Vec<Vec<u8>>> {
        let (taken, took) = std::sync::mpsc::channel();
        let feed = self.feed.clone();
        self.run_state(move |state| {
            if let Some(presentation) = state.presentation() {
                if let Some(forward) = forward {
                    presentation.receive(forward);
                }
                if !canvases.is_empty()
                    && let Some(services) = state.services()
                    && let Err(error) = services.present_extension_windows(&canvases)
                {
                    tracing::error!(%error, "editor window presentation failed");
                }
                if !overlays.is_empty()
                    && let Some(services) = state.services()
                    && let Err(error) = services.present_extension_overlays(&overlays)
                {
                    tracing::error!(%error, "editor overlay presentation failed");
                }
                if let Some((instance, canvas)) = settings_page
                    && let Some(services) = state.services()
                    && let Err(error) = services.present_extension_settings(instance, canvas)
                {
                    tracing::error!(%error, "editor settings page presentation failed");
                }
                let mut batches = feed.take_presentation();
                batches.extend(presentation.take());
                let _ = taken.send(batches);
            }
            acacia_editor_protocol::EditorHostResponse::success(None)
        });
        took.try_recv().ok()
    }

    /// Hand the session thread a delivery that raises nothing there, without
    /// waiting: no handler runs for it, so nothing comes back, and its proxy
    /// still follows the action stream and the presented canvases in order.
    fn pass_on(&self, forward: UiPresentationForward) {
        let _ = self.queue_state(move |state| {
            if let Some(presentation) = state.presentation() {
                presentation.receive(forward);
            }
            acacia_editor_protocol::EditorHostResponse::success(None)
        });
    }
}

#[cfg(feature = "editor-package-acacia-ui")]
#[derive(Default)]
pub struct EditorWindowCanvases(pub std::collections::BTreeMap<String, acacia_core::Entity>);

#[cfg(feature = "editor-package-acacia-ui")]
impl acacia_ecs::Resource for EditorWindowCanvases {}

/// Overlay panel canvases by viewport id, then overlay id.
#[cfg(feature = "editor-package-acacia-ui")]
pub type OverlayCanvasMap =
    std::collections::BTreeMap<String, std::collections::BTreeMap<String, acacia_core::Entity>>;

/// The canvases the shell mounted in the viewports' overlay panels.
#[cfg(feature = "editor-package-acacia-ui")]
#[derive(Default)]
pub struct EditorOverlayCanvases(pub OverlayCanvasMap);

#[cfg(feature = "editor-package-acacia-ui")]
impl acacia_ecs::Resource for EditorOverlayCanvases {}

/// The canvas the shell mounted in the Inspector's settings page area, with
/// the showing of the page it was mounted for.
#[cfg(feature = "editor-package-acacia-ui")]
#[derive(Default)]
pub struct EditorSettingsPageCanvas(pub Option<(u64, acacia_core::Entity)>);

#[cfg(feature = "editor-package-acacia-ui")]
impl acacia_ecs::Resource for EditorSettingsPageCanvas {}

/// Bring the session thread up to date with the canvases the shell presents
/// to it through its [`UiPresentationForwarder`]: an exclusive system for
/// `Update`, after input published the frame's actions.
#[cfg(feature = "editor-package-acacia-ui")]
pub fn forward_presentation(world: &mut acacia_ecs::World) {
    let world = &*world;
    let forward = match world.resources().borrow_mut::<UiPresentationForwarder>() {
        Some(mut forwarder) => forwarder.forward(world),
        None => return,
    };
    let canvases = world
        .get_resource::<EditorWindowCanvases>()
        .map(|canvases| canvases.0.clone())
        .unwrap_or_default();
    let overlays = world
        .get_resource::<EditorOverlayCanvases>()
        .map(|canvases| canvases.0.clone())
        .unwrap_or_default();
    let settings_page = world
        .get_resource::<EditorSettingsPageCanvas>()
        .and_then(|canvas| canvas.0);
    if forward.is_none() && canvases.is_empty() && overlays.is_empty() && settings_page.is_none() {
        return;
    }
    let Some(session) = world.get_resource::<super::SessionHandle>() else {
        return;
    };
    // Input moving the action stream on, or the presented canvases changing,
    // reaches the session's proxy every frame. Only an action or an editor
    // surface runs a handler there, whose writes this frame has to wait for.
    let raises_nothing = canvases.is_empty()
        && overlays.is_empty()
        && settings_page.is_none()
        && forward
            .as_ref()
            .is_none_or(|forward| forward.actions().is_empty());
    match forward {
        Some(forward) if raises_nothing => session.pass_on(forward),
        forward => {
            if let Some(messages) = session.present(forward, canvases, overlays, settings_page) {
                acacia_ui::script::apply_presentation_messages(world, &messages);
            }
        }
    }
}
