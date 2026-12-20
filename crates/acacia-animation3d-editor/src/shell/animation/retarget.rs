use crate::{
    presentation::retarget::{bone_label, diagnostics, stamp},
    retarget_authoring::{
        BonePath, RetargetBoneMapping, RetargetEditorSnapshot, RetargetMap, RetargetMapEdit, RetargetRootMotion,
        RetargetTranslation, Skeleton, UnmappedBonePolicy,
    },
    session::RetargetEditing,
};
use acacia_core::{Asset, AssetId};
use acacia_editor::{
    session::{EditorCommandResult, EditorSession},
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::UIDocumentInstanceId;
use acacia_ui_script::{UICollectionRow, UICollectionRows, UIEvent, UIPresentationCommands};

use acacia_editor_ui::presentation::{flag, text};

use super::{
    DraftFieldAction, DraftFieldTracker, asset_path_label, is_editable_acaciadata_selected, parse_finite_f32 as number,
    run_preview_action,
};

mod chains;
mod references;
pub(super) use references::reference_field;

#[derive(Clone, Default)]
pub(super) struct Retarget {
    fields: DraftFieldTracker,
}

impl Retarget {
    pub(super) fn cancel(&mut self) {
        self.fields.cancel();
    }

    pub(super) fn publish(
        &mut self,
        commands: &mut UIPresentationCommands,
        document: UIDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        collections: &mut UICollectionRows,
    ) {
        let view = snapshot.extensions.get::<RetargetEditorSnapshot>();
        self.fields.set_stamp(view.map(stamp).unwrap_or_default());
        let selected = is_editable_acaciadata_selected::<RetargetMap>(snapshot);
        for (key, value) in [
            ("retarget-open", view.is_some()),
            ("retarget-closed", view.is_none()),
            ("retarget-selected", selected),
            (
                "retarget-apply",
                view.is_some_and(|view| view.dirty && view.validation.is_ok()),
            ),
            ("retarget-undo", view.is_some_and(|view| view.can_undo)),
            ("retarget-redo", view.is_some_and(|view| view.can_redo)),
        ] {
            flag(commands, document, key, value);
        }
        text(commands, document, "retarget-create-name", self.fields.name());
        let Some(view) = view else {
            for key in ["retarget-mappings", "retarget-chains", "retarget-diagnostics"] {
                collections.publish(commands, document, key, Vec::new());
            }
            return;
        };
        text(
            commands,
            document,
            "retarget-name",
            &view.source_path.display().to_string(),
        );
        text(
            commands,
            document,
            "retarget-status",
            match &view.validation {
                Ok(()) if view.dirty => "Valid draft. Apply saves one undoable asset edit.",
                Ok(()) => "Valid map. Imported skeletons are read-only.",
                Err(error) => error,
            },
        );
        for (key, id) in [
            ("retarget-source", view.descriptor.source_skeleton),
            ("retarget-target", view.descriptor.target_skeleton),
        ] {
            text(commands, document, key, &asset_path_label(snapshot, id));
        }
        text(
            commands,
            document,
            "retarget-unmapped",
            if view.descriptor.unmapped_bones == UnmappedBonePolicy::Reject {
                "Unmapped: reject"
            } else {
                "Unmapped: rest pose"
            },
        );
        let (x, y, z) = view.descriptor.rest_alignment.to_euler(glam::EulerRot::XYZ);
        let values = [
            ("retarget-scale", view.descriptor.translation_scale),
            ("retarget-alignment-x", x.to_degrees()),
            ("retarget-alignment-y", y.to_degrees()),
            ("retarget-alignment-z", z.to_degrees()),
            (
                "retarget-time",
                view.preview.as_ref().map_or(0.0, |preview| preview.time),
            ),
        ];
        for (key, value) in values {
            let value = self.fields.shown(key, value.to_string());
            text(commands, document, key, &value);
        }
        text(
            commands,
            document,
            "retarget-clip",
            &view.preview.as_ref().map_or_else(
                || "Choose source clip".to_owned(),
                |preview| asset_path_label(snapshot, preview.clip_id),
            ),
        );
        text(commands, document, "retarget-preview-status", &view.preview.as_ref().map_or_else(
            || "Asset Preview compares imported rest poses. Choose a clip, then enter a time to scrub mapped motion.".to_owned(),
            |preview| match &preview.pose {
                Ok(_) => format!("{:.3} / {:.3} s. Source: blue. Target: orange.", preview.time, preview.duration),
                Err(error) => error.clone(),
            },
        ));
        collections.publish(
            commands,
            document,
            "retarget-mappings",
            view.descriptor
                .mappings
                .iter()
                .enumerate()
                .map(|(index, mapping)| {
                    let (source, _) = bone_label(view.source_skeleton.as_ref(), &mapping.source.0);
                    let (target, _) = bone_label(view.target_skeleton.as_ref(), &mapping.target.0);
                    let root = view
                        .descriptor
                        .root_motion
                        .as_ref()
                        .is_some_and(|root| root.source == mapping.source && root.target == mapping.target);
                    UICollectionRow::new(index.to_string())
                        .text("source", source)
                        .text("target", target)
                        .text(
                            "optional",
                            if mapping.optional {
                                "Optional: yes"
                            } else {
                                "Optional: no"
                            },
                        )
                        .text(
                            "translation",
                            if mapping.translation == RetargetTranslation::ScaledDelta {
                                "Translation: delta"
                            } else {
                                "Translation: rest"
                            },
                        )
                        .text(
                            "scale",
                            if mapping.relative_scale {
                                "Scale: relative"
                            } else {
                                "Scale: rest"
                            },
                        )
                        .text("root", if root { "Root motion: yes" } else { "Root motion: no" })
                })
                .collect(),
        );
        let rows = chains::rows(view, self.fields.drafts());
        collections.publish(commands, document, "retarget-chains", rows);
        collections.publish(
            commands,
            document,
            "retarget-diagnostics",
            diagnostics(view, &snapshot.diagnostics)
                .into_iter()
                .map(|row| UICollectionRow::new(row.id).text("message", row.message))
                .collect(),
        );
    }

    pub(super) fn handle(
        &mut self,
        event: &UIEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), acacia_editor_ui::actions::ShellActionError>> {
        let id = event.authored_id();
        if !id.starts_with("retarget-") {
            return None;
        }
        if id == "retarget-create-name" {
            return self.fields.handle_create_name(event);
        }
        let index = acacia_editor_ui::ui_event::item_text_key(event).and_then(|key| key.parse::<usize>().ok());
        let draft_key = index.map_or_else(|| id.to_owned(), |index| format!("{id}\n{index}"));
        let (value, expected) = match self.fields.handle_field_event(event, &draft_key, true)? {
            DraftFieldAction::Pending => return Some(Ok(())),
            DraftFieldAction::Commit { value, expected } => (value, expected),
        };
        let id = id.to_owned();
        let name = self.fields.name().to_owned();
        run_preview_action(session, "retarget", true, move |session| {
            command(session, &expected, &id, index, &value, &name)
        })
    }
}

fn next_asset(snapshot: &EditorPanelSnapshot, kind: &str, current: Option<AssetId>) -> Result<AssetId, String> {
    let assets: Vec<_> = snapshot.assets.iter().filter(|asset| asset.kind == kind).collect();
    let current = current.map(|id| id.to_string());
    let next = current
        .and_then(|id| assets.iter().position(|asset| asset.id == id))
        .map_or(0, |index| index + 1);
    let asset = assets
        .get(next % assets.len().max(1))
        .ok_or("No matching imported assets are available.")?;
    asset.id.parse().map_err(|_| "Invalid asset identity.".into())
}

fn command(
    session: &mut EditorSession,
    expected: &str,
    id: &str,
    index: Option<usize>,
    value: &str,
    name: &str,
) -> Result<EditorCommandResult, String> {
    let snapshot = session.snapshot();
    if id == "retarget-open" {
        let asset = snapshot
            .selected_asset_id
            .parse()
            .map_err(|_| "Select an authored retarget map.")?;
        return Ok(session.open_retarget_map(asset));
    }
    if id == "retarget-create" {
        let source = next_asset(&snapshot, Skeleton::TYPE_NAME, None)?;
        let target = next_asset(&snapshot, Skeleton::TYPE_NAME, Some(source))?;
        return Ok(session.create_retarget_map(
            if name.trim().is_empty() {
                "Retarget"
            } else {
                name.trim()
            },
            source,
            target,
        ));
    }
    let view = session
        .retarget_snapshot()
        .filter(|view| stamp(view) == expected)
        .ok_or("The retarget draft changed. Retry using the refreshed controls.")?;
    match id {
        "retarget-apply" => return Ok(session.apply_retarget_map()),
        "retarget-discard" => return Ok(session.reload_retarget_map(true)),
        "retarget-close" => return Ok(session.close_retarget_map(false)),
        "retarget-undo" => return Ok(session.undo_retarget_draft()),
        "retarget-redo" => return Ok(session.redo_retarget_draft()),
        "retarget-validate" => return Ok(session.validate_retarget_map()),
        "retarget-match" => return Ok(session.retarget_match_exact_paths()),
        "retarget-time" => return Ok(session.scrub_retarget_preview(number(value)?)),
        _ => {}
    }
    let edit = match id {
        "retarget-scale" => RetargetMapEdit::TranslationScale(number(value)?),
        "retarget-unmapped" => {
            RetargetMapEdit::UnmappedBones(if view.descriptor.unmapped_bones == UnmappedBonePolicy::Reject {
                UnmappedBonePolicy::RestPose
            } else {
                UnmappedBonePolicy::Reject
            })
        }
        "retarget-add" => RetargetMapEdit::AppendMapping(RetargetBoneMapping {
            source: BonePath(Vec::new()),
            target: BonePath(Vec::new()),
            optional: false,
            translation: RetargetTranslation::RestPose,
            relative_scale: false,
        }),
        "retarget-add-chain" => RetargetMapEdit::AppendChain(chains::unset()),
        "retarget-alignment-x" | "retarget-alignment-y" | "retarget-alignment-z" => {
            let (x, y, z) = view.descriptor.rest_alignment.to_euler(glam::EulerRot::XYZ);
            let mut angles = [x, y, z];
            let axis = match id {
                "retarget-alignment-x" => 0,
                "retarget-alignment-y" => 1,
                _ => 2,
            };
            angles[axis] = number(value)?.to_radians();
            RetargetMapEdit::RestAlignment(glam::Quat::from_euler(
                glam::EulerRot::XYZ,
                angles[0],
                angles[1],
                angles[2],
            ))
        }
        _ if chains::owns(id) => chains::edit(&view, id, index.ok_or("Select a chain row.")?, value)?,
        _ => mapping_edit(&view, id, index.ok_or("Select a mapping row.")?)?,
    };
    Ok(session.edit_retarget_map(edit))
}

fn mapping_edit(view: &RetargetEditorSnapshot, id: &str, index: usize) -> Result<RetargetMapEdit, String> {
    let mut mapping = view
        .descriptor
        .mappings
        .get(index)
        .cloned()
        .ok_or("Mapping no longer exists.")?;
    match id {
        "retarget-remove" => return Ok(RetargetMapEdit::RemoveMapping { index }),
        "retarget-root" => {
            let active = view
                .descriptor
                .root_motion
                .as_ref()
                .is_some_and(|root| root.source == mapping.source && root.target == mapping.target);
            return Ok(RetargetMapEdit::RootMotion((!active).then_some(RetargetRootMotion {
                source: mapping.source,
                target: mapping.target,
            })));
        }
        "retarget-optional" => mapping.optional = !mapping.optional,
        "retarget-translation" => {
            mapping.translation = if mapping.translation == RetargetTranslation::ScaledDelta {
                RetargetTranslation::RestPose
            } else {
                RetargetTranslation::ScaledDelta
            }
        }
        "retarget-relative-scale" => mapping.relative_scale = !mapping.relative_scale,
        _ => return Err("Unknown retarget action.".into()),
    }
    Ok(RetargetMapEdit::SetMapping { index, mapping })
}
