use std::collections::BTreeMap;

use acacia_core::{Asset, AssetId};
use acacia_editor::{
    presentation::retarget::{bone_label, stamp},
    retarget_authoring::{
        BonePath, RetargetBoneMapping, RetargetEditorSnapshot, RetargetMap, RetargetMapEdit,
        RetargetRootMotion, RetargetTranslation, Skeleton, UnmappedBonePolicy,
    },
    session::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession},
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{UiActionEvent, UiCollectionRow, UiCollectionRows, UiPresentationCommands};
use acacia_ui_api::{UiDocumentInstanceId, UiEventId, UiEventPhase};

use crate::presentation::{flag, text};

#[derive(Clone, Default)]
pub(super) struct Retarget {
    stamp: String,
    drafts: BTreeMap<String, (String, String)>,
    name: String,
}

impl Retarget {
    pub(super) fn cancel(&mut self) {
        self.drafts.clear();
    }

    pub(super) fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        collections: &mut UiCollectionRows,
    ) {
        let view = snapshot.retarget_panel.as_ref();
        self.stamp = view.map(stamp).unwrap_or_default();
        let selected = snapshot.assets.iter().any(|asset| {
            asset.id == snapshot.selected_asset_id
                && asset.kind == RetargetMap::TYPE_NAME
                && !asset.path.contains('#')
                && asset.path.ends_with(".acaciadata")
        });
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
        text(commands, document, "retarget-create-name", &self.name);
        let Some(view) = view else {
            collections.publish(commands, document, "retarget-mappings", Vec::new());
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
            let id = id.to_string();
            let label = snapshot
                .assets
                .iter()
                .find(|asset| asset.id == id)
                .map_or(id.as_str(), |asset| asset.path.as_str());
            text(commands, document, key, label);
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
            let value = self
                .drafts
                .get(key)
                .map(|draft| draft.0.clone())
                .unwrap_or_else(|| value.to_string());
            text(commands, document, key, &value);
        }
        text(
            commands,
            document,
            "retarget-clip",
            &view.preview.as_ref().map_or_else(
                || "Choose source clip".to_owned(),
                |preview| {
                    snapshot
                        .assets
                        .iter()
                        .find(|asset| asset.id == preview.clip_id.to_string())
                        .map_or_else(|| preview.clip_id.to_string(), |asset| asset.path.clone())
                },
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
                    let root = view.descriptor.root_motion.as_ref().is_some_and(|root| {
                        root.source == mapping.source && root.target == mapping.target
                    });
                    UiCollectionRow::new(index.to_string())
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
                        .text(
                            "root",
                            if root {
                                "Root motion: yes"
                            } else {
                                "Root motion: no"
                            },
                        )
                })
                .collect(),
        );
    }

    pub(super) fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        let id = event.authored_id();
        if !id.starts_with("retarget-") {
            return None;
        }
        if id == "retarget-create-name" {
            if event.what() == (UiEventId::Change, UiEventPhase::End) {
                self.name = event.text()?.to_owned();
            }
            return Some(Ok(()));
        }
        if matches!(
            event.what(),
            (UiEventId::Focus, UiEventPhase::Start) | (UiEventId::Change, UiEventPhase::End)
        ) {
            if let Some(value) = event.text() {
                let draft = self
                    .drafts
                    .entry(id.to_owned())
                    .or_insert_with(|| (value.to_owned(), self.stamp.clone()));
                if event.what() == (UiEventId::Change, UiEventPhase::End) {
                    draft.0 = value.to_owned();
                }
            }
            return Some(Ok(()));
        }
        if matches!(
            event.what(),
            (UiEventId::Submit, UiEventPhase::Cancel) | (UiEventId::Mount, UiEventPhase::End)
        ) {
            self.drafts.remove(id);
            return Some(Ok(()));
        }
        let (value, expected) = if matches!(
            event.what(),
            (UiEventId::Submit, UiEventPhase::End) | (UiEventId::Focus, UiEventPhase::End)
        ) {
            self.drafts.remove(id)?
        } else if event.what() == (UiEventId::Command, UiEventPhase::End) {
            (String::new(), self.stamp.clone())
        } else {
            return None;
        };
        let id = id.to_owned();
        let index = event
            .item_text_key()
            .and_then(|key| key.parse::<usize>().ok());
        let name = self.name.clone();
        let result = session.command(move |session| {
            match command(session, &expected, &id, index, &value, &name) {
                Ok(result) => result,
                Err(message) => EditorCommandResult::failed(
                    message,
                    "retarget",
                    EditorCommandErrorKind::Validation,
                    vec![EditorRefreshHint::Inspector],
                ),
            }
        })?;
        session.with_services(|services| services.render().request_asset_preview(3));
        Some(crate::actions::result(result))
    }
}

