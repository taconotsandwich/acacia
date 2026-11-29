use std::collections::HashMap;

use crate::pose_layers::{PoseLayerKind, PoseLayerRow, pose_layer_stack};
use crate::pose_preview::{ANIMATION_GRAPH_DOMAIN_KEY, PoseMaskView};
use crate::session::PoseMaskEditing;
use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession,
};
use acacia_editor::state::EditorPanelSnapshot;
use acacia_editor_host::session_thread::SessionHandle;
use acacia_graph_editor::session::GraphEditing;
#[cfg(feature = "graph")]
use acacia_graph_editor::snapshot::GraphSnapshot;
use acacia_ui::script::{UiActionEvent, UiCollectionRow, UiCollectionRows, UiPresentationCommands};
use acacia_ui_api::{UiDocumentInstanceId, UiElementId, UiEventId, UiEventPhase};

use acacia_editor_ui::presentation::{flag, text};

/// The text fields of a panel's rows, which commit what they hold when left. One
/// left unchanged edits nothing, and one the edit refuses goes back to its row.
#[derive(Clone, Default)]
pub(super) struct Drafts {
    /// What each field started from and holds now.
    held: HashMap<String, (String, String)>,
    replacements: Vec<(UiElementId, String)>,
}

impl Drafts {
    /// Keep up with `event` on a field whose row shows `current`, running `commit`
    /// when a changed text is committed.
    pub(super) fn follow(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
        current: impl Fn(&EditorPanelSnapshot) -> Option<String>,
        commit: impl FnOnce(&mut EditorSession, String) -> EditorCommandResult + Send + 'static,
    ) -> Option<Result<(), String>> {
        let key = format!(
            "{}\n{}",
            event.authored_id(),
            event.item_text_key().unwrap_or_default()
        );
        let mut result = Ok(());
        let mut back_to_row = false;
        match event.what() {
            (UiEventId::Focus, UiEventPhase::Start) => {
                let value = event.text()?.to_owned();
                self.held.insert(key, (value.clone(), value));
            }
            (UiEventId::Change, UiEventPhase::End) => {
                self.held.entry(key).or_default().1 = event.text()?.to_owned();
            }
            (UiEventId::Submit, UiEventPhase::End) | (UiEventId::Focus, UiEventPhase::End) => {
                if let Some((_, draft)) = self
                    .held
                    .remove(&key)
                    .filter(|(original, draft)| draft != original)
                {
                    let done = session.command(move |session| commit(session, draft))?;
                    session.with_services(|services| services.render().request_asset_preview(3));
                    result = acacia_editor_ui::actions::result(done);
                    back_to_row = result.is_err();
                }
            }
            (UiEventId::Submit, UiEventPhase::Cancel) => {
                self.held.remove(&key);
                back_to_row = true;
            }
            (UiEventId::Mount, UiEventPhase::End) => {
                self.held.remove(&key);
            }
            _ => {}
        }
        if back_to_row && let Some(value) = current(&session.read().snapshot) {
            self.replacements.push((event.source(), value));
        }
        Some(result)
    }

    pub(super) fn publish(&mut self, commands: &mut UiPresentationCommands) {
        for (element, value) in self.replacements.drain(..) {
            commands.declare_access(element);
            commands.set_text(element, &value);
            commands.release_access(element);
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct PoseLayers {
    weights: Drafts,
}

impl PoseLayers {
    pub(super) fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        collections: &mut UiCollectionRows,
    ) {
        self.weights.publish(commands);
        let stack = snapshot
            .graph_panel()
            .graph_editor
            .as_ref()
            .filter(|graph| graph.document.domain.key.as_str() == ANIMATION_GRAPH_DOMAIN_KEY)
            .map(pose_layer_stack)
            .unwrap_or_default();
        let mask = snapshot.extensions.get::<PoseMaskView>();
        let layered = stack.iter().any(|row| row.kind != PoseLayerKind::Base);
        flag(
            commands,
            document,
            "pose-layers-visible",
            layered && mask.is_none(),
        );
        flag(commands, document, "pose-mask-open", mask.is_some());
        text(
            commands,
            document,
            "pose-mask-title",
            mask.map_or("", |mask| mask.title.as_str()),
        );
        text(
            commands,
            document,
            "pose-mask-status",
            mask.map_or("", |mask| mask.status.as_str()),
        );
        let rows = stack
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let moves = row.kind != PoseLayerKind::Base;
                let beneath = stack.get(index + 1).map(|below| below.kind);
                UiCollectionRow::new(row.node.to_string())
                    .text("label", layer_label(row))
                    .flag("can-up", moves && index > 0)
                    .flag(
                        "can-down",
                        moves && beneath.is_some_and(|kind| kind != PoseLayerKind::Base),
                    )
                    .flag("can-mask", row.mask.is_some())
            })
            .collect();
        collections.publish(commands, document, "pose-layers", rows);
        collections.publish(
            commands,
            document,
            "pose-mask-bones",
            mask.map(bone_rows).unwrap_or_default(),
        );
    }

