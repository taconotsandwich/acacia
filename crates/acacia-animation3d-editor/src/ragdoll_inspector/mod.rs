//! Custom Inspector GUI for `acacia.animation.RagdollMapping3D`: chooses
//! `RecoveryRootBone` and each row's bone by name from `Animation.SkeletonBones`,
//! edits row bodies and physics weights, and adds, reorders and removes rows
//! through undoable inspector routes.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use acacia_editor_rs::{ComponentEditor, Document, EditorContext, EditorEventKind, InspectorGui, component_editor};
use acacia_ui_api::{UICollectionKey, UIEvent, UIPropertyId, UIValue};

pub(crate) mod model;

use model::{RagdollInspectorError, RagdollInspectorModel};

acacia_editor_rs::package_asset!("ragdoll-mapping.html");

const DOCUMENT: &str = "package://acacia-animation3d/ragdoll-mapping.html";

const ID_RECOVERY_ROOT: &str = "ragdoll-recovery-root";
const ID_RECOVERY_ROOT_INPUT: &str = "ragdoll-recovery-root-input";
const ID_ADD_ROW: &str = "ragdoll-add-row";
const ID_ROW_SELECT: &str = "ragdoll-row-select";
const ID_ROW_UP: &str = "ragdoll-row-up";
const ID_ROW_DOWN: &str = "ragdoll-row-down";
const ID_ROW_REMOVE: &str = "ragdoll-row-remove";
const ID_ROW_BONE: &str = "ragdoll-row-bone";
const ID_ROW_BONE_INPUT: &str = "ragdoll-row-bone-input";
const ID_ROW_BODY: &str = "ragdoll-row-body";
const ID_ROW_WEIGHT: &str = "ragdoll-row-weight";

#[derive(Default)]
struct RagdollMapping3DEditor {
    subscriptions: RefCell<Vec<u64>>,
}

struct SectionState {
    model: RefCell<RagdollInspectorModel>,
    busy: Cell<bool>,
}

impl SectionState {
    fn new(node: &str) -> Rc<Self> {
        Rc::new(Self {
            model: RefCell::new(RagdollInspectorModel::empty(node)),
            busy: Cell::new(false),
        })
    }

    fn run_action(
        &self,
        gui: &InspectorGui<RagdollMapping3DEditor>,
        act: impl FnOnce(
            &mut RagdollInspectorModel,
            &mut dyn FnMut(&str, serde_json::Value) -> Result<serde_json::Value, String>,
        ) -> Result<(), RagdollInspectorError>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if self.busy.replace(true) {
            return Ok(());
        }
        let result = (|| {
            let mut snapshot_model = self.model.borrow().clone();
            let mut invoke = |route: &str, args: serde_json::Value| invoke_route(route, args);
            act(&mut snapshot_model, &mut invoke)?;
            *self.model.borrow_mut() = snapshot_model;
            if let Some(doc) = gui.document()? {
                let model = self.model.borrow().clone();
                model.paint(&doc)?;
            }
            Ok(())
        })();
        self.busy.set(false);
        result
    }

    fn refresh_mounted(&self, doc: &Document) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if self.busy.replace(true) {
            return Ok(());
        }
        let result = (|| {
            let mut snapshot_model = self.model.borrow().clone();
            let mut invoke = |route: &str, args: serde_json::Value| invoke_route(route, args);
            snapshot_model.refresh(&mut invoke)?;
            *self.model.borrow_mut() = snapshot_model.clone();
            snapshot_model.paint(doc)?;
            Ok(())
        })();
        self.busy.set(false);
        result
    }

    fn refresh_from_event(&self, gui: &InspectorGui<RagdollMapping3DEditor>) {
        if self.busy.get() {
            return;
        }
        let Ok(Some(doc)) = gui.document() else {
            return;
        };
        let _ = self.refresh_mounted(&doc);
    }
}

