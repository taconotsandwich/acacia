use acacia_editor::{
    presentation::{asset_structure::AssetStructurePanel, hierarchy},
    state::{DropPosition, EditorPanelSnapshot},
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{UiActionEvent, UiPresentationCommands, UiPresentationSnapshot};
use acacia_ui_api::{
    UiActionKind, UiActionPayloadData, UiDocumentInstanceId, UiElementId, UiLengthPercentage,
    UiPointerButton, UiStyleValue, UiStyleValueData,
};
use acacia_ui_controls::{
    pointer::{Effect, Event, PointerGesture, Policy},
    tree_drop_target, TreeDropTarget, TreeDropZone,
};
use acacia_window::{WindowId, WindowInputFrames};

use crate::{actions, elements::Elements, presentation};

#[derive(Clone, Copy)]
enum Tree {
    Hierarchy,
    Structure,
}

impl Tree {
    fn element(self) -> &'static str {
        match self {
            Self::Hierarchy => "hierarchy",
            Self::Structure => "asset-structure",
        }
    }

    fn document(self, snapshot: &EditorPanelSnapshot) -> &str {
        match self {
            Self::Hierarchy => snapshot.world_document_path.as_deref().unwrap_or_default(),
            Self::Structure => &snapshot.selected_asset_id,
        }
    }

    fn enabled(self, snapshot: &EditorPanelSnapshot) -> bool {
        !snapshot.play_session_state.is_active()
            && match self {
                Self::Hierarchy => snapshot.presentation.hierarchy.filter.is_empty(),
                Self::Structure => {
                    let panel = AssetStructurePanel::from_snapshot(snapshot);
                    snapshot.presentation.asset_structure.filter.is_empty()
                        && panel.authorable
                        && panel.rows.iter().all(|row| !row.id.is_empty())
                }
            }
    }

    fn count(self, snapshot: &EditorPanelSnapshot) -> usize {
        match self {
            Self::Hierarchy => hierarchy::world_hierarchy_rows(snapshot).len(),
            Self::Structure => AssetStructurePanel::from_snapshot(snapshot).rows.len(),
        }
    }
}

#[derive(Clone)]
struct Capture {
    tree: Tree,
    project: String,
    document: String,
    element: UiElementId,
    window: u64,
}

#[derive(Clone, Default)]
pub struct TreeDrag {
    gesture: PointerGesture,
    capture: Option<Capture>,
    target: Option<TreeDropTarget>,
    cue: Option<[f32; 4]>,
}

impl TreeDrag {
    pub fn cancel(&mut self, session: &SessionHandle) -> bool {
        let Some(capture) = self.capture.take() else {
            return false;
        };
        self.gesture = PointerGesture::default();
        self.target = None;
        self.cue = None;
        session.with_session(move |session| match capture.tree {
            Tree::Hierarchy => session.cancel_hierarchy_drag(),
            Tree::Structure => session.cancel_ui_element_drag(),
        });
        true
    }

    pub fn observe(
        &mut self,
        snapshot: &UiPresentationSnapshot,
        frames: &WindowInputFrames,
        elements: &Elements,
        session: &SessionHandle,
    ) -> bool {
        let Some(capture) = &self.capture else {
            return false;
        };
        let model = session.read().snapshot;
        let hidden = elements
            .get(capture.tree.element())
            .and_then(|element| snapshot.element(element))
            .is_none_or(|element| {
                !element.visible.get()
                    || element
                        .rect
                        .get()
                        .is_none_or(|rect| rect.height.get() <= 0.0)
            });
        let cancelled = frames.get(WindowId(capture.window)).is_none_or(|frame| {
            !frame.focused()
                || frame.focus_lost()
                || frame
                    .key_transitions()
                    .iter()
                    .any(|edge| edge.pressed && edge.control_path == "Keyboard/Escape")
        });
        if hidden
            || cancelled
            || capture.project != model.project_path
            || capture.document != capture.tree.document(&model)
            || !capture.tree.enabled(&model)
        {
            return self.cancel(session);
        }
        false
    }

