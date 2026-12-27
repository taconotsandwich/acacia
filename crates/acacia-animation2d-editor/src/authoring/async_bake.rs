//! Bounded background sprite-mesh baker that runs `bake_sprite_mesh`,
//! `compute_auto_bone_weights`, and `compute_bind_positions` off the editor's
//! session thread and commits or reports results through
//! [`SkeletonAuthoringSession2D`].

use std::sync::OnceLock;
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};

use acacia_animation2d::skeleton::SkeletonPose2D;
use acacia_animation2d_import::{
    BakedSpriteMesh2D, BoneSegment2D, MeshBakeError, SpriteMeshBakeOptions, bake_sprite_mesh,
    compute_auto_bone_weights, compute_bind_positions,
};
use acacia_core::SkinInfluences;
use acacia_editor::project::{open_project_dir_from_state, resolve_asset_source_file, source_path_from_registry_path};
use acacia_editor::session::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession};
use acacia_editor::state::EditorState;
use glam::{Affine2, Vec2};

use super::imported::{find_conflicting_deform_clip, resolve_skeleton_for_skin_target};
use super::session_tool::{ensure_authoring_session, with_authoring_session_mut};

const MAX_QUEUED_MESH_BAKES: usize = 8;

/// Input payload for an asynchronous off-thread 2D sprite mesh bake.
#[derive(Clone, Debug)]
pub struct MeshBakeJobRequest2D {
    pub skin_asset_id: String,
    pub slot: u16,
    pub attachment_name: String,
    pub sprite_ref: String,
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub options: SpriteMeshBakeOptions,
    pub slot_bone_affine: Affine2,
    pub bones: Vec<BoneSegment2D>,
    pub bone_world_affines: Vec<Affine2>,
    pub max_influences: usize,
}

/// Output produced off-thread by [`MeshBakeWorker2D`].
#[derive(Clone, Debug, PartialEq)]
pub struct MeshBakeJobOutcome2D {
    pub skin_asset_id: String,
    pub slot: u16,
    pub attachment_name: String,
    pub sprite_ref: String,
    pub baked: BakedSpriteMesh2D,
    pub influences: SkinInfluences,
    pub bind_positions: Vec<Vec2>,
}

/// User-supplied parameters for [`submit_skin_mesh_bake`].
#[derive(Clone, Debug)]
pub struct SpriteMeshBakeSpec2D {
    pub skin_asset_id: String,
    pub slot: u16,
    pub attachment_name: String,
    pub sprite_source: String,
    pub options: SpriteMeshBakeOptions,
    pub max_influences: usize,
}

type CompletionHook = Box<dyn FnOnce(Result<MeshBakeJobOutcome2D, MeshBakeError>) + Send + 'static>;

struct QueuedBakeJob {
    request: MeshBakeJobRequest2D,
    on_complete: CompletionHook,
}

/// Bounded single-worker background mesh bake queue (`N30`, `N31`, `N33`).
pub struct MeshBakeWorker2D {
    tx: SyncSender<QueuedBakeJob>,
}

impl MeshBakeWorker2D {
    pub fn spawn_bounded() -> Self {
        let (tx, rx): (SyncSender<QueuedBakeJob>, Receiver<QueuedBakeJob>) = mpsc::sync_channel(MAX_QUEUED_MESH_BAKES);
        std::thread::Builder::new()
            .name("acacia-animation2d-mesh-baker".to_owned())
            .spawn(move || run_worker_loop(rx))
            .expect("spawn bounded 2D mesh baker worker");
        Self { tx }
    }

    /// Enqueues a sprite mesh bake without blocking the calling thread. Returns
    /// `Err` immediately when the bounded queue is full or closed.
    pub fn enqueue(
        &self,
        request: MeshBakeJobRequest2D,
        on_complete: impl FnOnce(Result<MeshBakeJobOutcome2D, MeshBakeError>) + Send + 'static,
    ) -> Result<(), &'static str> {
        let job = QueuedBakeJob {
            request,
            on_complete: Box::new(on_complete),
        };
        match self.tx.try_send(job) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => Err("2D sprite mesh baker queue is busy"),
            Err(TrySendError::Disconnected(_)) => Err("2D sprite mesh baker worker is shut down"),
        }
    }
}

fn run_worker_loop(rx: Receiver<QueuedBakeJob>) {
    while let Ok(QueuedBakeJob { request, on_complete }) = rx.recv() {
        let result = execute_mesh_bake_off_thread(request);
        on_complete(result);
    }
}

fn execute_mesh_bake_off_thread(req: MeshBakeJobRequest2D) -> Result<MeshBakeJobOutcome2D, MeshBakeError> {
    let baked = bake_sprite_mesh(&req.rgba, req.width, req.height, &req.options)?;
    let skel_vertices: Vec<Vec2> = baked
        .vertices
        .iter()
        .map(|&v| req.slot_bone_affine.transform_point2(v))
        .collect();
    let influences = compute_auto_bone_weights(&skel_vertices, &req.bones, req.max_influences)?;
    let bind_positions = compute_bind_positions(&skel_vertices, &influences, &req.bone_world_affines)?;
    Ok(MeshBakeJobOutcome2D {
        skin_asset_id: req.skin_asset_id,
        slot: req.slot,
        attachment_name: req.attachment_name,
        sprite_ref: req.sprite_ref,
        baked,
        influences,
        bind_positions,
    })
}

