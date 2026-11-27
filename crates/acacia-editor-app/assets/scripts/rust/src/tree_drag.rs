use acacia_editor::{
    presentation::{asset_structure::AssetStructurePanel, hierarchy},
    state::{DropPosition, EditorPanelSnapshot},
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{UiActionEvent, UiPresentationSnapshot};
use acacia_ui_api::{
    UiActionModifiers, UiActionPayloadData, UiElementId, UiEventId, UiEventPhase, UiPointerButton,
};
use acacia_ui_controls::{
    TreeDropTarget, TreeDropZone,
    pointer::{Effect, Event, Phase, PointerGesture, Policy},
    tree_drop_target,
};
use acacia_window::{WindowId, WindowInputFrames};

use crate::{actions, asset_structure, elements::Elements};

#[derive(Clone, Copy, PartialEq)]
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

    /// Whether rows of this tree may be dragged. Slint's trees drag while Play
    /// runs too: only a filter, or a structure the editor cannot author, stops
    /// them (`asset_structure.slint:277`).
    fn enabled(self, snapshot: &EditorPanelSnapshot) -> bool {
        match self {
            Self::Hierarchy => snapshot.presentation.hierarchy.filter.is_empty(),
            Self::Structure => {
                snapshot.presentation.asset_structure.filter.is_empty()
                    && AssetStructurePanel::from_snapshot(snapshot).authorable
            }
        }
    }

    fn count(self, snapshot: &EditorPanelSnapshot) -> usize {
        match self {
            Self::Hierarchy => hierarchy::world_hierarchy_rows(snapshot).len(),
            Self::Structure => asset_structure::rows(snapshot).1.len(),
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
}

impl TreeDrag {
    pub fn cancel(&mut self, session: &SessionHandle) -> bool {
        let Some(capture) = self.capture.take() else {
            return false;
        };
        self.gesture = PointerGesture::default();
        self.target = None;
        session.with_session(move |session| match capture.tree {
            Tree::Hierarchy => session.cancel_hierarchy_drag(),
            Tree::Structure => session.cancel_asset_structure_drag(),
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
        // Slint's hierarchy row gesture ignores keys, so only the structure
        // tree drops its drag on Escape. Neither drops it when its window loses
        // focus: Slint keeps the press, and the platform still reports the
        // release to this window.
        let cancelled = frames.get(WindowId(capture.window)).is_none_or(|frame| {
            capture.tree == Tree::Structure
                && frame
                    .key_transitions()
                    .iter()
                    .any(|edge| edge.pressed && edge.control_path == "Keyboard/Escape")
        });
        // A press outlives a filter that forbids dragging, because its
        // release still selects the row.
        let disabled = !capture.tree.enabled(&model) && self.gesture.phase == Phase::Dragging;
        if hidden
            || cancelled
            || capture.project != model.project_path
            || capture.document != capture.tree.document(&model)
            || disabled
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
                event.what(),
                (UiEventId::Press, UiEventPhase::Cancel) | (UiEventId::Mount, UiEventPhase::End)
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
        if event.what() == (UiEventId::Press, UiEventPhase::Start)
            && pointer.button == UiPointerButton::Primary
        {
            // The disclosure chevron and the inline rename field keep their
            // own presses, as they do in Slint.
            if event.authored_id().ends_with("-disclosure")
                || event.authored_id().ends_with("rename-input")
            {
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
            if key.is_empty() {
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
        let transition = match event.what() {
            (UiEventId::Hover, UiEventPhase::Update) => Event::Move,
            (UiEventId::Press, UiEventPhase::End) if pointer.button == UiPointerButton::Primary => {
                Event::Release
            }
            _ => return None,
        };
        let key = self.gesture.target.clone();
        // An element without an id cannot move, so its row never drags: Slint
        // drags it into a failed move (`asset_structure.slint:274, 283`).
        let enabled = capture.tree.enabled(&model)
            && capture.project == model.project_path
            && capture.document == capture.tree.document(&model)
            && !(capture.tree == Tree::Structure && asset_structure::element(&key).is_empty());
        let effect = self
            .gesture
            .transition(transition, &key, point, enabled, Policy::TREE);
        if effect == Effect::Start {
            let tree = capture.tree;
            let source = key.clone();
            let started = session
                .with_session(move |session| match tree {
                    Tree::Hierarchy => session.begin_hierarchy_drag(&source),
                    Tree::Structure => {
                        session.begin_asset_structure_drag(asset_structure::element(&source))
                    }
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
            let tree = capture.tree;
            // The structure shows rows the session may not fold away, so a
            // drop names the row by the session's count.
            let target = target.and_then(|target| match tree {
                Tree::Hierarchy => Some(target),
                Tree::Structure => asset_structure::rows(&model)
                    .1
                    .get(target.index)
                    .map(|shown| TreeDropTarget {
                        index: shown.core,
                        zone: target.zone,
                    }),
            });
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
            let result = session.command(move |session| match tree {
                Tree::Hierarchy => {
                    session
                        .finish_hierarchy_drag(target.index as i32, position)
                        .0
                }
                Tree::Structure => {
                    session.finish_asset_structure_drag(target.index as i32, position)
                }
            })?;
            // Slint reports nothing about a hierarchy drop: a refused move,
            // such as a row dropped onto itself, leaves the tree as it was.
            return Some(match tree {
                Tree::Hierarchy => Ok(()),
                Tree::Structure => actions::result(result),
            });
        }
        if matches!(effect, Effect::Click | Effect::Cancel) {
            self.cancel(session);
        }
        if effect == Effect::Click && capture.tree == Tree::Structure {
            // A structure row selects on release, an element without an id
            // as nothing (`asset_structure.slint:286`).
            return Some(actions::result(session.command(move |session| {
                session.select_asset_structure_row(asset_structure::element(&key))
            })?));
        }
        if effect == Effect::Click {
            // A hierarchy row selects on release with the modifiers held then:
            // Control (Command on macOS) toggles the row, Shift takes the range.
            let modifiers = event.modifiers();
            let additive = modifiers.contains(if cfg!(target_os = "macos") {
                UiActionModifiers::META
            } else {
                UiActionModifiers::CONTROL
            });
            let range = modifiers.contains(UiActionModifiers::SHIFT);
            return Some(actions::result(session.command(move |session| {
                session.select_hierarchy_row(&key, additive, range)
            })?));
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
        let Some(element) = elements
            .get(tree.element())
            .and_then(|element| snapshot.element(element))
        else {
            return;
        };
        let Some(rect) = element.rect.get() else {
            return;
        };
        // Slint's row keeps the pointer captured and clamps it to the first or
        // last row, so a drag keeps a target anywhere in the window.
        let Some(target) = tree_drop_target(
            0,
            point[1] - rect.y + element.scroll_y,
            20.0,
            tree.count(model),
        ) else {
            return;
        };
        // Nor does a drop land on one.
        if tree == Tree::Structure
            && asset_structure::rows(model)
                .1
                .get(target.index)
                .is_none_or(|shown| shown.row.id.is_empty())
        {
            return;
        }
        self.target = Some(target);
    }

    /// The hierarchy row a press holds and, once it drags, where it would land.
    pub fn hierarchy_press(&self) -> Option<(&str, Option<TreeDropTarget>)> {
        self.press(Tree::Hierarchy)
    }

    /// The structure row a press holds and, once it drags, where it would land.
    pub fn structure_press(&self) -> Option<(&str, Option<TreeDropTarget>)> {
        self.press(Tree::Structure)
    }

    fn press(&self, tree: Tree) -> Option<(&str, Option<TreeDropTarget>)> {
        self.capture
            .as_ref()
            .filter(|capture| capture.tree == tree)
            .map(|_| (self.gesture.target.as_str(), self.target))
    }
}