    pub fn handle(
        &mut self,
        event: &UiActionEvent,
        snapshot: &UiPresentationSnapshot,
        elements: &Elements,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        if self
            .capture
            .as_ref()
            .is_some_and(|capture| capture.element == event.source())
            && matches!(
                event.kind(),
                UiActionKind::PointerCancel | UiActionKind::Unmounted
            )
        {
            self.cancel(session);
            return Some(Ok(()));
        }
        let UiActionPayloadData::Pointer(pointer) = event.payload()? else {
            return None;
        };
        let point = [pointer.window_x, pointer.window_y];
        let model = session.read().snapshot;
        if event.kind() == UiActionKind::PointerDown && pointer.button == UiPointerButton::Primary {
            if event.authored_id().ends_with("rename-input") {
                return None;
            }
            let tree = [Tree::Hierarchy, Tree::Structure]
                .into_iter()
                .find(|tree| {
                    event
                        .action
                        .collection_view
                        .get()
                        .is_some_and(|view| Some(view) == elements.get(tree.element()))
                })?;
            let key = event.item_text_key()?;
            if !tree.enabled(&model) || key.is_empty() {
                return None;
            }
            self.cancel(session);
            self.capture = Some(Capture {
                tree,
                project: model.project_path.clone(),
                document: tree.document(&model).to_owned(),
                element: event.source(),
                window: event.window(),
            });
            self.gesture
                .transition(Event::Press, key, point, true, Policy::TREE);
            return Some(Ok(()));
        }
        let capture = self.capture.clone()?;
        if capture.element != event.source() {
            return None;
        }
        let transition = match event.kind() {
            UiActionKind::PointerMove => Event::Move,
            UiActionKind::PointerUp if pointer.button == UiPointerButton::Primary => Event::Release,
            _ => return None,
        };
        let key = self.gesture.target.clone();
        let enabled = capture.tree.enabled(&model)
            && capture.project == model.project_path
            && capture.document == capture.tree.document(&model);
        let effect = self
            .gesture
            .transition(transition, &key, point, enabled, Policy::TREE);
        if effect == Effect::Start {
            let tree = capture.tree;
            let started = session
                .with_session(move |session| match tree {
                    Tree::Hierarchy => session.begin_hierarchy_drag(&key),
                    Tree::Structure => session.begin_ui_element_drag(&key),
                })
                .unwrap_or(false);
            if !started {
                self.cancel(session);
                return Some(Ok(()));
            }
        }
        if matches!(effect, Effect::Start | Effect::Move | Effect::Drop) {
            self.locate(capture.tree, point, &model, snapshot, elements);
        }
        if effect == Effect::Drop {
            let target = self.target;
            self.capture = None;
            self.target = None;
            self.cue = None;
            let tree = capture.tree;
            let Some(target) = target else {
                self.capture = Some(capture);
                self.cancel(session);
                return Some(Ok(()));
            };
            let position = match target.zone {
                TreeDropZone::Before => DropPosition::Before,
                TreeDropZone::Inside => DropPosition::Inside,
                TreeDropZone::After => DropPosition::After,
            };
            return Some(actions::result(session.command(move |session| {
                match tree {
                    Tree::Hierarchy => {
                        session
                            .finish_hierarchy_drag(target.index as i32, position)
                            .0
                    }
                    Tree::Structure => {
                        session.finish_ui_element_drag(target.index as i32, position)
                    }
                }
            })?));
        }
        if matches!(effect, Effect::Click | Effect::Cancel) {
            self.cancel(session);
        }
        Some(Ok(()))
    }

    fn locate(
        &mut self,
        tree: Tree,
        point: [f32; 2],
        model: &EditorPanelSnapshot,
        snapshot: &UiPresentationSnapshot,
        elements: &Elements,
    ) {
        self.target = None;
        self.cue = None;
        let Some(element) = elements
            .get(tree.element())
            .and_then(|element| snapshot.element(element))
        else {
            return;
        };
        let Some(rect) = element.rect.get() else {
            return;
        };
        if point[0] < rect.x
            || point[0] > rect.x + rect.width.get()
            || point[1] < rect.y
            || point[1] > rect.y + rect.height.get()
        {
            return;
        }
        let Some(target) = tree_drop_target(
            0,
            point[1] - rect.y + element.scroll_y,
            20.0,
            tree.count(model),
        ) else {
            return;
        };
        let y = rect.y + target.index as f32 * 20.0 - element.scroll_y;
        let (y, height) = match target.zone {
            TreeDropZone::Before => (y, 2.0),
            TreeDropZone::Inside => (y, 20.0),
            TreeDropZone::After => (y + 18.0, 2.0),
        };
        self.target = Some(target);
        self.cue = Some([rect.x, y, rect.width.get(), height]);
    }

    pub fn publish(
        &self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        elements: &Elements,
    ) {
        presentation::flag(commands, document, "tree-drop-visible", self.cue.is_some());
        let (Some(rect), Some(element)) = (self.cue, elements.get("tree-drop")) else {
            return;
        };
        for (property, value) in ["left", "top", "width", "height"].into_iter().zip(rect) {
            commands.set_style(
                element,
                acacia_ui::longhand_id(property).unwrap(),
                UiStyleValue::new(UiStyleValueData::LengthPercentage(UiLengthPercentage::px(
                    value,
                ))),
            );
        }
    }
}
