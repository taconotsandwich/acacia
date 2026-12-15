use crate::session::{AnimationEditing, AnimationKeys};
use acacia_editor::session::{EditorCommandResult, EditorSession};
use acacia_editor::state::EditorPanelSnapshot;
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::{UiActionPayloadData, UiElementId, UiEventId, UiEventPhase, UiPointerButton};
use acacia_ui_script::{UiActionEvent, UiPresentationSnapshot};
use acacia_window::WindowInputFrames;

use acacia_editor_ui::{
    elements::Elements,
    panels::{SHELL_PANELS, ShellPanel, ShellPanelProvider},
    reference_field::ReferenceField,
    thumbnails::ThumbnailTarget,
};

mod clip;
mod editing;
#[cfg(feature = "graph")]
mod ik;
mod montage;
mod motion_database;
#[cfg(feature = "graph")]
mod pose_layers;
#[cfg(feature = "graph")]
mod pose_preview;
mod presentation;
mod preview;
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
    bounds: [f32; 4],
    context: String,
    capture: Option<Capture>,
    editing: editing::Editing,
    preview: preview::Preview,
    retarget: retarget::Retarget,
    clip: clip::ClipPlayback,
    montage: montage::MontagePanel,
    motion_database: motion_database::MotionDatabasePanel,
    #[cfg(feature = "graph")]
    ik: ik::IkPanel,
    /// The create row stays folded away: this panel can be 184 pixels tall, and
    /// the lanes need that room more often than the row does.
    new_open: bool,
    #[cfg(feature = "graph")]
    pose_preview: pose_preview::PosePreview,
}

