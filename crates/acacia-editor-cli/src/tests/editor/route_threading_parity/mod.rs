//! Threading parity on the CLI wire.
//!
//! This CLI answers one route table over two transports. `replay` and the
//! session-log tests read NDJSON and hand each request to a session that lives
//! on a thread of its own; every stateless verb builds the session here and
//! dispatches in this thread. The two are meant to be indistinguishable to a
//! caller, and a route where they are not is a bug the wire hides -- so this
//! drives one project workflow through both and diffs the printed lines.

use acacia_api_manifest::DescriptorManifest;
use acacia_editor::host::EditorHost;
use acacia_editor::protocol::dispatch_session_line;
use acacia_editor::session::EditorSession;
use acacia_editor_host::route_samples::comparable_line;
use acacia_editor_host::session_thread::SessionThread;

use crate::editor::{SessionDriver, component_manifest_for_project, session_with_manifest};

mod project_workflow;

/// The session both transports drive: the one the CLI builds for its verbs,
/// without a launcher, so neither side reads or writes the project list of
/// whoever runs the suite.
fn isolated_session(manifest: DescriptorManifest) -> EditorSession {
    let mut session = session_with_manifest(manifest);
    session
        .install_play_backend(acacia_editor_play::PlayChild::new())
        .expect("install the play backend");
    session
}

fn temp_token(temp: &tempfile::TempDir) -> String {
    temp.path()
        .file_name()
        .expect("temp directory name")
        .to_string_lossy()
        .into_owned()
}
