use acacia_animation3d_editor::session::{AnimationEditing, AnimationKeys};
use acacia_editor::session::{EditorCommandResult, EditorSession};
use acacia_editor::state::EditorPanelSnapshot;
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{UiActionEvent, UiPresentationSnapshot};
use acacia_ui_api::{UiActionPayloadData, UiElementId, UiEventId, UiEventPhase, UiPointerButton};
use acacia_window::{WindowId, WindowInputFrames};

use crate::{
    collection_elements::CollectionElements, elements::Elements, reference_field::ReferenceField,
};

#[cfg(feature = "editor-package-acacia-animation3d")]
mod clip;
mod editing;
#[cfg(feature = "editor-package-acacia-animation3d")]
mod ik;
#[cfg(feature = "editor-package-acacia-animation3d")]
mod montage;
#[cfg(feature = "editor-package-acacia-animation3d")]
mod motion_database;
#[cfg(feature = "editor-package-acacia-animation3d")]
mod pose_layers;
#[cfg(feature = "editor-package-acacia-animation3d")]
mod pose_preview;
mod presentation;
mod preview;
#[cfg(feature = "editor-package-acacia-animation3d")]
mod retarget;

const GUTTER: f32 = 240.0;

#[derive(Clone)]
struct Capture {
    source: UiElementId,
    window: u64,
}

#[derive(Clone, Default)]
pub struct Animation {
    document: Option<(acacia_ui_api::UiDocumentInstanceId, u32)>,
    items: CollectionElements,
    bounds: [f32; 4],
    context: String,
    capture: Option<Capture>,
    editing: editing::Editing,
    preview: preview::Preview,
    #[cfg(feature = "editor-package-acacia-animation3d")]
    retarget: retarget::Retarget,
    #[cfg(feature = "editor-package-acacia-animation3d")]
    clip: clip::ClipPlayback,
    #[cfg(feature = "editor-package-acacia-animation3d")]
    montage: montage::MontagePanel,
    #[cfg(feature = "editor-package-acacia-animation3d")]
    motion_database: motion_database::MotionDatabasePanel,
    #[cfg(feature = "editor-package-acacia-animation3d")]
    ik: ik::IkPanel,
    /// The create row stays folded away: this panel can be 184 pixels tall, and
    /// the lanes need that room more often than the row does.
    new_open: bool,
    #[cfg(feature = "editor-package-acacia-animation3d")]
    pose_preview: pose_preview::PosePreview,
}

impl Animation {
    pub fn poll(&mut self, snapshot: &UiPresentationSnapshot) -> Vec<UiElementId> {
        self.items.poll(snapshot)
    }

    pub fn cancel(&mut self, session: &SessionHandle) -> bool {
        #[cfg(feature = "editor-package-acacia-animation3d")]
        {
            self.retarget.cancel();
            self.montage.cancel();
            self.motion_database.cancel();
            self.ik.cancel();
        }
        let active = self.capture.take().is_some();
        self.editing.cancel(&session.read().snapshot) || active
    }

    pub fn observe(
        &mut self,
        snapshot: &UiPresentationSnapshot,
        frames: &WindowInputFrames,
        elements: &Elements,
        visible: bool,
        session: &SessionHandle,
    ) -> bool {
        let bounds = elements
            .get("animation-ruler")
            .and_then(|element| snapshot.element(element))
            .filter(|element| visible && element.visible.get())
            .and_then(|element| element.rect.get())
            .map(|rect| [rect.x, rect.y, rect.width.get(), rect.height.get()])
            .unwrap_or_default();
        let changed = self.bounds != bounds;
        self.bounds = bounds;
        // A dragged target stands in another panel, so this one need not be showing.
        #[cfg(feature = "editor-package-acacia-animation3d")]
        self.ik.observe(frames, session);
        if !visible || self.context != session.read().snapshot.animation_selection.context {
            return self.cancel(session) || changed;
        }
        let cancelled = self.capture.as_ref().is_some_and(|capture| {
            changed
                || snapshot
                    .element(capture.source)
                    .is_none_or(|element| !element.visible.get())
                // The drag outlives its window's focus, as Slint's press does:
                // the platform still reports the release to this window.
                || frames.get(WindowId(capture.window)).is_none_or(|frame| {
                    frame
                        .key_transitions()
                        .iter()
                        .any(|edge| edge.pressed && edge.control_path == "Keyboard/Escape")
                })
        });
        if cancelled {
            self.capture = None;
        }
        changed || cancelled
    }

    pub fn thumbnails(
        &self,
        canvas: acacia_core::Entity,
        snapshot: &UiPresentationSnapshot,
        editor: &EditorPanelSnapshot,
        elements: &Elements,
    ) -> Vec<crate::thumbnails::ThumbnailTarget> {
        preview::thumbnails(canvas, snapshot, editor, elements)
    }