impl Animation {
    pub fn cancel(&mut self, session: &SessionHandle) -> bool {
        self.retarget.cancel();
        self.montage.cancel();
        self.motion_database.cancel();
        #[cfg(feature = "graph")]
        self.ik.cancel();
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
        #[cfg(feature = "graph")]
        self.ik.observe(frames, session);
        if !visible || self.context != session.read().snapshot.animation_selection.context {
            return self.cancel(session) || changed;
        }
        let cancelled = self.capture.as_ref().is_some_and(|capture| {
            changed
                || acacia_editor_ui::presentation::element_hidden(snapshot, capture.source)
                || acacia_editor_ui::presentation::escape_pressed(frames, capture.window, true)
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
    ) -> Vec<ThumbnailTarget> {
        preview::thumbnails(canvas, snapshot, editor, elements)
    }

    /// Keep the previews on what the panel shows and their clocks running.
    pub fn update(&mut self, visible: bool, now: f64, session: &SessionHandle) -> bool {
        let previewed = self.preview.drive(now, visible, session);
        #[cfg(feature = "graph")]
        self.pose_preview.advance(now, visible, session);
        self.clip.update(visible, now, session) || previewed
    }

    /// Seconds until a preview clock needs another frame, while one runs.
    pub fn next_expiry(&self, now: f64, session: &SessionHandle) -> Option<f64> {
        let previewed = self.preview.next_expiry(session);
        #[cfg(feature = "graph")]
        let pose = self.pose_preview.next_expiry(now);
        #[cfg(not(feature = "graph"))]
        let pose = {
            let _ = now;
            None
        };
        [clip::ClipPlayback::next_expiry(session), pose, previewed]
            .into_iter()
            .flatten()
            .reduce(f64::min)
    }

    /// The reference field a press in this panel asks to open, and its anchor.
    pub fn reference_field(
        &self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<(ReferenceField, UiElementId)> {
        let field = clip::reference_field(event, session)
            .or_else(|| retarget::reference_field(event, session))
            .or_else(|| motion_database::reference_field(event, session));
        #[cfg(feature = "graph")]
        let field = field.or_else(|| ik::reference_field(event, session));
        if let Some(field) = field {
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
    ) -> Option<Result<(), acacia_editor_ui::actions::ShellActionError>> {
        #[cfg(feature = "graph")]
        {
            self.ik.preview_pointer(event, bounds, session)
        }
        #[cfg(not(feature = "graph"))]
        {
            let _ = (event, bounds, session);
            None
        }
    }

    pub fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), acacia_editor_ui::actions::ShellActionError>> {
        if event.authored_id() == "animation-new" {
            if event.what() == (UiEventId::Command, UiEventPhase::End) {
                self.new_open = !self.new_open;
            }
            return Some(Ok(()));
        }
        if let Some(result) = self.retarget.handle(event, session) {
            return Some(result);
        }
        if let Some(result) = clip::ClipPlayback::handle(event, session) {
            return Some(result);
        }
        if let Some(result) = self.montage.handle(event, session) {
            return Some(result);
        }
        if let Some(result) = self.motion_database.handle(event, session) {
            return Some(result);
        }
        #[cfg(feature = "graph")]
        if let Some(result) = self.ik.handle(event, session) {
            return Some(result);
        }
        #[cfg(feature = "graph")]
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
            let command: Option<fn(&mut EditorSession) -> EditorCommandResult> = match event.authored_id() {
                "animation-key-add" => Some(<EditorSession as AnimationKeys>::add_animation_key_at_playhead),
                "animation-key-remove" => Some(<EditorSession as AnimationKeys>::remove_animation_key),
                "animation-key-interpolation" => {
                    Some(<EditorSession as AnimationKeys>::cycle_animation_key_interpolation)
                }
                "animation-source-copy" => Some(<EditorSession as AnimationKeys>::make_editable_clip_copy),
                "animation-source-refresh" => Some(<EditorSession as AnimationKeys>::refresh_clip_from_source),
                _ => None,
            };
            if let Some(command) = command {
                return Some(acacia_editor_ui::actions::result(session.command(command)?));
            }
            if let Some(result) = preview::command(event.authored_id(), session) {
                return Some(result);
            }
        }
        if event.authored_id() == "animation-key" && event.what() == (UiEventId::Command, UiEventPhase::End) {
            let index = event.item_text_key()?.parse().ok()?;
            session.with_session(move |session| session.select_animation_key(index))?;
            return Some(Ok(()));
        }
        let UiActionPayloadData::Pointer(pointer) = event.payload()? else {
            return None;
        };
        if event.what() == (UiEventId::Press, UiEventPhase::Start)
            && pointer.button == UiPointerButton::Primary
            && matches!(event.authored_id(), "animation-scrub" | "animation-lane-scrub")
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

#[linkme::distributed_slice(SHELL_PANELS)]
static ANIMATION_PANEL: ShellPanelProvider = ShellPanelProvider {
    package: "acacia-animation2d",
    create: || Box::new(Animation::default()),
};

impl ShellPanel for Animation {
    fn clone_panel(&self) -> Box<dyn ShellPanel> {
        Box::new(self.clone())
    }

    fn dock_panel(&self) -> &'static str {
        "animation"
    }

    fn observe(
        &mut self,
        snapshot: &UiPresentationSnapshot,
        frames: &WindowInputFrames,
        elements: &Elements,
        visible: bool,
        session: &SessionHandle,
        now: f64,
    ) -> Option<Result<(), acacia_editor_ui::actions::ShellActionError>> {
        (Animation::observe(self, snapshot, frames, elements, visible, session) | self.update(visible, now, session))
            .then_some(Ok(()))
    }

    fn cancel(&mut self, session: &SessionHandle) -> Result<bool, acacia_editor_ui::actions::ShellActionError> {
        Ok(Animation::cancel(self, session))
    }

    fn reference_field(&self, event: &UiActionEvent, session: &SessionHandle) -> Option<(ReferenceField, UiElementId)> {
        Animation::reference_field(self, event, session)
    }

    fn handle_preview(
        &mut self,
        event: &UiActionEvent,
        bounds: [f32; 4],
        session: &SessionHandle,
    ) -> Option<Result<(), acacia_editor_ui::actions::ShellActionError>> {
        self.preview_pointer(event, bounds, session)
    }

    fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), acacia_editor_ui::actions::ShellActionError>> {
        Animation::handle(self, event, session)
    }

    fn next_expiry(&self, now: f64, session: &SessionHandle) -> Option<f64> {
        Animation::next_expiry(self, now, session)
    }

    fn publish(
        &mut self,
        commands: &mut acacia_ui_script::UiPresentationCommands,
        document: acacia_ui_api::UiDocumentInstanceId,
        generation: u32,
        snapshot: &EditorPanelSnapshot,
        elements: &Elements,
        collections: &mut acacia_ui_script::UICollectionRows,
    ) {
        Animation::publish(self, commands, document, generation, snapshot, elements, collections);
    }

    fn thumbnails(
        &self,
        canvas: acacia_core::Entity,
        snapshot: &UiPresentationSnapshot,
        session: &SessionHandle,
        elements: &Elements,
    ) -> Vec<ThumbnailTarget> {
        Animation::thumbnails(self, canvas, snapshot, &session.read().snapshot, elements)
    }
}

/// Parses a finite `f32` entered in an Animation sub-panel field.
pub(super) fn parse_finite_f32(value: &str) -> Result<f32, String> {
    value
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|value| value.is_finite())
        .ok_or_else(|| "Enter a finite number.".into())
}

/// Display label for `id` resolved from `snapshot.assets`.
pub(super) fn asset_path_label(snapshot: &EditorPanelSnapshot, id: acacia_core::AssetId) -> String {
    let id = id.to_string();
    snapshot
        .assets
        .iter()
        .find(|asset| asset.id == id)
        .map_or(id, |asset| asset.path.clone())
}

/// Whether the browser selection is a standalone `.acaciadata` asset of type `A`.
pub(super) fn is_editable_acaciadata_selected<A: acacia_core::Asset>(snapshot: &EditorPanelSnapshot) -> bool {
    snapshot.assets.iter().any(|asset| {
        asset.id == snapshot.selected_asset_id
            && asset.kind == A::TYPE_NAME
            && !asset.path.contains('#')
            && asset.path.ends_with(".acaciadata")
    })
}

/// Runs a preview panel command and requests an Asset Preview redraw.
pub(super) fn run_preview_action(
    session: &SessionHandle,
    topic: &'static str,
    ignore_noop: bool,
    action: impl FnOnce(&mut EditorSession) -> Result<EditorCommandResult, String> + Send + 'static,
) -> Option<Result<(), acacia_editor_ui::actions::ShellActionError>> {
    let result = session.command(move |session| match action(session) {
        Ok(result) => result,
        Err(message) => acacia_editor::session::EditorCommandResult::failed(
            message,
            topic,
            acacia_editor::session::EditorCommandErrorKind::Validation,
            vec![acacia_editor::session::EditorRefreshHint::Inspector],
        ),
    })?;
    session.with_services(|services| services.render().request_asset_preview(3));
    if ignore_noop && result.status == acacia_editor::session::EditorCommandStatus::NoOp {
        return Some(Ok(()));
    }
    Some(acacia_editor_ui::actions::result(result))
}

pub(super) enum DraftFieldAction {
    Pending,
    Commit { value: String, expected: String },
}

/// Tracks unsaved inline text field drafts and create-name input for the
/// montage, motion-database, and retarget panels.
#[derive(Clone, Default)]
pub(super) struct DraftFieldTracker {
    stamp: String,
    drafts: std::collections::BTreeMap<String, (String, String)>,
    name: String,
}

impl DraftFieldTracker {
    pub(super) fn cancel(&mut self) {
        self.drafts.clear();
    }

