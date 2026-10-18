//! The child side of the line-framed IPC protocol: one [`Request`] in, one
//! [`Response`] out, against a live [`PlayModeBackend`].
//!
//! The wire types themselves live in `acacia_editor_play::ipc`, because the host
//! proxy needs them too and this crate is the one that may depend on the other.
//! What lives here is only the dispatch: the exhaustive match that makes every
//! trait method, defaulted ones included, reachable from another process.

use acacia_editor_play::ipc::{Request, Response};
use acacia_editor_play::PlayModeBackend;

/// Run one request against `backend` and produce the answer to send back.
///
/// Errors from the backend are answers, not failures of the protocol: a backend
/// that refuses a call reports it inside the response, and the service loop
/// keeps going.
pub fn handle(request: Request, backend: &mut dyn PlayModeBackend) -> Response {
    match request {
        Request::SetViewport { viewport } => Response::Ack(backend.set_viewport(viewport)),
        Request::Enter {
            world,
            project_root,
        } => Response::Step(backend.enter(&world, &project_root)),
        Request::Step { frames } => Response::Step(backend.step(frames)),
        Request::Exit => Response::Ack(backend.exit()),
        Request::Snapshot => Response::Snapshot(backend.snapshot()),
        Request::UiCanvasSnapshots => Response::UiCanvasSnapshots(backend.ui_canvas_snapshots()),
        Request::SnapshotSince { query } => Response::WorldDiff(backend.snapshot_since(query)),
        Request::CameraStatus => Response::CameraStatus(backend.camera_status()),
        Request::InputState => Response::InputState(backend.input_state()),
        Request::SendCommand {
            script,
            field,
            value,
        } => Response::Ack(backend.send_command(&script, &field, &value)),
        Request::Input(input) => Response::Ack(backend.send_input(input)),
        Request::RenderFrame {
            world,
            project_root,
            width,
            height,
            output,
        } => Response::RenderFrame(backend.render_frame(
            &world,
            &project_root,
            width,
            height,
            &output,
        )),
        Request::BakeNavmesh {
            vertices,
            indices,
            params,
        } => Response::BakeNavmesh(backend.bake_navmesh(&vertices, &indices, &params)),
        Request::ApplyNode { node, edit } => Response::Ack(backend.apply_node(&node, &edit)),
        Request::ReloadScripts { project_root } => {
            Response::ReloadScripts(backend.reload_scripts(&project_root))
        }
        Request::SetPresent { present } => Response::Ack(backend.set_present(present)),
        Request::SetRunMode { mode } => Response::Ack(backend.set_run_mode(mode)),
        Request::Poll { world } => Response::Progress(backend.poll(world)),
        Request::TargetFrameRate => Response::FrameRate(backend.target_frame_rate()),
        Request::IsActive => Response::Flag(backend.is_active()),
        Request::ScriptsLoaded => Response::Flag(backend.scripts_loaded()),
        Request::Shutdown => Response::ShutdownAck,
    }
}
