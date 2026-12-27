//! Helpers reading imported `Skeleton2D`, `Skin2D`, and `AnimationClip2D`
//! artifacts from the open project's [`ProjectImportStore`] so authoring edits
//! convert between 2D world, skeleton, and bone-local spaces and guard existing
//! FFD deform timelines against incompatible influence-layout changes.

use acacia_animation2d::skeleton::{
    ResolvedAttachment2D, Skeleton2D, Skin2D, VertexVertices2D, decode_skeleton_2d, decode_skin_2d,
};
use acacia_animation2d::tracks::{AnimationClip2D, StoredAnimationClip2D, Timeline2D, decode_animation_clip_2d};
use acacia_asset::ProjectImportStore;
use acacia_binary::typed_payload;
use acacia_core::{Asset, AssetId};
use acacia_editor::project::EditorProjectError;
use acacia_editor::state::EditorState;
use acacia_import::ProjectImportService;

use super::{ANIMATION_CLIP_2D_TYPE, SKELETON_2D_TYPE, SKIN_2D_TYPE, invalid_edit};

pub(crate) fn parse_asset_id(asset_id: &str) -> Result<AssetId, EditorProjectError> {
    asset_id
        .parse::<AssetId>()
        .map_err(|_| EditorProjectError::AssetNotFound(asset_id.to_owned()))
}

pub(crate) fn read_imported_skeleton_2d(
    service: &ProjectImportService,
    state: &EditorState,
    skeleton_id: AssetId,
) -> Result<Skeleton2D, EditorProjectError> {
    let store = ProjectImportStore::open(state.project_path())?;
    let target = service.target();
    let output = store
        .manifest(target)
        .and_then(|m| m.output(skeleton_id))
        .ok_or_else(|| invalid_edit(format!("Skeleton2D {skeleton_id} has no imported output yet")))?;
    if output.type_name != Skeleton2D::TYPE_NAME {
        return Err(invalid_edit(format!(
            "asset {skeleton_id} is {}, expected {}",
            output.type_name,
            Skeleton2D::TYPE_NAME
        )));
    }
    let bytes = store
        .read_output(target, skeleton_id)?
        .ok_or_else(|| invalid_edit(format!("Skeleton2D {skeleton_id} imported bytes are unavailable")))?;
    decode_skeleton_2d(&bytes).map_err(|err| invalid_edit(format!("cannot decode Skeleton2D {skeleton_id}: {err}")))
}

pub(crate) fn read_imported_skin_2d(
    service: &ProjectImportService,
    state: &EditorState,
    skin_id: AssetId,
) -> Result<Skin2D, EditorProjectError> {
    let store = ProjectImportStore::open(state.project_path())?;
    let target = service.target();
    let output = store
        .manifest(target)
        .and_then(|m| m.output(skin_id))
        .ok_or_else(|| invalid_edit(format!("Skin2D {skin_id} has no imported output yet")))?;
    if output.type_name != Skin2D::TYPE_NAME {
        return Err(invalid_edit(format!(
            "asset {skin_id} is {}, expected {}",
            output.type_name,
            Skin2D::TYPE_NAME
        )));
    }
    let bytes = store
        .read_output(target, skin_id)?
        .ok_or_else(|| invalid_edit(format!("Skin2D {skin_id} imported bytes are unavailable")))?;
    decode_skin_2d(&bytes).map_err(|err| invalid_edit(format!("cannot decode Skin2D {skin_id}: {err}")))
}

pub(crate) fn read_imported_clip_2d(
    service: &ProjectImportService,
    state: &EditorState,
    clip_id: AssetId,
) -> Result<(AnimationClip2D, StoredAnimationClip2D), EditorProjectError> {
    let store = ProjectImportStore::open(state.project_path())?;
    let target = service.target();
    let output = store
        .manifest(target)
        .and_then(|m| m.output(clip_id))
        .ok_or_else(|| invalid_edit(format!("AnimationClip2D {clip_id} has no imported output yet")))?;
    if output.type_name != AnimationClip2D::TYPE_NAME {
        return Err(invalid_edit(format!(
            "asset {clip_id} is {}, expected {}",
            output.type_name,
            AnimationClip2D::TYPE_NAME
        )));
    }
    let bytes = store
        .read_output(target, clip_id)?
        .ok_or_else(|| invalid_edit(format!("AnimationClip2D {clip_id} imported bytes are unavailable")))?;
    let clip = decode_animation_clip_2d(&bytes)
        .map_err(|err| invalid_edit(format!("cannot decode AnimationClip2D {clip_id}: {err}")))?;
    let stored: StoredAnimationClip2D = typed_payload::decode(AnimationClip2D::TYPE_NAME, &bytes)
        .map_err(|err| invalid_edit(format!("cannot decode StoredAnimationClip2D {clip_id}: {err}")))?;
    Ok((clip, stored))
}