    pub(super) fn set_stamp(&mut self, stamp: String) {
        self.stamp = stamp;
    }

    pub(super) fn name(&self) -> &str {
        &self.name
    }

    pub(super) fn drafts(&self) -> &std::collections::BTreeMap<String, (String, String)> {
        &self.drafts
    }

    pub(super) fn shown(&self, key: &str, value: String) -> String {
        self.drafts.get(key).map_or(value, |draft| draft.0.clone())
    }

    pub(super) fn shown_row(&self, id: &str, row: &str, value: String) -> String {
        self.shown(&format!("{id}#{row}"), value)
    }

    pub(super) fn handle_create_name(
        &mut self,
        event: &UiActionEvent,
    ) -> Option<Result<(), acacia_editor_ui::actions::ShellActionError>> {
        if event.what() == (UiEventId::Input, UiEventPhase::End) {
            self.name = event.text()?.to_owned();
        }
        Some(Ok(()))
    }

    pub(super) fn handle_field_event(
        &mut self,
        event: &UiActionEvent,
        field_key: &str,
        seed_on_focus: bool,
    ) -> Option<DraftFieldAction> {
        if event.what() == (UiEventId::Focus, UiEventPhase::Start) {
            if seed_on_focus && let Some(value) = event.text() {
                self.drafts
                    .entry(field_key.to_owned())
                    .or_insert_with(|| (value.to_owned(), self.stamp.clone()));
            }
            return Some(DraftFieldAction::Pending);
        }
        if event.what() == (UiEventId::Input, UiEventPhase::End) {
            if let Some(value) = event.text() {
                if seed_on_focus {
                    let draft = self
                        .drafts
                        .entry(field_key.to_owned())
                        .or_insert_with(|| (value.to_owned(), self.stamp.clone()));
                    draft.0 = value.to_owned();
                } else {
                    let draft = self
                        .drafts
                        .entry(field_key.to_owned())
                        .or_insert_with(|| (String::new(), self.stamp.clone()));
                    draft.0 = value.to_owned();
                }
            }
            return Some(DraftFieldAction::Pending);
        }
        if matches!(
            event.what(),
            (UiEventId::Submit, UiEventPhase::Cancel) | (UiEventId::Mount, UiEventPhase::End)
        ) {
            self.drafts.remove(field_key);
            return Some(DraftFieldAction::Pending);
        }
        if matches!(
            event.what(),
            (UiEventId::Submit, UiEventPhase::End) | (UiEventId::Focus, UiEventPhase::End)
        ) {
            let (value, expected) = self.drafts.remove(field_key)?;
            return Some(DraftFieldAction::Commit { value, expected });
        }
        if event.what() == (UiEventId::Command, UiEventPhase::End) {
            return Some(DraftFieldAction::Commit {
                value: String::new(),
                expected: self.stamp.clone(),
            });
        }
        None
    }
}
