//! Bounded background sprite-mesh baker that runs `bake_sprite_mesh`,
//! `compute_auto_bone_weights`, and `compute_bind_positions` off the editor's
//! session thread and wakes the session thread on completion.

use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::task::Waker;

use acacia_animation2d_import::{
    BakedSpriteMesh2D, BoneSegment2D, MeshBakeError, SpriteMeshBakeOptions, bake_sprite_mesh,
    compute_auto_bone_weights, compute_bind_positions,
};
use acacia_core::SkinInfluences;
use glam::{Affine2, Vec2};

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

/// Shared result slot populated off-thread by [`MeshBakeWorker2D::enqueue_into_slot`].
pub type MeshBakeResultSlot2D = Arc<Mutex<Option<Result<MeshBakeJobOutcome2D, MeshBakeError>>>>;

type CompletionHook = Box<dyn FnOnce(Result<MeshBakeJobOutcome2D, MeshBakeError>) + Send + 'static>;

struct QueuedBakeJob {
    request: MeshBakeJobRequest2D,
    waker: Option<Waker>,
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
        waker: Option<Waker>,
        on_complete: impl FnOnce(Result<MeshBakeJobOutcome2D, MeshBakeError>) + Send + 'static,
    ) -> Result<(), &'static str> {
        let job = QueuedBakeJob {
            request,
            waker,
            on_complete: Box::new(on_complete),
        };
        match self.tx.try_send(job) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => Err("2D sprite mesh baker queue is busy"),
            Err(TrySendError::Disconnected(_)) => Err("2D sprite mesh baker worker is shut down"),
        }
    }

    /// Enqueues `request` and parks the result in a shared slot while waking
    /// `waker` once finished (with no lock held during `wake()`).
    pub fn enqueue_into_slot(
        &self,
        request: MeshBakeJobRequest2D,
        waker: Waker,
    ) -> Result<MeshBakeResultSlot2D, &'static str> {
        let slot = Arc::new(Mutex::new(None));
        let slot_writer = Arc::clone(&slot);
        self.enqueue(request, Some(waker), move |result| {
            *slot_writer.lock().unwrap_or_else(PoisonError::into_inner) = Some(result);
        })?;
        Ok(slot)
    }
}

fn run_worker_loop(rx: Receiver<QueuedBakeJob>) {
    while let Ok(QueuedBakeJob {
        request,
        waker,
        on_complete,
    }) = rx.recv()
    {
        let result = execute_mesh_bake_off_thread(request);
        // Deliver completion first, then wake outside any lock (`N33`).
        on_complete(result);
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

fn execute_mesh_bake_off_thread(req: MeshBakeJobRequest2D) -> Result<MeshBakeJobOutcome2D, MeshBakeError> {
    let baked = bake_sprite_mesh(&req.rgba, req.width, req.height, &req.options)?;
    let influences = compute_auto_bone_weights(&baked.vertices, &req.bones, req.max_influences)?;
    let bind_positions = compute_bind_positions(&baked.vertices, &influences, &req.bone_world_affines)?;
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

/// Runs a 2D sprite mesh bake off the session thread and commits the resulting
/// TOML edit onto `session_handle` via `SessionHandle::command`, waking the
/// session thread on completion without blocking it during contour extraction.
#[cfg(feature = "shell")]
pub fn submit_skin_mesh_bake(
    session_handle: &acacia_editor_host::session_thread::SessionHandle,
    request: MeshBakeJobRequest2D,
) -> Result<(), &'static str> {
    let handle = session_handle.clone();
    shared_mesh_bake_worker().enqueue(request, None, move |outcome| {
        let _ = handle.command(move |session| match outcome {
            Ok(done) => super::skin_weights::apply_baked_mesh_to_skin_2d(
                session,
                &done.skin_asset_id,
                done.slot,
                &done.attachment_name,
                &done.sprite_ref,
                &done.baked,
                &done.influences,
                &done.bind_positions,
            ),
            Err(err) => acacia_editor::session::EditorCommandResult::failed(
                format!("2D sprite mesh bake failed: {err}"),
                "animation2d",
                acacia_editor::session::EditorCommandErrorKind::Validation,
                vec![acacia_editor::session::EditorRefreshHint::Console],
            ),
        });
    })
}