/// Shared process-wide bounded 2D mesh baker worker (`OnceLock`).
pub fn shared_mesh_bake_worker() -> &'static MeshBakeWorker2D {
    static WORKER: OnceLock<MeshBakeWorker2D> = OnceLock::new();
    WORKER.get_or_init(MeshBakeWorker2D::spawn_bounded)
}

fn resolve_project_source_path(state: &EditorState, rel: &str) -> Result<std::path::PathBuf, String> {
    let project_dir = open_project_dir_from_state(state).map_err(|err| err.to_string())?;
    let trimmed = rel.trim().strip_prefix("project://").unwrap_or(rel.trim());
    let source_rel = source_path_from_registry_path(trimmed);
    if source_rel.trim().is_empty() {
        return Err(format!("Invalid project-relative sprite path '{rel}'."));
    }
    match resolve_asset_source_file(&project_dir, &source_rel) {
        Ok(Some(found)) => Ok(found),
        Ok(None) => Err(format!("Sprite file '{source_rel}' does not exist in the project.")),
        Err(err) => Err(err.to_string()),
    }
}

fn resolve_sprite_rgba_and_ref(
    state: &EditorState,
    sprite_source: &str,
) -> Result<(String, Vec<u8>, u32, u32), String> {
    let raw = sprite_source.trim();
    if raw.is_empty() {
        return Err("Sprite source path or asset id must not be empty.".into());
    }
    let stripped = raw.strip_prefix("project://").unwrap_or(raw);
    let matched_asset = state.assets().iter().find(|a| a.id == stripped || a.path == stripped);

    let (sprite_ref, image_rel) = if let Some(asset) = matched_asset {
        let asset_ref = format!("project://{}", asset.path);
        if asset.kind == "acacia.render2d.sprite" {
            let disk = resolve_project_source_path(state, &asset.path)?;
            let text = std::fs::read_to_string(&disk)
                .map_err(|err| format!("Cannot read Sprite asset '{}': {err}", asset.path))?;
            let doc = text
                .parse::<toml_edit::DocumentMut>()
                .map_err(|err| format!("Invalid Sprite TOML '{}': {err}", asset.path))?;
            let tex = doc
                .get("texture")
                .and_then(toml_edit::Item::as_str)
                .ok_or_else(|| format!("Sprite '{}' is missing a string 'texture' field.", asset.path))?;
            let tex_stripped = tex.strip_prefix("project://").unwrap_or(tex);
            let tex_rel = state
                .assets()
                .iter()
                .find(|a| a.id == tex_stripped || a.path == tex_stripped)
                .map_or_else(|| tex_stripped.to_owned(), |a| a.path.clone());
            (asset_ref, tex_rel)
        } else {
            (asset_ref, asset.path.clone())
        }
    } else {
        (format!("project://{stripped}"), stripped.to_owned())
    };

    let image_disk = resolve_project_source_path(state, &image_rel)?;
    let bytes = std::fs::read(&image_disk).map_err(|err| format!("Cannot read sprite image '{}': {err}", image_rel))?;
    let decoded = image::load_from_memory(&bytes)
        .map_err(|err| format!("Cannot decode sprite image '{}': {err}", image_rel))?
        .to_rgba8();
    let (width, height) = decoded.dimensions();
    Ok((sprite_ref, decoded.into_raw(), width, height))
}

fn fail_bake(session: &mut EditorSession, message: String) -> EditorCommandResult {
    ensure_authoring_session(session);
    with_authoring_session_mut(session, |tool| {
        tool.record_bake_error(message.clone());
    });
    session.edit_context().report_error(&message, "animation2d");
    EditorCommandResult::failed(
        message,
        "animation2d",
        EditorCommandErrorKind::Validation,
        vec![EditorRefreshHint::Inspector, EditorRefreshHint::Console],
    )
}