fn number(value: &str) -> Result<f32, String> {
    value
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|value| value.is_finite())
        .ok_or_else(|| "Enter a finite number.".into())
}

fn next_asset(
    snapshot: &EditorPanelSnapshot,
    kind: &str,
    current: Option<AssetId>,
) -> Result<AssetId, String> {
    let assets: Vec<_> = snapshot
        .assets
        .iter()
        .filter(|asset| asset.kind == kind)
        .collect();
    let current = current.map(|id| id.to_string());
    let next = current
        .and_then(|id| assets.iter().position(|asset| asset.id == id))
        .map_or(0, |index| index + 1);
    let asset = assets
        .get(next % assets.len().max(1))
        .ok_or("No matching imported assets are available.")?;
    asset
        .id
        .parse()
        .map_err(|_| "Invalid asset identity.".into())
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
        "retarget-clip" => {
            let clip = next_asset(
                &snapshot,
                acacia_editor::retarget_authoring::AnimationClip3D::TYPE_NAME,
                view.preview.as_ref().map(|preview| preview.clip_id),
            )?;
            return Ok(session.set_retarget_preview_clip(clip));
        }
        "retarget-time" => return Ok(session.scrub_retarget_preview(number(value)?)),
        _ => {}
    }
    let edit = match id {
        "retarget-source" => RetargetMapEdit::SourceSkeleton(next_asset(
            &snapshot,
            Skeleton::TYPE_NAME,
            Some(view.descriptor.source_skeleton),
        )?),
        "retarget-target" => RetargetMapEdit::TargetSkeleton(next_asset(
            &snapshot,
            Skeleton::TYPE_NAME,
            Some(view.descriptor.target_skeleton),
        )?),
        "retarget-scale" => RetargetMapEdit::TranslationScale(number(value)?),
        "retarget-unmapped" => RetargetMapEdit::UnmappedBones(
            if view.descriptor.unmapped_bones == UnmappedBonePolicy::Reject {
                UnmappedBonePolicy::RestPose
            } else {
                UnmappedBonePolicy::Reject
            },
        ),
        "retarget-add" => RetargetMapEdit::AppendMapping(RetargetBoneMapping {
            source: BonePath(Vec::new()),
            target: BonePath(Vec::new()),
            optional: false,
            translation: RetargetTranslation::RestPose,
            relative_scale: false,
        }),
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
        _ => mapping_edit(&view, id, index.ok_or("Select a mapping row.")?)?,
    };
    Ok(session.edit_retarget_map(edit))
}

fn mapping_edit(
    view: &RetargetEditorSnapshot,
    id: &str,
    index: usize,
) -> Result<RetargetMapEdit, String> {
    let mut mapping = view
        .descriptor
        .mappings
        .get(index)
        .cloned()
        .ok_or("Mapping no longer exists.")?;
    match id {
        "retarget-remove" => return Ok(RetargetMapEdit::RemoveMapping { index }),
        "retarget-root" => {
            let active =
                view.descriptor.root_motion.as_ref().is_some_and(|root| {
                    root.source == mapping.source && root.target == mapping.target
                });
            return Ok(RetargetMapEdit::RootMotion((!active).then_some(
                RetargetRootMotion {
                    source: mapping.source,
                    target: mapping.target,
                },
            )));
        }
        "retarget-bone-source" | "retarget-bone-target" => {
            let source = id == "retarget-bone-source";
            let pose = if source {
                view.source_skeleton.as_ref()
            } else {
                view.target_skeleton.as_ref()
            }
            .ok_or("Validate the imported skeletons first.")?;
            let path = if source {
                &mut mapping.source
            } else {
                &mut mapping.target
            };
            let next = pose
                .bones
                .iter()
                .position(|bone| bone.path == path.0)
                .map_or(0, |index| index + 1);
            *path = BonePath(
                pose.bones
                    .get(next % pose.bones.len().max(1))
                    .ok_or("Skeleton has no bones.")?
                    .path
                    .clone(),
            );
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
