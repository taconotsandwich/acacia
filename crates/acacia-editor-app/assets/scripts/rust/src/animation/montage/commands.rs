//! What each control of the montage panel does to the session.

use acacia_animation3d_editor::{
    montage_authoring::{
        BlendCurve, BlendParams, ClipSource, MontageEdit, MontageEditorSnapshot,
        MontageEventDescriptor, MontageInterruption, MontagePreviewAction,
        MontageSectionDescriptor, PlaybackStop, SlotReplacement,
    },
    presentation::montage::stamp,
    retarget_authoring::{AnimationClip3D, RetargetMap},
    session::MontageEditing,
};
use acacia_core::{Asset, AssetId};
use acacia_editor::{
    session::{EditorCommandResult, EditorSession},
    state::EditorPanelSnapshot,
};

fn next_curve(curve: BlendCurve) -> BlendCurve {
    match curve {
        BlendCurve::Linear => BlendCurve::EaseIn,
        BlendCurve::EaseIn => BlendCurve::EaseOut,
        BlendCurve::EaseOut => BlendCurve::EaseInOut,
        BlendCurve::EaseInOut => BlendCurve::Linear,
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

/// The asset after `current` among those of `kind`, by position in the browser.
fn next_asset(
    snapshot: &EditorPanelSnapshot,
    kind: &str,
    current: Option<AssetId>,
) -> Result<Option<AssetId>, String> {
    let assets: Vec<_> = snapshot
        .assets
        .iter()
        .filter(|asset| asset.kind == kind)
        .collect();
    let current = current.map(|id| id.to_string());
    let next = current
        .and_then(|id| assets.iter().position(|asset| asset.id == id))
        .map_or(0, |index| index + 1);
    assets
        .get(next)
        .map(|asset| {
            asset
                .id
                .parse()
                .map_err(|_| "Invalid asset identity.".to_owned())
        })
        .transpose()
}

pub(super) fn command(
    session: &mut EditorSession,
    expected: &str,
    id: &str,
    row: Option<&str>,
    value: &str,
    name: &str,
) -> Result<EditorCommandResult, String> {
    let snapshot = session.snapshot();
    if id == "montage-load" {
        let asset = snapshot
            .selected_asset_id
            .parse()
            .map_err(|_| "Select an authored montage.")?;
        return Ok(session.open_montage(asset));
    }
    if id == "montage-create" {
        // The selected clip, or else the first one imported.
        let clip = snapshot
            .assets
            .iter()
            .find(|asset| {
                asset.id == snapshot.selected_asset_id && asset.kind == AnimationClip3D::TYPE_NAME
            })
            .map(|asset| asset.id.parse().map_err(|_| "Invalid asset identity."))
            .transpose()?;
        let clip = match clip {
            Some(clip) => clip,
            None => next_asset(&snapshot, AnimationClip3D::TYPE_NAME, None)?
                .ok_or("Import an animation clip before creating a montage.")?,
        };
        let name = name.trim();
        return Ok(session.create_montage(if name.is_empty() { "Montage" } else { name }, clip));
    }
    let view = session
        .montage_snapshot()
        .filter(|view| stamp(view) == expected)
        .ok_or("The montage draft changed. Retry using the refreshed controls.")?;
    let descriptor = &view.descriptor;
    let interruption = descriptor.interruption;
    let edit = match id {
        "montage-apply" => return Ok(session.apply_montage()),
        "montage-discard" => return Ok(session.reload_montage(true)),
        "montage-close" => return Ok(session.close_montage(false)),
        "montage-undo" => return Ok(session.undo_montage_draft()),
        "montage-redo" => return Ok(session.redo_montage_draft()),
        "montage-time" => return Ok(session.scrub_montage_preview(number(value)?)),
        "montage-preview-restart" => return Ok(session.restart_montage_preview()),
        "montage-preview-interrupt" => {
            return Ok(session.request_montage_preview(MontagePreviewAction::Interrupt));
        }
        "montage-preview-stop" => {
            let stop = MontagePreviewAction::Stop(PlaybackStop::BlendOut);
            return Ok(session.request_montage_preview(stop));
        }
        "montage-preview-stop-now" => {
            let stop = MontagePreviewAction::Stop(PlaybackStop::Immediate);
            return Ok(session.request_montage_preview(stop));
        }
        "montage-slot" => MontageEdit::Slot(value.trim().to_owned()),
        "montage-root-motion" => MontageEdit::RootMotion(!descriptor.root_motion),
        "montage-blend-in" => MontageEdit::BlendIn(BlendParams {
            duration: number(value)?,
            ..descriptor.blend_in
        }),
        "montage-blend-out" => MontageEdit::BlendOut(BlendParams {
            duration: number(value)?,
            ..descriptor.blend_out
        }),
        "montage-blend-in-curve" => MontageEdit::BlendIn(BlendParams {
            curve: next_curve(descriptor.blend_in.curve),
            ..descriptor.blend_in
        }),
        "montage-blend-out-curve" => MontageEdit::BlendOut(BlendParams {
            curve: next_curve(descriptor.blend_out.curve),
            ..descriptor.blend_out
        }),
        "montage-trigger" => MontageEdit::BlendOutTrigger(number(value)?),
        "montage-replacement" => MontageEdit::Interruption(MontageInterruption {
            replacement: match interruption.replacement {
                SlotReplacement::BlendOut => SlotReplacement::Cut,
                SlotReplacement::Cut => SlotReplacement::Reject,
                SlotReplacement::Reject => SlotReplacement::BlendOut,
            },
            ..interruption
        }),
        "montage-owner-exit" => MontageEdit::Interruption(MontageInterruption {
            on_owner_exit: match interruption.on_owner_exit {
                PlaybackStop::BlendOut => PlaybackStop::Immediate,
                PlaybackStop::Immediate => PlaybackStop::BlendOut,
            },
            ..interruption
        }),
        "montage-add-section" => MontageEdit::AddSection(new_section(&view)?),
        _ if id.starts_with("montage-event-") => event_edit(&view, id, row, value)?,
        "montage-preview-jump" => {
            let to = section_at(&view, row)?.1.name.clone();
            return Ok(session.request_montage_preview(MontagePreviewAction::JumpTo(to)));
        }
        "montage-preview-queue" => {
            let to = section_at(&view, row)?.1.name.clone();
            let from = view
                .preview
                .as_ref()
                .ok()
                .and_then(|preview| preview.active.as_ref())
                .ok_or("Nothing is playing to queue after.")?
                .section
                .clone();
            return Ok(
                session.request_montage_preview(MontagePreviewAction::QueueNext { from, to })
            );
        }
        _ => section_edit(&snapshot, &view, id, row, value)?,
    };
    Ok(session.edit_montage(edit))
}

/// A new section continues the last one's clip, under a name no section has.
fn new_section(view: &MontageEditorSnapshot) -> Result<MontageSectionDescriptor, String> {
    let sections = &view.descriptor.sections;
    let last = sections.last().ok_or("The montage has no sections.")?;
    let name = (sections.len() + 1..)
        .map(|index| format!("Section {index}"))
        .find(|name| sections.iter().all(|section| section.name != *name))
        .expect("the names are not all taken");
    Ok(MontageSectionDescriptor {
        name,
        clip: last.clip,
        clip_start: last.clip_start,
        clip_end: last.clip_end,
        next_section: None,
        speed: 1.0,
        events: Vec::new(),
    })
}

fn section_at<'a>(
    view: &'a MontageEditorSnapshot,
    row: Option<&str>,
) -> Result<(usize, &'a MontageSectionDescriptor), String> {
    let index = row
        .and_then(|row| row.parse::<usize>().ok())
        .ok_or("Select a section.")?;
    let section = view
        .descriptor
        .sections
        .get(index)
        .ok_or("Section no longer exists.")?;
    Ok((index, section))
}

fn section_edit(
    snapshot: &EditorPanelSnapshot,
    view: &MontageEditorSnapshot,
    id: &str,
    row: Option<&str>,
    value: &str,
) -> Result<MontageEdit, String> {
    let (index, current) = section_at(view, row)?;
    let mut section = current.clone();
    match id {
        "montage-section-remove" => return Ok(MontageEdit::RemoveSection { index }),
        "montage-section-up" => return Ok(MontageEdit::MoveSection { index, by: -1 }),
        "montage-section-down" => return Ok(MontageEdit::MoveSection { index, by: 1 }),
        "montage-section-add-event" | "montage-section-add-marker" => {
            let end = if id == "montage-section-add-event" {
                section.clip_end - section.clip_start
            } else {
                0.0
            };
            let event = MontageEventDescriptor {
                name: "Event".into(),
                start: 0.0,
                end,
            };
            return Ok(MontageEdit::AddEvent {
                section: index,
                event,
            });
        }
        "montage-section-name" => section.name = value.trim().to_owned(),
        "montage-section-start" => section.clip_start = number(value)?,
        "montage-section-end" => section.clip_end = number(value)?,
        "montage-section-rate" => section.speed = number(value)?,
        "montage-section-clip" => {
            let kind = AnimationClip3D::TYPE_NAME;
            let next = next_asset(snapshot, kind, Some(section.clip.clip_id))?;
            let clip_id = next
                .or(next_asset(snapshot, kind, None)?)
                .ok_or("No imported clips are available.")?;
            section.clip = ClipSource {
                clip_id,
                ..section.clip
            };
        }
        // No map, then each map, then no map again.
        "montage-section-map" => {
            let kind = RetargetMap::TYPE_NAME;
            section.clip.retarget_map = next_asset(snapshot, kind, section.clip.retarget_map)?;
        }
        // No link, then each section, then no link again.
        "montage-section-next" => {
            let sections = &view.descriptor.sections;
            let at = section
                .next_section
                .as_ref()
                .and_then(|next| sections.iter().position(|it| it.name == *next));
            let next = at.map_or(0, |at| at + 1);
            section.next_section = sections.get(next).map(|it| it.name.clone());
        }
        _ => return Err("Unknown montage action.".into()),
    }
    Ok(MontageEdit::SetSection { index, section })
}

fn event_edit(
    view: &MontageEditorSnapshot,
    id: &str,
    row: Option<&str>,
    value: &str,
) -> Result<MontageEdit, String> {
    let (section, index) = row
        .and_then(|row| row.split_once(':'))
        .and_then(|(section, index)| Some((section.parse().ok()?, index.parse().ok()?)))
        .ok_or("Select an event.")?;
    if id == "montage-event-remove" {
        return Ok(MontageEdit::RemoveEvent { section, index });
    }
    let mut event = view
        .descriptor
        .sections
        .get(section)
        .and_then(|it| it.events.get(index))
        .cloned()
        .ok_or("Event no longer exists.")?;
    match id {
        "montage-event-name" => event.name = value.trim().to_owned(),
        "montage-event-start" => event.start = number(value)?,
        "montage-event-end" => event.end = number(value)?,
        _ => return Err("Unknown montage action.".into()),
    }
    Ok(MontageEdit::SetEvent {
        section,
        index,
        event,
    })
}
