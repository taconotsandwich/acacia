//! Backend-agnostic conformance suite for [`PlayModeBackend`].
//!
//! Every case drives a backend through the trait alone and asserts only on the
//! owned data the trait hands back, so the same cases run against a backend that
//! owns a live world in this process and against one that forwards each call to
//! another process. Two backends that both pass the suite agree on the
//! observable play lifecycle: session state, frame counting, and the world read
//! back by [`PlayModeBackend::snapshot`].
//!
//! The suite is compiled into the library rather than hidden behind `cfg(test)`
//! or a cargo feature, so any crate that owns a backend can run it from its own
//! tests.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use acacia_node::{NODE_FILE_FORMAT, NodeData, NodeFile, NodeHeader, NodeSettings};

use crate::{
    LiveNodeEdit, NavBakeParams, PlayError, PlayInput, PlayModeBackend, PlayStepResult,
    PlayViewport, PlayWorldDiff, PlayWorldQuery,
};

pub use transcript::{Recording, Step, Steps, Transcript, difference};

mod transcript;

/// Header name of the world [`minimal_world`] builds.
pub const WORLD_NAME: &str = "BackendContractWorld";

/// Name of the single root node in [`minimal_world`].
pub const ROOT_NODE_NAME: &str = "ContractRoot";

/// The smallest world every backend must be able to enter: one general-dimension
/// root node with no components and no scripts, so entering it needs no built
/// script assembly, no project assets, and no renderer.
///
/// The identifiers are fixed rather than random, so a snapshot taken by one
/// backend can be compared field for field with a snapshot taken by another.
pub fn minimal_world() -> NodeFile {
    NodeFile {
        header: NodeHeader {
            id: uuid::Uuid::from_u128(0x00c0_ffee_0000_0001),
            name: WORLD_NAME.to_owned(),
            format_version: NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![minimal_node()],
    }
}

/// The single root node of [`minimal_world`], also used to drive
/// [`PlayModeBackend::apply_node`].
pub fn minimal_node() -> NodeData {
    NodeData {
        id: uuid::Uuid::from_u128(0x00c0_ffee_0000_0002),
        name: ROOT_NODE_NAME.into(),
        order: 0,
        parent: None,
        dimension: Some("general".into()),
        transform_3d: None,
        transform_2d: None,
        components: Default::default(),
        scripts: Default::default(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }
}

/// Run every lifecycle case against a fresh backend produced by `make`.
///
/// `project_root` must be an existing directory: backends resolve assets and
/// scripts from it, though [`minimal_world`] reads nothing out of it.
pub fn run_all<B: PlayModeBackend>(project_root: &Path, mut make: impl FnMut() -> B) {
    inactive_backend_is_stopped(&mut make());
    viewport_is_accepted_before_enter(&mut make());
    enter_activates_the_session(project_root, &mut make());
    entering_twice_reports_already_active(project_root, &mut make());
    snapshot_after_enter_matches_the_entered_world(project_root, &mut make());
    world_diffs_carry_only_what_changed(project_root, &mut make());
    stepping_reports_monotonic_frames(project_root, &mut make());
    exit_returns_to_the_inactive_contract(project_root, &mut make());
    enter_after_exit_starts_a_fresh_session(project_root, &mut make());
}

/// Run every case [`run_all`] runs, and write down what the backend answered.
///
/// This is that same driver with a [`Recording`] around each backend, not a
/// second list of cases: a transcript is therefore exactly what a backend said
/// while passing the suite, and two backends that pass it can be compared step
/// for step with [`difference`] rather than clause by clause by hand.
pub fn record_all<B: PlayModeBackend>(
    project_root: &Path,
    mut make: impl FnMut() -> B,
) -> Transcript {
    let steps: Steps = Rc::new(RefCell::new(Vec::new()));
    run_all(project_root, || Recording::new(make(), Rc::clone(&steps)));
    // Taken in a statement of its own: the borrow must end before the page it
    // borrows from does.
    let recorded = std::mem::take(&mut *steps.borrow_mut());
    Transcript { steps: recorded }
}

/// A backend with no session reports a stopped one and refuses every call that
/// needs a live world, while `exit` stays a successful no-op.
///
/// The same clauses hold for a backend that has never entered play and for one
/// that has exited, which is what makes [`PlayModeBackend::exit`] a return to
/// the starting state rather than a separate terminal state.
pub fn inactive_backend_is_stopped<B: PlayModeBackend>(backend: &mut B) {
    assert!(
        !backend.is_active(),
        "a backend with no session must report an inactive one, got {backend:?}"
    );
    assert!(
        !backend.scripts_loaded(),
        "a backend with no session must not report loaded scripts, got {backend:?}"
    );
    assert_not_active(backend.snapshot(), "snapshot with no session");
    assert_not_active(
        backend.snapshot_since(PlayWorldQuery::default()),
        "a world diff with no session",
    );
    assert_not_active(backend.step(0), "step(0) with no session");
    assert_not_active(backend.step(1), "step(1) with no session");
    backend.exit().unwrap_or_else(|error| {
        panic!("exit with no session must be a successful no-op, got {error}")
    });
    assert!(
        !backend.is_active(),
        "exit with no session must leave the backend inactive, got {backend:?}"
    );
}

/// The play viewport is configuration, not session state: it is accepted
/// before a session exists and does not start one.
pub fn viewport_is_accepted_before_enter<B: PlayModeBackend>(backend: &mut B) {
    let viewport = PlayViewport {
        width: 320,
        height: 240,
        scale_factor: 2.0,
        focused: false,
    };
    backend
        .set_viewport(viewport)
        .unwrap_or_else(|error| panic!("set_viewport before enter must be accepted, got {error}"));
    assert!(
        !backend.is_active(),
        "set_viewport must not start a session, got {backend:?}"
    );
    assert_not_active(backend.snapshot(), "snapshot after set_viewport only");
}

/// Entering the minimal world activates the session and reports frame zero.
pub fn enter_activates_the_session<B: PlayModeBackend>(project_root: &Path, backend: &mut B) {
    let world = minimal_world();
    let entered = enter(backend, &world, project_root);

    assert_eq!(
        entered.frame, 0,
        "enter must report the session at frame 0 before any step"
    );
    assert!(
        backend.is_active(),
        "enter must activate the session, got {backend:?}"
    );
    assert!(
        !backend.scripts_loaded(),
        "a world with no authored scripts must not report loaded scripts, got {backend:?}"
    );

    exit(backend);
}

/// A second `enter` while a session runs is refused as
/// [`PlayError::AlreadyActive`], and the running session survives the refusal.
pub fn entering_twice_reports_already_active<B: PlayModeBackend>(
    project_root: &Path,
    backend: &mut B,
) {
    let world = minimal_world();
    enter(backend, &world, project_root);

    match backend.enter(&world, project_root) {
        Err(PlayError::AlreadyActive) => {}
        Err(error) => panic!("a second enter must report PlayError::AlreadyActive, got {error}"),
        Ok(result) => panic!(
            "a second enter must be refused, got a session at frame {}",
            result.frame
        ),
    }

    assert!(
        backend.is_active(),
        "a refused second enter must leave the running session active, got {backend:?}"
    );
    assert_eq!(
        step(backend, 1).frame,
        1,
        "the session must keep stepping after a refused second enter"
    );

    exit(backend);
}

/// The world read back right after `enter` is the world that was entered:
/// same node-file identity, same format, same nodes.
pub fn snapshot_after_enter_matches_the_entered_world<B: PlayModeBackend>(
    project_root: &Path,
    backend: &mut B,
) {
    let world = minimal_world();
    enter(backend, &world, project_root);
    let read_back = snapshot(backend);

    assert_eq!(
        read_back.header.id, world.header.id,
        "the snapshot must carry the entered world's identifier"
    );
    assert_eq!(
        read_back.header.name, world.header.name,
        "the snapshot must carry the entered world's name"
    );
    assert_eq!(
        read_back.header.format_version, NODE_FILE_FORMAT,
        "the snapshot must be written in the current node-file format"
    );
    assert_eq!(
        node_names(&read_back),
        node_names(&world),
        "the snapshot must contain exactly the entered nodes"
    );

    exit(backend);
}

/// The world read as a diff from revision 0 is the whole entered world, and a
/// world that did not change answers an empty diff that keeps its revision.
pub fn world_diffs_carry_only_what_changed<B: PlayModeBackend>(
    project_root: &Path,
    backend: &mut B,
) {
    let world = minimal_world();
    enter(backend, &world, project_root);
    let whole = snapshot_since(backend, 0);

    assert!(
        whole.reset,
        "a diff from revision 0 must hold the whole world, got {whole:?}"
    );
    assert_ne!(
        whole.revision, 0,
        "a diff that holds a world names its revision"
    );
    assert_eq!(
        diff_names(&whole),
        node_names(&world),
        "a diff from revision 0 must contain exactly the entered nodes"
    );

    step(backend, 1);
    let unchanged = snapshot_since(backend, whole.revision);
    assert!(
        unchanged.is_empty(),
        "a world that did not change must answer an empty diff, got {unchanged:?}"
    );
    assert_eq!(
        unchanged.revision, whole.revision,
        "an empty diff must keep the revision it was asked from"
    );

    exit(backend);
}

/// Frames accumulate monotonically across `step` calls, and `step(0)` reports the
/// count reached so far without advancing it.
pub fn stepping_reports_monotonic_frames<B: PlayModeBackend>(project_root: &Path, backend: &mut B) {
    let world = minimal_world();
    assert_eq!(
        enter(backend, &world, project_root).frame,
        0,
        "a fresh session starts at frame 0"
    );
    assert_eq!(
        step(backend, 0).frame,
        0,
        "step(0) must not advance the frame counter"
    );
    assert_eq!(
        step(backend, 1).frame,
        1,
        "step(1) must advance exactly one frame"
    );
    assert_eq!(
        step(backend, 1).frame,
        2,
        "frames must accumulate across step calls"
    );
    assert_eq!(
        step(backend, 0).frame,
        2,
        "step(0) must report the frame count reached so far"
    );

    exit(backend);
}

/// After `exit` the backend satisfies the very same clauses as one that never
/// entered play, and a second `exit` remains a successful no-op.
pub fn exit_returns_to_the_inactive_contract<B: PlayModeBackend>(
    project_root: &Path,
    backend: &mut B,
) {
    let world = minimal_world();
    enter(backend, &world, project_root);
    step(backend, 1);
    exit(backend);

    inactive_backend_is_stopped(backend);
}

/// A backend is reusable: entering again after an exit starts a fresh session
/// whose frame counter restarts at zero.
pub fn enter_after_exit_starts_a_fresh_session<B: PlayModeBackend>(
    project_root: &Path,
    backend: &mut B,
) {
    let world = minimal_world();
    enter(backend, &world, project_root);
    assert_eq!(step(backend, 2).frame, 2, "the first session counts frames");
    exit(backend);

    assert_eq!(
        enter(backend, &world, project_root).frame,
        0,
        "a re-entered session must restart the frame counter"
    );
    assert!(
        backend.is_active(),
        "re-entering must activate the session again, got {backend:?}"
    );
    assert_eq!(
        step(backend, 1).frame,
        1,
        "the second session must count frames from zero"
    );
    assert_eq!(
        node_names(&snapshot(backend)),
        node_names(&world),
        "the second session must hold the same world as the first"
    );

    exit(backend);
}

/// What the defaulted trait methods do on a backend that overrides none of them.
///
/// A backend backed by a live engine overrides these, so this case is not part
/// of [`run_all`]; it pins the observable behaviour a partial implementation is
/// allowed to have, which is what keeps a proxy able to forward the capability
/// refusals verbatim.
pub fn defaulted_capabilities_report_their_documented_defaults<B: PlayModeBackend>(
    project_root: &Path,
    backend: &mut B,
) {
    let world = minimal_world();
    let node = minimal_node();

    assert!(
        backend
            .ui_canvas_snapshots()
            .unwrap_or_else(|error| panic!(
                "the default UI snapshot capability must succeed, got {error}"
            ))
            .is_empty(),
        "the default UI snapshot capability must report no canvases"
    );
    assert_backend_error(
        backend.input_state(),
        "this play backend does not expose input state",
    );
    assert_backend_error(
        backend.send_command("Game", "command", "move"),
        "this play backend does not support command injection",
    );
    assert_backend_error(
        backend.send_input(PlayInput::Keys(vec!["Space".to_owned()])),
        "this play backend does not support input injection",
    );
    assert_backend_error(
        backend.render_frame(
            &world,
            project_root,
            640,
            480,
            &project_root.join("backend-contract-frame.png"),
        ),
        "this play backend does not support headless rendering",
    );
    assert_backend_error(
        backend.bake_navmesh(&[], &[], &NavBakeParams::default()),
        "this play backend does not support navmesh baking",
    );
    assert_backend_error(
        backend.apply_node(&node, &LiveNodeEdit::Active),
        "this play backend does not support live node edits",
    );
    assert_backend_error(
        backend.reload_scripts(project_root),
        "this play backend does not support script reload",
    );
    assert_backend_error(
        backend.refresh_imports(),
        "this play backend does not refresh imported assets",
    );
}

/// The node names in `world`, sorted, as the comparable projection of a world.
fn node_names(world: &NodeFile) -> Vec<String> {
    let mut names = world
        .nodes
        .iter()
        .map(|node| node.name.to_string())
        .collect::<Vec<_>>();
    names.sort();
    names
}

/// The node names in `diff`, sorted.
fn diff_names(diff: &PlayWorldDiff) -> Vec<String> {
    let mut names = diff
        .nodes
        .iter()
        .map(|node| node.name.to_string())
        .collect::<Vec<_>>();
    names.sort();
    names
}

fn enter<B: PlayModeBackend>(
    backend: &mut B,
    world: &NodeFile,
    project_root: &Path,
) -> PlayStepResult {
    backend.enter(world, project_root).unwrap_or_else(|error| {
        panic!("entering the minimal contract world must succeed, got {error}")
    })
}

fn step<B: PlayModeBackend>(backend: &mut B, frames: u32) -> PlayStepResult {
    backend.step(frames).unwrap_or_else(|error| {
        panic!("step({frames}) on an active session must succeed, got {error}")
    })
}

fn snapshot<B: PlayModeBackend>(backend: &B) -> NodeFile {
    backend
        .snapshot()
        .unwrap_or_else(|error| panic!("snapshot of an active session must succeed, got {error}"))
}

fn snapshot_since<B: PlayModeBackend>(backend: &mut B, since: u64) -> PlayWorldDiff {
    backend
        .snapshot_since(PlayWorldQuery {
            since,
            ..PlayWorldQuery::default()
        })
        .unwrap_or_else(|error| {
            panic!("a world diff of an active session must succeed, got {error}")
        })
}

fn exit<B: PlayModeBackend>(backend: &mut B) {
    backend
        .exit()
        .unwrap_or_else(|error| panic!("exit of an active session must succeed, got {error}"));
}

fn assert_not_active<T: std::fmt::Debug>(result: Result<T, PlayError>, what: &str) {
    match result {
        Err(PlayError::NotActive) => {}
        Err(error) => panic!("{what} must fail with PlayError::NotActive, got {error}"),
        Ok(value) => panic!("{what} must fail with PlayError::NotActive, got Ok({value:?})"),
    }
}

fn assert_backend_error<T: std::fmt::Debug>(result: Result<T, PlayError>, expected: &str) {
    match result {
        Err(PlayError::Backend(message)) => assert_eq!(message, expected),
        Err(error) => panic!("expected backend capability error, got {error}"),
        Ok(value) => panic!("expected backend capability error, got {value:?}"),
    }
}