fn find_unique_project_skeleton_id(state: &EditorState) -> Option<AssetId> {
    let mut iter = state
        .assets()
        .iter()
        .filter(|a| a.kind == SKELETON_2D_TYPE)
        .filter_map(|a| a.id.parse::<AssetId>().ok());
    let first = iter.next()?;
    iter.next().is_none().then_some(first)
}

/// Resolves `(skeleton_id, Skeleton2D, optional_named_skin_name, current_skin)`
/// for an authored `Skin2D` or `Skeleton2D` asset id.
pub(crate) fn resolve_skeleton_for_skin_target(
    service: &ProjectImportService,
    state: &EditorState,
    asset_id: &str,
) -> Result<(AssetId, Skeleton2D, Option<String>, Option<Skin2D>), EditorProjectError> {
    let id = parse_asset_id(asset_id)?;
    let kind = state
        .assets()
        .iter()
        .find(|a| a.id == asset_id)
        .map(|a| a.kind.as_str());

    if kind == Some(SKELETON_2D_TYPE) {
        let skel = read_imported_skeleton_2d(service, state, id)?;
        return Ok((id, skel, None, None));
    }

    let skin = read_imported_skin_2d(service, state, id)?;
    let linked = acacia_animation2d::engine::skin_skeleton_id(&skin);
    let skel_id = if linked != AssetId::NIL {
        linked
    } else {
        find_unique_project_skeleton_id(state)
            .ok_or_else(|| invalid_edit("Skin2D must reference a 'skeleton' asset for rig and weight authoring"))?
    };
    let skel = read_imported_skeleton_2d(service, state, skel_id)?;
    let skin_name = acacia_animation2d::engine::skin_name(&skin).to_owned();
    Ok((skel_id, skel, Some(skin_name), Some(skin)))
}

pub(crate) fn attachment_vertices(att: &ResolvedAttachment2D) -> Option<&VertexVertices2D> {
    match att {
        ResolvedAttachment2D::Mesh { vertices, .. } => Some(vertices),
        ResolvedAttachment2D::Path(p) => Some(&p.vertices),
        ResolvedAttachment2D::Clipping(c) => Some(&c.vertices),
        ResolvedAttachment2D::BoundingBox(b) => Some(&b.vertices),
        ResolvedAttachment2D::Region { .. } | ResolvedAttachment2D::Point(_) => None,
    }
}

/// Ordered per-entry joint sequence `(is_weighted, flat_joints)` for `(slot, attachment)`
/// so we can tell whether a weight stroke or mesh bake alters the deform layout.
pub(crate) fn current_influence_layout_of_skin_attachment(
    skeleton: &Skeleton2D,
    named_skin: Option<&Skin2D>,
    slot: u16,
    attachment_name: &str,
) -> Option<(bool, Vec<u16>)> {
    let slot_bone = acacia_animation2d::engine::skeleton_slots(skeleton)
        .get(usize::from(slot))?
        .bone;
    let skin_ref = named_skin.unwrap_or_else(|| acacia_animation2d::engine::skeleton_default_skin(skeleton));
    let entry = acacia_animation2d::engine::skin_entries(skin_ref)
        .iter()
        .find(|e| e.key.slot == slot && e.key.name == attachment_name)?;
    let verts = attachment_vertices(&entry.attachment)?;
    Some(match verts {
        VertexVertices2D::Local(pts) => (false, vec![slot_bone; pts.len()]),
        VertexVertices2D::Weighted { influences, .. } => {
            let mut joints = Vec::new();
            for v in 0..influences.vertex_count() {
                if let Some(slice) = influences.vertex(v) {
                    joints.extend(slice.iter().map(|inf| inf.joint));
                }
            }
            (true, joints)
        }
    })
}

/// Finds the first project `AnimationClip2D` targeting `skeleton_id` that holds
/// a `deform` timeline for `(slot, attachment_name)` matching `skin_name`.
pub(crate) fn find_conflicting_deform_clip(
    service: &ProjectImportService,
    state: &EditorState,
    skeleton_id: AssetId,
    skin_name: Option<&str>,
    slot: u16,
    attachment_name: &str,
) -> Option<(String, String)> {
    for asset in state.assets().iter().filter(|a| a.kind == ANIMATION_CLIP_2D_TYPE) {
        let Ok(clip_id) = asset.id.parse::<AssetId>() else {
            continue;
        };
        let Ok((clip, stored)) = read_imported_clip_2d(service, state, clip_id) else {
            continue;
        };
        let clip_skel = acacia_animation2d::engine::clip_2d_skeleton_id(&clip);
        if clip_skel != AssetId::NIL && clip_skel != skeleton_id {
            continue;
        }
        let conflicts = stored.timelines.iter().any(|tl| match tl {
            Timeline2D::Deform(d) => {
                d.slot == slot
                    && d.attachment == attachment_name
                    && match (&d.skin, skin_name) {
                        (None, _) => true,
                        (Some(req), Some(cur)) => req == cur,
                        (Some(req), None) => req == "default",
                    }
            }
            _ => false,
        });
        if conflicts {
            return Some((asset.path.clone(), asset.id.clone()));
        }
    }
    None
}

