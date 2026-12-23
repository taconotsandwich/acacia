//! The child side of the line-framed IPC protocol: one [`Request`] in, one
//! [`Response`] out, against a live [`PlayModeBackend`].
//!
//! The wire types themselves live in `acacia_editor_play::ipc`, because the host
//! proxy needs them too and this crate is the one that may depend on the other.
//! What lives here is only the dispatch: the exhaustive match that makes every
//! trait method, defaulted ones included, reachable from another process.

use std::time::Duration;

use acacia_asset::RuntimeRole;
use acacia_editor_play::frame_handles::FrameHandleReceiver;
use acacia_editor_play::ipc::{Request, Response};
use acacia_editor_play::{FrameDescriptor, PlayError, PlayModeBackend, PlaySessionStart};

/// How long the child waits for slot memories the editor named. They travel
/// ahead of the request that names them, so they are there already unless
/// the channel failed.
const FRAME_SLOTS_TIMEOUT: Duration = Duration::from_secs(2);

/// Run one request against `backend` and produce the answer to send back.
///
/// Errors from the backend are answers, not failures of the protocol: a backend
/// that refuses a call reports it inside the response, and the service loop
/// keeps going. `role` is the one this program plays. `frames` is the channel slot memories arrive on, for a child
/// the editor gave one.
pub fn handle(
    request: Request,
    backend: &mut dyn PlayModeBackend,
    role: RuntimeRole,
    frames: Option<&mut FrameHandleReceiver>,
) -> Response {
    match request {
        Request::SetViewport { viewport } => Response::Ack(backend.set_viewport(viewport)),
        Request::Enter {
            world,
            project_root,
            launch_values,
            unloaded_components,
        } => Response::Entered {
            role,
            result: backend.enter(PlaySessionStart {
                role,
                launch_values: &launch_values,
                unloaded_components: &unloaded_components,
                ..PlaySessionStart::new(&world, &project_root)
            }),
        },
        Request::Step { frames } => Response::Step(backend.step(frames)),
        Request::Exit => Response::Ack(backend.exit()),
        Request::Snapshot => Response::Snapshot(backend.snapshot()),
        Request::UICanvasSnapshots => Response::UICanvasSnapshots(backend.ui_canvas_snapshots()),
        Request::SnapshotSince { query } => Response::WorldDiff(backend.snapshot_since(query)),
        Request::CameraStatus => Response::CameraStatus(backend.camera_status()),
        Request::InputState => Response::InputState(backend.input_state()),
        Request::InputStateSince { query } => Response::InputDiff(backend.input_state_since(query)),
        Request::SendCommand { script, field, value } => Response::Ack(backend.send_command(&script, &field, &value)),
        Request::Input(input) => Response::Ack(backend.send_input(input)),
        Request::RenderFrame {
            world,
            project_root,
            width,
            height,
            output,
        } => Response::RenderFrame(backend.render_frame(&world, &project_root, width, height, &output)),
        Request::BakeNavMesh {
            vertices,
            indices,
            params,
        } => Response::BakeNavMesh(backend.bake_nav_mesh(&vertices, &indices, &params)),
        Request::ApplyNode { node, edit } => Response::Ack(backend.apply_node(&node, &edit)),
        Request::DeleteNodes { ids } => Response::Ack(backend.delete_nodes(&ids)),
        Request::DuplicateNodes { ids } => Response::NodeIds(backend.duplicate_nodes(&ids)),
        Request::ReloadScripts { project_root } => Response::ReloadScripts(backend.reload_scripts(&project_root)),
        Request::RefreshImports => Response::Ack(backend.refresh_imports()),
        Request::SetPresent { present } => Response::Ack(backend.set_present(present)),
        Request::ShareFrameSlots { descriptor } => Response::Ack(share_frame_slots(descriptor, backend, frames)),
        Request::SetRunMode { mode } => Response::Ack(backend.set_run_mode(mode)),
        Request::Poll { world } => Response::Progress(backend.poll(world)),
        Request::TargetFrameRate => Response::FrameRate(backend.target_frame_rate()),
        Request::InspectionSession => Response::InspectionSession(backend.inspection_session()),
        Request::Inspect { request } => Response::Inspection(backend.inspect(request)),
        Request::InspectionCommand { request } => Response::Inspection(backend.inspection_command(request)),
        Request::IsActive => Response::Flag(backend.is_active()),
        Request::ScriptsLoaded => Response::Flag(backend.scripts_loaded()),
        Request::Shutdown => Response::ShutdownAck,
    }
}

/// Take the slot memories for `descriptor` off `frames` and hand them to
/// `backend`.
fn share_frame_slots(
    descriptor: FrameDescriptor,
    backend: &mut dyn PlayModeBackend,
    frames: Option<&mut FrameHandleReceiver>,
) -> Result<(), PlayError> {
    let frames =
        frames.ok_or_else(|| PlayError::FramesNotShared("this play child has no frame handle channel".to_string()))?;
    let slots = frames
        .receive(descriptor, FRAME_SLOTS_TIMEOUT)
        .map_err(|error| PlayError::FramesNotShared(error.to_string()))?;
    backend.share_frame_slots(slots)
}
