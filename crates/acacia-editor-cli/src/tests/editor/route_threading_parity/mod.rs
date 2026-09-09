//! Threading parity on the CLI wire.
//!
//! This CLI answers one route table over two transports. `session` and `replay`
//! read NDJSON and hand each request to a session that lives on a thread of its
//! own; every stateless verb builds the session here and dispatches in this
//! thread. The two are meant to be indistinguishable to a caller, and a route
//! where they are not is a bug the wire hides -- so this walks the whole
//! host-bound table through both and diffs the printed lines.
//!
//! The sample request per route comes from `acacia_editor_host::route_samples`,
//! the same table the host's own session-thread differential walks, so a route
//! added without a sample fails in both places rather than being skipped.

use std::collections::BTreeSet;
use std::path::PathBuf;

use acacia_api_manifest::DescriptorManifest;
use acacia_editor::host::EditorHost;
use acacia_editor::protocol::dispatch_session_line;
use acacia_editor::recent::LauncherService;
use acacia_editor::session::EditorSession;
use acacia_editor_host::route_samples::{comparable_line, host_bound_specs, request_for};
use acacia_editor_host::session_thread::SessionThread;
use acacia_editor_protocol::routes::ROUTE_GROUPS;

use crate::editor::{component_manifest_for_project, session_with_manifest, SessionDriver};

/// The floor the table has to clear for this differential to mean anything. The
/// registry binds 153 routes to the host today; a change that empties the sample
/// table has to fail here rather than pass by comparing nothing.
const MINIMUM_ROUTES: usize = 150;

mod project_workflow;

/// The session both transports drive: the one the CLI builds for its verbs,
/// given a recents file of its own so neither side reads or writes the
/// launcher history of whoever runs the suite.
fn isolated_session(manifest: DescriptorManifest, recents: PathBuf) -> EditorSession {
    let mut session =
        session_with_manifest(manifest).with_launcher(LauncherService::with_recents_path(recents));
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

/// Route by route: the NDJSON line the `session` verb would read, answered
/// through `SessionDriver` on the session thread and through the in-thread
/// dispatch the stateless verbs use, has to print the same line and carry the
/// same refresh hints.
///
/// Neither session opens a project, which is what makes the whole table safe to
/// walk in a unit test: with no project path the two routes that shell out to a
/// toolchain (`Build.BuildScripts`, `Build.BuildPlayer`) fail on `NoOpenProject`
/// before spawning anything. Both sides see the routes in the registry's order,
/// so a route whose answer depends on what ran before it sees the same history.
#[test]
fn every_host_bound_route_answers_the_same_on_the_session_thread_and_in_thread() {
    // One manifest, cloned: the two sessions must differ only in which thread
    // serves them.
    let manifest = component_manifest_for_project(None).expect("builtin component manifest");
    let threaded_temp = tempfile::tempdir().expect("tempdir");
    let in_thread_temp = tempfile::tempdir().expect("tempdir");
    let (threaded_token, in_thread_token) =
        (temp_token(&threaded_temp), temp_token(&in_thread_temp));

    let threaded_recents = threaded_temp.path().join("recent-projects.toml");
    let threaded_manifest = manifest.clone();
    let thread =
        SessionThread::spawn(move || isolated_session(threaded_manifest, threaded_recents))
            .expect("spawn the session thread");
    let driver = SessionDriver {
        handle: thread.handle(),
        thread,
    };
    let host = EditorHost::new();
    let mut in_thread =
        isolated_session(manifest, in_thread_temp.path().join("recent-projects.toml"));

    let mut compared: Vec<&'static str> = Vec::new();
    for spec in host_bound_specs() {
        let line = acacia_editor_protocol::encode_request(&request_for(spec))
            .expect("encode the sample request as a session line");
        let threaded = driver.dispatch_line(&line);
        let in_process = dispatch_session_line(&host, &mut in_thread, &line);
        assert_eq!(
            comparable_line(&threaded.json, &threaded_token),
            comparable_line(&in_process.json, &in_thread_token),
            "route '{}' answers differently over the session thread",
            spec.api
        );
        assert_eq!(
            threaded.hints, in_process.hints,
            "route '{}' carries different refresh hints over the session thread",
            spec.api
        );
        compared.push(spec.api);
    }
    driver.stop().expect("the session thread stops cleanly");

    // A route that is host bound in the registry but missing from the sample
    // table would otherwise be silently skipped rather than compared.
    let host_bound_in_registry = ROUTE_GROUPS
        .iter()
        .flat_map(|group| group.iter())
        .filter(|spec| spec.binding.host().is_some())
        .count();
    assert_eq!(
        compared.len(),
        host_bound_in_registry,
        "a host-bound route in the registry was never driven over the wire"
    );
    assert_eq!(
        compared.iter().copied().collect::<BTreeSet<_>>().len(),
        compared.len(),
        "the same route was compared twice, so the table covers fewer routes than it counts"
    );
    assert!(
        compared.len() >= MINIMUM_ROUTES,
        "only {} host-bound routes were compared, expected at least {MINIMUM_ROUTES}",
        compared.len()
    );
    eprintln!(
        "route_threading_parity: compared {} host-bound routes across threading modes",
        compared.len()
    );
}