#[component_editor("acacia.animation.RagdollMapping3D")]
impl ComponentEditor for RagdollMapping3DEditor {
    fn create_inspector_gui(&self, gui: &InspectorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.clear_subscriptions();
        gui.load(DOCUMENT)?;
        let state = SectionState::new(gui.node());

        {
            let state = state.clone();
            gui.on_mounted(move |_, _, doc| state.refresh_mounted(doc))?;
        }
        {
            let state = state.clone();
            gui.on_action(ID_ADD_ROW, move |_, gui, event| {
                if event.event_type() != "click" {
                    return Ok(());
                }
                state.run_action(gui, |model, invoke| model.add_row(invoke))
            })?;
        }
        {
            let state = state.clone();
            gui.on_action(ID_ROW_SELECT, move |_, gui, event| {
                if event.event_type() != "click" {
                    return Ok(());
                }
                let Some(row) = row_index(event) else {
                    return Ok(());
                };
                state.run_action(gui, |model, _| {
                    model.select_row(row);
                    Ok(())
                })
            })?;
        }
        {
            let state = state.clone();
            gui.on_action(ID_ROW_UP, move |_, gui, event| {
                if event.event_type() != "click" {
                    return Ok(());
                }
                let Some(row) = row_index(event) else {
                    return Ok(());
                };
                state.run_action(gui, |model, invoke| model.move_row(row, -1, invoke))
            })?;
        }
        {
            let state = state.clone();
            gui.on_action(ID_ROW_DOWN, move |_, gui, event| {
                if event.event_type() != "click" {
                    return Ok(());
                }
                let Some(row) = row_index(event) else {
                    return Ok(());
                };
                state.run_action(gui, |model, invoke| model.move_row(row, 1, invoke))
            })?;
        }
        {
            let state = state.clone();
            gui.on_action(ID_ROW_REMOVE, move |_, gui, event| {
                if event.event_type() != "click" {
                    return Ok(());
                }
                let Some(row) = row_index(event) else {
                    return Ok(());
                };
                state.run_action(gui, |model, invoke| model.remove_row(row, invoke))
            })?;
        }
        {
            let state = state.clone();
            gui.on_action(ID_RECOVERY_ROOT, move |_, gui, event| {
                let Some(index) = selected_index(event) else {
                    return Ok(());
                };
                state.run_action(gui, |model, invoke| model.set_recovery_root_from_option(index, invoke))
            })?;
        }
        {
            let state = state.clone();
            gui.on_action(ID_RECOVERY_ROOT_INPUT, move |_, gui, event| {
                let Some(text) = committed_text(event) else {
                    return Ok(());
                };
                state.run_action(gui, |model, invoke| model.set_recovery_root_text(&text, invoke))
            })?;
        }
        {
            let state = state.clone();
            gui.on_action(ID_ROW_BONE, move |_, gui, event| {
                let Some(index) = selected_index(event) else {
                    return Ok(());
                };
                state.run_action(gui, |model, invoke| model.set_selected_bone_from_option(index, invoke))
            })?;
        }
        {
            let state = state.clone();
            gui.on_action(ID_ROW_BONE_INPUT, move |_, gui, event| {
                let Some(text) = committed_text(event) else {
                    return Ok(());
                };
                state.run_action(gui, |model, invoke| model.set_selected_bone_text(&text, invoke))
            })?;
        }
        {
            let state = state.clone();
            gui.on_action(ID_ROW_BODY, move |_, gui, event| {
                let Some(index) = selected_index(event) else {
                    return Ok(());
                };
                state.run_action(gui, |model, invoke| model.set_selected_body_from_option(index, invoke))
            })?;
        }
        {
            let state = state.clone();
            gui.on_action(ID_ROW_WEIGHT, move |_, gui, event| {
                let Some(text) = committed_text(event) else {
                    return Ok(());
                };
                state.run_action(gui, |model, invoke| model.set_selected_weight_text(&text, invoke))
            })?;
        }

        let context = EditorContext::current()?;
        let mut subscriptions = self.subscriptions.borrow_mut();
        for kind in [
            EditorEventKind::WorldChanged,
            EditorEventKind::HierarchyChanged,
            EditorEventKind::UndoChanged,
            EditorEventKind::AssetsChanged,
        ] {
            let state = state.clone();
            let gui = gui.clone();
            subscriptions.push(context.subscribe(kind, move |_| state.refresh_from_event(&gui))?);
        }
        Ok(())
    }

    fn on_disable(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.clear_subscriptions();
        Ok(())
    }
}

impl RagdollMapping3DEditor {
    fn clear_subscriptions(&self) {
        let ids = std::mem::take(&mut *self.subscriptions.borrow_mut());
        if ids.is_empty() {
            return;
        }
        if let Ok(context) = EditorContext::current() {
            for id in ids {
                context.events.unsubscribe(id);
            }
        }
    }
}

fn invoke_route(route: &str, arguments: serde_json::Value) -> Result<serde_json::Value, String> {
    EditorContext::current()
        .and_then(|context| context.invoke(route, arguments))
        .map_err(|error| error.to_string())
}

fn row_index(event: &UIEvent) -> Option<usize> {
    match event.collection_key()? {
        UICollectionKey::Integer(value) => usize::try_from(*value).ok(),
        UICollectionKey::Text(value) => value.parse::<usize>().ok(),
    }
}

fn selected_index(event: &UIEvent) -> Option<i64> {
    if event.changed() != Some(UIPropertyId::SELECTED_INDEX) {
        return None;
    }
    match &event.as_input()?.value {
        UIValue::Integer(index) => Some(*index),
        _ => None,
    }
}

fn committed_text(event: &UIEvent) -> Option<String> {
    if event.changed() != Some(UIPropertyId::TEXT) {
        return None;
    }
    match &event.as_input()?.value {
        UIValue::Text(text) => Some(text.clone()),
        _ => None,
    }
}

#[cfg(test)]
#[path = "../tests/ragdoll_inspector.rs"]
mod tests;