pub(crate) fn reject_if_deform_layout_changed(
    slot: u16,
    attachment_name: &str,
    previous_layout: Option<&(bool, Vec<u16>)>,
    next_layout: &(bool, Vec<u16>),
    conflicting_clip: Option<&(String, String)>,
) -> Result<(), EditorProjectError> {
    if previous_layout.is_some_and(|prev| prev == next_layout) {
        return Ok(());
    }
    if let Some((path, id)) = conflicting_clip {
        return Err(invalid_edit(format!(
            "cannot change vertex influence layout of ({slot}, '{attachment_name}') \
             while AnimationClip2D '{path}' ({id}) has a deform timeline for it"
        )));
    }
    Ok(())
}

/// Resolves `(Skeleton2D, Option<Skin2D>, AnimationClip2D, StoredAnimationClip2D, VertexVertices2D)`
/// for authoring an FFD vertex delta on `clip_asset_id`.
pub(crate) fn resolve_ffd_target_context(
    service: &ProjectImportService,
    state: &EditorState,
    clip_asset_id: &str,
    slot: u16,
    attachment_name: &str,
) -> Result<
    (
        Skeleton2D,
        Option<Skin2D>,
        AnimationClip2D,
        StoredAnimationClip2D,
        VertexVertices2D,
    ),
    EditorProjectError,
> {
    let clip_id = parse_asset_id(clip_asset_id)?;
    let (clip, stored_clip) = read_imported_clip_2d(service, state, clip_id)?;
    let linked_skel = acacia_animation2d::engine::clip_2d_skeleton_id(&clip);
    let skel_id = if linked_skel != AssetId::NIL {
        linked_skel
    } else {
        find_unique_project_skeleton_id(state)
            .ok_or_else(|| invalid_edit("AnimationClip2D must reference a 'skeleton' asset for FFD vertex authoring"))?
    };
    let skeleton = read_imported_skeleton_2d(service, state, skel_id)?;
    if usize::from(slot) >= acacia_animation2d::engine::skeleton_slots(&skeleton).len() {
        return Err(invalid_edit(format!(
            "FFD slot {slot} exceeds skeleton slot count {}",
            acacia_animation2d::engine::skeleton_slots(&skeleton).len()
        )));
    }

    let default_verts =
        acacia_animation2d::engine::skin_entries(acacia_animation2d::engine::skeleton_default_skin(&skeleton))
            .iter()
            .find(|e| e.key.slot == slot && e.key.name == attachment_name)
            .map(|entry| {
                attachment_vertices(&entry.attachment).cloned().ok_or_else(|| {
                    invalid_edit(format!(
                        "attachment ({slot}, '{attachment_name}') is not a deformable vertex attachment"
                    ))
                })
            });
    if let Some(verts) = default_verts {
        return Ok((skeleton, None, clip, stored_clip, verts?));
    }

    for skin_asset in state.assets().iter().filter(|a| a.kind == SKIN_2D_TYPE) {
        let Ok(skin_id) = skin_asset.id.parse::<AssetId>() else {
            continue;
        };
        let Ok(skin) = read_imported_skin_2d(service, state, skin_id) else {
            continue;
        };
        let s_skel = acacia_animation2d::engine::skin_skeleton_id(&skin);
        if s_skel != AssetId::NIL && s_skel != skel_id {
            continue;
        }
        let found = acacia_animation2d::engine::skin_entries(&skin)
            .iter()
            .find(|e| e.key.slot == slot && e.key.name == attachment_name)
            .map(|entry| {
                attachment_vertices(&entry.attachment).cloned().ok_or_else(|| {
                    invalid_edit(format!(
                        "attachment ({slot}, '{attachment_name}') is not a deformable vertex attachment"
                    ))
                })
            });
        if let Some(verts) = found {
            return Ok((skeleton, Some(skin), clip, stored_clip, verts?));
        }
    }

    Err(invalid_edit(format!(
        "deformable attachment ({slot}, '{attachment_name}') was not found in skeleton {skel_id} or its skins"
    )))
}