    /// Keep the previews on what the panel shows and their clocks running.
    pub fn update(&mut self, visible: bool, now: f64, session: &SessionHandle) -> bool {
        let previewed = self.preview.drive(now, visible, session);
        #[cfg(feature = "editor-package-acacia-animation3d")]
        {
            self.pose_preview.advance(now, visible, session);
            self.clip.update(visible, now, session) || previewed
        }
        #[cfg(not(feature = "editor-package-acacia-animation3d"))]
        {
            previewed
        }
    }

    /// Seconds until a preview clock needs another frame, while one runs.
    pub fn next_expiry(&self, now: f64, session: &SessionHandle) -> Option<f64> {
        let previewed = self.preview.next_expiry(session);
        #[cfg(feature = "editor-package-acacia-animation3d")]
        {
            [
                clip::ClipPlayback::next_expiry(session),
                self.pose_preview.next_expiry(now),
                previewed,
            ]
            .into_iter()
            .flatten()
            .reduce(f64::min)
        }
        #[cfg(not(feature = "editor-package-acacia-animation3d"))]
        {
            let _ = now;
            previewed
        }
    }

    /// The reference field a press in this panel asks to open, and its anchor.
    pub fn reference_field(
        &self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<(ReferenceField, UiElementId)> {
        #[cfg(feature = "editor-package-acacia-animation3d")]
        if let Some(field) = clip::reference_field(event, session)
            .or_else(|| retarget::reference_field(event, session))
            .or_else(|| motion_database::reference_field(event, session))
            .or_else(|| ik::reference_field(event, session))
        {
            return Some(field);
        }
        preview::reference_field(event, session)
    }

    /// A press on a target in the asset preview, and the drag it starts. Anything
    /// else that happens there is the preview's own.
    pub fn preview_pointer(
        &mut self,
        event: &UiActionEvent,
        bounds: [f32; 4],
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        #[cfg(feature = "editor-package-acacia-animation3d")]
        {
            self.ik.preview_pointer(event, bounds, session)
        }
        #[cfg(not(feature = "editor-package-acacia-animation3d"))]
        {
            let _ = (event, bounds, session);
            None
        }
    }

    pub fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        if event.authored_id() == "animation-new" {
            if event.what() == (UiEventId::Command, UiEventPhase::End) {
                self.new_open = !self.new_open;
            }
            return Some(Ok(()));
        }
        #[cfg(feature = "editor-package-acacia-animation3d")]
        if let Some(result) = self.retarget.handle(event, session) {
            return Some(result);
        }
        #[cfg(feature = "editor-package-acacia-animation3d")]
        if let Some(result) = clip::ClipPlayback::handle(event, session) {
            return Some(result);
        }
        #[cfg(feature = "editor-package-acacia-animation3d")]
        if let Some(result) = self.montage.handle(event, session) {
            return Some(result);
        }
        #[cfg(feature = "editor-package-acacia-animation3d")]
        if let Some(result) = self.motion_database.handle(event, session) {
            return Some(result);
        }
        #[cfg(feature = "editor-package-acacia-animation3d")]
        if let Some(result) = self.ik.handle(event, session) {
            return Some(result);
        }
        #[cfg(feature = "editor-package-acacia-animation3d")]
        if let Some(result) = self.pose_preview.handle(event, session) {
            return Some(result);
        }
        if !event.authored_id().starts_with("animation-") {
            return None;
        }
        if matches!(
            event.what(),
            (UiEventId::Press, UiEventPhase::Cancel) | (UiEventId::Mount, UiEventPhase::End)
        ) {
            self.capture = None;
            return Some(Ok(()));
        }
        let snapshot = session.read().snapshot;
        if self.bounds[2] <= 0.0 || self.context != snapshot.animation_selection.context {
            self.cancel(session);
            return Some(Ok(()));
        }
        if let Some(result) = self.editing.handle(event, session) {
            return Some(result);
        }
        if event.what() == (UiEventId::Command, UiEventPhase::End) {
            let command: Option<fn(&mut EditorSession) -> EditorCommandResult> =
                match event.authored_id() {
                    "animation-key-add" => {
                        Some(<EditorSession as AnimationKeys>::add_animation_key_at_playhead)
                    }
                    "animation-key-remove" => {
                        Some(<EditorSession as AnimationKeys>::remove_animation_key)
                    }
                    "animation-key-interpolation" => {
                        Some(<EditorSession as AnimationKeys>::cycle_animation_key_interpolation)
                    }
                    "animation-source-copy" => {
                        Some(<EditorSession as AnimationKeys>::make_editable_clip_copy)
                    }
                    "animation-source-refresh" => {
                        Some(<EditorSession as AnimationKeys>::refresh_clip_from_source)
                    }
                    _ => None,
                };
            if let Some(command) = command {
                return Some(crate::actions::result(session.command(command)?));
            }
            if let Some(result) = preview::command(event.authored_id(), session) {
                return Some(result);
            }
        }
        if event.authored_id() == "animation-key"
            && event.what() == (UiEventId::Command, UiEventPhase::End)
        {
            let index = event.item_text_key()?.parse().ok()?;
            session.with_session(move |session| session.select_animation_key(index))?;
            return Some(Ok(()));
        }
        let UiActionPayloadData::Pointer(pointer) = event.payload()? else {
            return None;
        };
        if event.what() == (UiEventId::Press, UiEventPhase::Start)
            && pointer.button == UiPointerButton::Primary
            && matches!(
                event.authored_id(),
                "animation-scrub" | "animation-lane-scrub"
            )
        {
            self.capture = Some(Capture {
                source: event.source(),
                window: event.window(),
            });
            self.scrub(session, &snapshot, pointer.window_x);
            return Some(Ok(()));
        }
        let capture = self.capture.as_ref()?;
        if capture.source != event.source() || capture.window != event.window() {
            return None;
        }
        match event.what() {
            (UiEventId::Hover, UiEventPhase::Update) => {
                self.scrub(session, &snapshot, pointer.window_x);
                Some(Ok(()))
            }
            (UiEventId::Press, UiEventPhase::End) if pointer.button == UiPointerButton::Primary => {
                self.capture = None;
                Some(Ok(()))
            }
            _ => None,
        }
    }