    pub(super) fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        let id = event.authored_id().to_string();
        if !id.starts_with("pose-layer-") && !id.starts_with("pose-mask-") {
            return None;
        }
        let row = event.item_text_key().unwrap_or_default().to_string();
        if id == "pose-mask-weight" {
            let bone = row.parse::<usize>().ok()?;
            return self.weights.follow(
                event,
                session,
                move |snapshot| {
                    let weight = snapshot
                        .extensions
                        .get::<PoseMaskView>()?
                        .bones
                        .get(bone)?
                        .weight;
                    Some(weight.to_string())
                },
                move |session, value| session.set_pose_mask_weight(bone, &value),
            );
        }
        if event.what() != (UiEventId::Command, UiEventPhase::End) {
            return None;
        }
        let result = session.command(move |session| command(session, &id, &row))?;
        session.with_services(|services| services.render().request_asset_preview(3));
        Some(acacia_editor_ui::actions::result(result))
    }
}

fn command(session: &mut EditorSession, id: &str, row: &str) -> EditorCommandResult {
    match id {
        "pose-layer-up" => session.move_pose_layer(row, true),
        "pose-layer-down" => session.move_pose_layer(row, false),
        "pose-layer-mask" => session.open_pose_mask(row),
        "pose-layer-reveal" => session
            .graphs_mut()
            .select_graph_element_by_id("node", row, false),
        "pose-mask-all" => session.fill_pose_mask(1.0),
        "pose-mask-none" => session.fill_pose_mask(0.0),
        "pose-mask-remove" => session.remove_pose_mask(),
        "pose-mask-close" => session.close_pose_mask(),
        "pose-mask-bone" | "pose-mask-spread" => match row.parse() {
            Ok(bone) if id == "pose-mask-bone" => session.select_pose_mask_bone(bone),
            Ok(bone) => session.spread_pose_mask_weight(bone),
            Err(_) => no_bone(),
        },
        _ => no_bone(),
    }
}

fn no_bone() -> EditorCommandResult {
    EditorCommandResult::failed(
        "The skeleton has no such bone.",
        "animation",
        EditorCommandErrorKind::Validation,
        vec![EditorRefreshHint::Inspector],
    )
}

fn layer_label(row: &PoseLayerRow) -> String {
    let source = row.source.as_deref().unwrap_or("nothing");
    let alpha = row.alpha.as_deref().unwrap_or("nothing");
    let mask = match row.mask {
        Some(0) | None => "no mask".to_owned(),
        Some(weights) => format!("{weights} mask weights"),
    };
    let title = &row.title;
    match row.kind {
        PoseLayerKind::Layer => format!("{title}: {source}, by {alpha}, {mask}"),
        PoseLayerKind::Additive => {
            format!("{title}: adds {source} against the rest pose, by {alpha}")
        }
        PoseLayerKind::Slot => format!("{title}: montages, {mask}"),
        PoseLayerKind::Base => format!("{title}: the base pose"),
    }
}

fn bone_rows(mask: &PoseMaskView) -> Vec<UiCollectionRow> {
    mask.bones
        .iter()
        .map(|bone| {
            UiCollectionRow::new(bone.index.to_string())
                .text(
                    "label",
                    format!("{}{}", "\u{a0}\u{a0}".repeat(bone.depth), bone.name),
                )
                .text("weight", bone.weight.to_string())
                .text("class", if bone.selected { "selected" } else { "" })
                .flag("has-children", bone.has_children)
        })
        .collect()
}