/// Validates project inputs on `session` and submits an off-thread sprite mesh
/// bake to [`MeshBakeWorker2D`] without blocking the session thread during
/// marching-squares contour extraction, triangulation, or auto-weight solving.
pub fn submit_skin_mesh_bake(session: &mut EditorSession, spec: &SpriteMeshBakeSpec2D) -> EditorCommandResult {
    if spec.attachment_name.trim().is_empty() {
        return fail_bake(session, "Attachment name must not be empty.".into());
    }
    let prepared = {
        let Ok(service) = session.project_import_service() else {
            return fail_bake(session, "Open a project before baking a 2D sprite mesh.".into());
        };
        let state = session.editor_state();
        match resolve_skeleton_for_skin_target(&service, state, &spec.skin_asset_id) {
            Err(err) => Err(err.to_string()),
            Ok((skeleton_id, skeleton, skin_name, _)) => {
                if let Some((clip_path, clip_id)) = find_conflicting_deform_clip(
                    &service,
                    state,
                    skeleton_id,
                    skin_name.as_deref(),
                    spec.slot,
                    &spec.attachment_name,
                ) {
                    Err(format!(
                        "cannot bake mesh for ({}, '{}') while AnimationClip2D '{}' ({}) has a deform timeline for it",
                        spec.slot, spec.attachment_name, clip_path, clip_id
                    ))
                } else {
                    let slots = acacia_animation2d::engine::skeleton_slots(&skeleton);
                    let Some(slot_data) = slots.get(usize::from(spec.slot)) else {
                        return fail_bake(
                            session,
                            format!("Slot {} exceeds skeleton slot count {}.", spec.slot, slots.len()),
                        );
                    };
                    let slot_bone = slot_data.bone;
                    let pose = SkeletonPose2D::new(&skeleton);
                    let slot_bone_affine = pose.bone_world_affine(slot_bone).unwrap_or(Affine2::IDENTITY);
                    let bone_defs = acacia_animation2d::engine::skeleton_bones(&skeleton);
                    let mut bones = Vec::with_capacity(bone_defs.len());
                    let mut affines = Vec::with_capacity(bone_defs.len());
                    for (idx, def) in bone_defs.iter().enumerate() {
                        let aff = u16::try_from(idx)
                            .ok()
                            .and_then(|b| pose.bone_world_affine(b))
                            .unwrap_or(Affine2::IDENTITY);
                        let start = aff.translation;
                        let end = aff.transform_point2(Vec2::new(def.length.max(0.0), 0.0));
                        bones.push(BoneSegment2D {
                            bone_index: idx as u16,
                            start,
                            end,
                            radius: (def.length.max(1.0)) * 0.5,
                        });
                        affines.push(aff);
                    }
                    resolve_sprite_rgba_and_ref(state, &spec.sprite_source).map(|(sprite_ref, rgba, width, height)| {
                        MeshBakeJobRequest2D {
                            skin_asset_id: spec.skin_asset_id.clone(),
                            slot: spec.slot,
                            attachment_name: spec.attachment_name.clone(),
                            sprite_ref,
                            rgba,
                            width,
                            height,
                            options: spec.options,
                            slot_bone_affine,
                            bones,
                            bone_world_affines: affines,
                            max_influences: spec.max_influences,
                        }
                    })
                }
            }
        }
    };

    let request = match prepared {
        Ok(req) => req,
        Err(msg) => return fail_bake(session, msg),
    };

    let (tx, rx) = mpsc::channel();
    if let Err(err) = shared_mesh_bake_worker().enqueue(request, move |outcome| {
        let _ = tx.send(outcome);
    }) {
        return fail_bake(session, err.to_owned());
    }

    ensure_authoring_session(session);
    with_authoring_session_mut(session, |tool| {
        tool.set_pending_bake(rx);
    });
    EditorCommandResult::succeeded(
        "Queued 2D sprite mesh bake.",
        "animation2d",
        vec![EditorRefreshHint::Inspector],
    )
}

/// Polls an in-flight off-thread sprite mesh bake started by
/// [`submit_skin_mesh_bake`], committing the resulting weighted mesh onto
/// `session` as one undo step when finished or recording any [`MeshBakeError`].
pub fn poll_skin_mesh_bake(session: &mut EditorSession) -> EditorCommandResult {
    let polled = with_authoring_session_mut(session, |tool| tool.try_take_finished_bake()).flatten();
    let Some(outcome) = polled else {
        let running = with_authoring_session_mut(session, |tool| tool.has_pending_bake()).unwrap_or(false);
        let msg = if running {
            "Sprite mesh bake in progress."
        } else {
            "No sprite mesh bake is active."
        };
        return EditorCommandResult::no_op(msg, "animation2d", Vec::new());
    };

    match outcome {
        Err(err) => fail_bake(session, format!("2D sprite mesh bake failed: {err}")),
        Ok(done) => {
            let verts = done.baked.vertices.len();
            let tris = done.baked.indices.len() / 3;
            let result = super::skin_weights::apply_baked_mesh_to_skin_2d(
                session,
                &done.skin_asset_id,
                done.slot,
                &done.attachment_name,
                &done.sprite_ref,
                &done.baked,
                &done.influences,
                &done.bind_positions,
            );
            if result.is_success() {
                with_authoring_session_mut(session, |tool| {
                    tool.record_bake_completed(format!("Baked {verts} vertices, {tris} triangles."));
                });
                if let Some((owner, _)) = session.preview::<super::session_tool::SkeletonAuthoringSession2D>() {
                    let _ = owner;
                }
                super::session_tool::refresh_open_authoring_session(session);
            } else {
                let err_msg = result.message.clone();
                with_authoring_session_mut(session, |tool| {
                    tool.record_bake_error(err_msg);
                });
            }
            result
        }
    }
}