    fn scale(&self, snapshot: &EditorPanelSnapshot) -> f32 {
        let duration = snapshot
            .animation_panel
            .as_ref()
            .map_or(0.001, |view| view.duration.max(0.001));
        (self.bounds[2] - GUTTER).max(1.0) / duration
    }

    fn scrub(&self, session: &SessionHandle, snapshot: &EditorPanelSnapshot, x: f32) {
        let time = (x - self.bounds[0] - GUTTER) / self.scale(snapshot);
        session.with_session(move |session| session.scrub_animation(time));
    }
}

pub(crate) static ANIMATION_PANEL: crate::panels::ShellPanelProvider =
    crate::panels::ShellPanelProvider {
        package: "acacia-animation2d",
        create: || Box::new(Animation::default()),
    };

impl crate::panels::ShellPanel for Animation {
    fn clone_panel(&self) -> Box<dyn crate::panels::ShellPanel> {
        Box::new(self.clone())
    }

    fn dock_panel(&self) -> &'static str {
        "animation"
    }

    fn poll(&mut self, snapshot: &UiPresentationSnapshot) -> Vec<UiElementId> {
        Animation::poll(self, snapshot)
    }

    fn observe(
        &mut self,
        snapshot: &UiPresentationSnapshot,
        frames: &WindowInputFrames,
        elements: &Elements,
        visible: bool,
        session: &SessionHandle,
        now: f64,
    ) -> Option<Result<(), String>> {
        (Animation::observe(self, snapshot, frames, elements, visible, session)
            | self.update(visible, now, session))
        .then_some(Ok(()))
    }

    fn cancel(&mut self, session: &SessionHandle) -> Result<bool, String> {
        Ok(Animation::cancel(self, session))
    }

    fn reference_field(
        &self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<(ReferenceField, UiElementId)> {
        Animation::reference_field(self, event, session)
    }

    fn handle_preview(
        &mut self,
        event: &UiActionEvent,
        bounds: [f32; 4],
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        self.preview_pointer(event, bounds, session)
    }

    fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        Animation::handle(self, event, session)
    }

    fn next_expiry(&self, now: f64, session: &SessionHandle) -> Option<f64> {
        Animation::next_expiry(self, now, session)
    }

    fn publish(
        &mut self,
        commands: &mut acacia_ui::script::UiPresentationCommands,
        document: acacia_ui_api::UiDocumentInstanceId,
        generation: u32,
        snapshot: &EditorPanelSnapshot,
        elements: &Elements,
        collections: &mut acacia_ui::script::UiCollectionRows,
    ) {
        Animation::publish(
            self,
            commands,
            document,
            generation,
            snapshot,
            elements,
            collections,
        );
    }

    fn thumbnails(
        &self,
        canvas: acacia_core::Entity,
        snapshot: &UiPresentationSnapshot,
        session: &SessionHandle,
        elements: &Elements,
    ) -> Vec<crate::thumbnails::ThumbnailTarget> {
        Animation::thumbnails(self, canvas, snapshot, &session.read().snapshot, elements)
    }
}
