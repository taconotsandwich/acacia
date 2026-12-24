//! A project whose published Play image is a shell script that speaks the
//! protocol, so a case decides what the child answers and writes, and reads
//! what it was asked.

use std::path::{Path, PathBuf};
use std::process::Command;

use acacia_asset::RuntimeRole;
use acacia_node::{NodeRole, UnloadedComponent};
use acacia_project::{
    manifest::ProjectManifest,
    native_plugins::play_image::{ProjectPlayImage, image_root},
    play_plan::InstanceView,
};
use acacia_scripting_core::ScriptReloadMode;

use super::{publish_image, rejected_frame_slots, scratch_project};
use crate::ipc::{self, Request, RequestEnvelope, Response};
use crate::ipc_backend::CHILD_PATH_VAR;
use crate::{
    FrameDescriptor, NavBakeParams, PlayChild, PlayError, PlayFailedLoad, PlayLaunchValue, PlayLog, PlayModeBackend,
    PlayProgress, PlayRunMode, PlaySessionStart, PlayStepResult, PlayViewport, PresentTarget, RenderedFrame,
    ScriptReloadResult, backend_contract::minimal_world,
};

/// Answers each request with the file named for its call, after it wrote the
/// file of the same call to standard error. A call without an answer ends it.
const PEER: &str = r#"#!/bin/sh
here=${0%/*}
while IFS= read -r frame; do
    printf '%s\n' "$frame" >> "$here/requests"
    id=${frame#'{"id":'}
    id=${id%%,*}
    call=${frame#*'"request":'}
    call=${call#'{'}
    call=${call#'"'}
    call=${call%%'"'*}
    if test -f "$here/$call.stderr"; then cat "$here/$call.stderr" >&2; fi
    if test ! -f "$here/$call.answer"; then exit 9; fi
    printf '{"id":%s,"response":%s}\n' "$id" "$(cat "$here/$call.answer")"
    if test "$call" = Shutdown; then exit 0; fi
done
"#;

struct StandIn {
    project: tempfile::TempDir,
}

/// One published image of the project, which is a folder of its own.
struct Image(PathBuf);

/// What a program of `role` answers once its game entered.
fn entry(role: RuntimeRole, result: PlayStepResult) -> Response {
    Response::Entered {
        role,
        result: Ok(result),
    }
}

impl StandIn {
    fn new() -> Self {
        Self {
            project: scratch_project("parallel = false\n"),
        }
    }

    fn root(&self) -> PathBuf {
        self.project.path().canonicalize().expect("project root")
    }

    /// Publish a client as [`Self::publish_as`] does.
    fn publish(&self, name: &str) -> Image {
        self.publish_as(RuntimeRole::Client, name)
    }

    /// Publish a child that enters, runs and ends without a word, as the image
    /// the project's next start in `role` runs.
    fn publish_as(&self, role: RuntimeRole, name: &str) -> Image {
        let project = self.root();
        let manifest = ProjectManifest::load(&project).expect("project manifest");
        let root = image_root(&project);
        let program = match role {
            RuntimeRole::Client => {
                let fingerprint = ProjectPlayImage::fingerprint(&manifest).unwrap();
                publish_image(&project, &root, name, fingerprint)
            }
            RuntimeRole::Server => {
                let fingerprint = ProjectPlayImage::server_fingerprint(&manifest).unwrap();
                publish_image(&project, &root.join("server"), name, fingerprint)
            }
        };
        let image = Image(program.parent().expect("image folder").to_path_buf());
        // Another process writes the program: this one starts children on other
        // threads, which would hold a program open for writing that it is about
        // to run.
        let source = image.0.join("peer.sh");
        std::fs::write(&source, PEER).expect("peer script");
        let written = Command::new("/bin/sh")
            .args(["-c", "cat \"$1\" > \"$2\" && chmod 755 \"$2\"", "sh"])
            .args([&source, &program])
            .status()
            .expect("write the program");
        assert!(written.success());
        image.answer("Enter", &entry(role, PlayStepResult::default()));
        image.answer("Step", &Response::Step(Ok(PlayStepResult::default())));
        image.answer("Poll", &Response::Progress(Ok(PlayProgress::default())));
        image.answer("Snapshot", &Response::Snapshot(Ok(minimal_world())));
        for call in ["SetRunMode", "SetViewport", "SetPresent", "Exit"] {
            image.answer(call, &Response::Ack(Ok(())));
        }
        image.answer("Shutdown", &Response::ShutdownAck);
        image
    }
}

impl Image {
    fn answer(&self, call: &str, response: &Response) {
        let frame = ipc::encode(response).expect("an answer must encode");
        std::fs::write(self.0.join(format!("{call}.answer")), frame).expect("answer file");
    }

    fn die_at(&self, call: &str) {
        std::fs::remove_file(self.0.join(format!("{call}.answer"))).expect("answer file");
    }

    fn write_to_stderr(&self, call: &str, lines: &str) {
        std::fs::write(self.0.join(format!("{call}.stderr")), lines).expect("stderr file");
    }

    /// Whether a child of this image was started and asked something.
    fn has_run(&self) -> bool {
        self.0.join("requests").exists()
    }

    /// What the children of this image were asked, in order.
    fn requests(&self) -> Vec<Request> {
        std::fs::read_to_string(self.0.join("requests"))
            .expect("the child must have been asked something")
            .lines()
            .map(|frame| {
                let envelope: RequestEnvelope = ipc::decode(frame).expect("a request frame");
                envelope.request
            })
            .collect()
    }

    /// The launch values of every enter this image was asked for.
    fn entered_with(&self) -> Vec<Vec<PlayLaunchValue>> {
        self.requests()
            .into_iter()
            .filter_map(|request| match request {
                Request::Enter { launch_values, .. } => Some(launch_values),
                _ => None,
            })
            .collect()
    }

    /// The components each game this image was asked to enter does not load.
    fn unloaded_by_games(&self) -> Vec<Vec<UnloadedComponent>> {
        self.requests()
            .into_iter()
            .filter_map(|request| match request {
                Request::Enter {
                    unloaded_components, ..
                } => Some(unloaded_components),
                _ => None,
            })
            .collect()
    }

    /// Whether a child of this image was told the Game View's size, and
    /// whether one was told where to show its frames.
    fn told_of_the_game_view(&self) -> [bool; 2] {
        let requests = self.requests();
        [
            requests
                .iter()
                .any(|request| matches!(request, Request::SetViewport { .. })),
            requests
                .iter()
                .any(|request| matches!(request, Request::SetPresent { .. })),
        ]
    }
}

fn messages(logs: Vec<PlayLog>) -> Vec<String> {
    logs.into_iter().map(|log| log.message).collect()
}

fn given() -> [PlayLaunchValue; 2] {
    [
        PlayLaunchValue::new("net.role", "server"),
        PlayLaunchValue::new("net.port", "0"),
    ]
}

fn unloaded() -> [UnloadedComponent; 2] {
    let role = NodeRole::node_component_registration();
    [
        UnloadedComponent::left_out(&role),
        UnloadedComponent::refused(&role, "requires a package".to_owned()),
    ]
}

fn enter(backend: &mut PlayChild, project_root: &Path) -> Result<PlayStepResult, PlayError> {
    backend.enter(PlaySessionStart {
        launch_values: &given(),
        unloaded_components: &unloaded(),
        ..PlaySessionStart::new(&minimal_world(), project_root)
    })
}

fn enter_server(backend: &mut PlayChild, project_root: &Path) -> Result<PlayStepResult, PlayError> {
    backend.enter(PlaySessionStart {
        role: RuntimeRole::Server,
        launch_values: &given(),
        unloaded_components: &unloaded(),
        view: InstanceView::Headless,
        ..PlaySessionStart::new(&minimal_world(), project_root)
    })
}

fn entered(name: &str) -> PlayStepResult {
    PlayStepResult {
        frame: 0,
        logs: vec![PlayLog::info(format!("{name} entered"))],
        failed_loads: vec![PlayFailedLoad {
            asset_id: acacia_core::AssetId::from_stable_name(name),
            object_sha256: "ab".repeat(32),
            message: name.to_owned(),
        }],
        published_values: vec![PlayLaunchValue::new("net.address", name)],
    }
}

fn stepped(name: &str) -> PlayStepResult {
    PlayStepResult {
        frame: 1,
        ..entered(name)
    }
}

fn names(result: &PlayStepResult) -> [Vec<&str>; 3] {
    [
        result.logs.iter().map(|log| log.message.as_str()).collect(),
        result.failed_loads.iter().map(|load| load.message.as_str()).collect(),
        result
            .published_values
            .iter()
            .map(|value| value.value.as_str())
            .collect(),
    ]
}

#[test]
fn a_restarted_game_gets_its_launch_values_again_and_its_entry_rides_the_next_answer() {
    let project = StandIn::new();
    let first = project.publish("first");
    first.answer("Enter", &entry(RuntimeRole::Client, entered("first")));
    let mut backend = PlayChild::new();
    let result = enter(&mut backend, &project.root()).expect("the first image must enter");
    assert_eq!(
        names(&result),
        [vec!["first entered"], vec!["first"], vec!["first"]],
        "the first entry is answered as it is"
    );
    backend.set_run_mode(PlayRunMode::Running).expect("a running game");

    let second = project.publish("second");
    second.answer("Enter", &entry(RuntimeRole::Client, entered("second")));
    second.answer("Step", &Response::Step(Ok(stepped("stepped"))));
    let reload = backend.reload_scripts(&project.root()).expect("a new image restarts");
    assert_eq!(reload.mode, ScriptReloadMode::Full);

    assert_eq!(first.entered_with(), [given()]);
    assert_eq!(second.entered_with(), [given()]);
    assert_eq!(first.unloaded_by_games(), [unloaded()]);
    assert_eq!(second.unloaded_by_games(), [unloaded()]);
    let result = backend.step(1).expect("a scripted step");
    assert_eq!(result.frame, 1);
    assert_eq!(
        names(&result),
        [
            vec!["second entered", "stepped entered"],
            vec!["second", "stepped"],
            vec!["second", "stepped"],
        ]
    );
    let result = backend.step(1).expect("a second scripted step");
    assert_eq!(
        names(&result),
        [vec!["stepped entered"], vec!["stepped"], vec!["stepped"]],
        "the entry is answered with once"
    );
}

#[test]
fn a_poll_carries_a_restarted_games_entry_too() {
    let project = StandIn::new();
    let _first = project.publish("first");
    let mut backend = PlayChild::new();
    enter(&mut backend, &project.root()).expect("the first image must enter");
    let second = project.publish("second");
    second.answer("Enter", &entry(RuntimeRole::Client, entered("second")));
    let polled = entered("polled");
    second.answer(
        "Poll",
        &Response::Progress(Ok(PlayProgress {
            logs: polled.logs,
            failed_loads: polled.failed_loads,
            published_values: polled.published_values,
            ..PlayProgress::default()
        })),
    );
    backend.reload_scripts(&project.root()).expect("a new image restarts");

    let progress = backend.poll(None).expect("a scripted poll");

    let polled = PlayStepResult {
        frame: 0,
        logs: progress.logs,
        failed_loads: progress.failed_loads,
        published_values: progress.published_values,
    };
    assert_eq!(
        names(&polled),
        [
            vec!["second entered", "polled entered"],
            vec!["second", "polled"],
            vec!["second", "polled"],
        ]
    );
    assert_eq!(
        messages(backend.poll(None).expect("a second poll").logs),
        ["polled entered"]
    );
}

#[test]
fn a_game_that_starts_anew_hears_nothing_of_the_one_before() {
    let project = StandIn::new();
    let _first = project.publish("first");
    let mut backend = PlayChild::new();
    enter(&mut backend, &project.root()).expect("the first image must enter");
    let second = project.publish("second");
    second.answer("Enter", &entry(RuntimeRole::Client, entered("second")));
    second.write_to_stderr("Shutdown", "second ends\n");
    backend.reload_scripts(&project.root()).expect("a new image restarts");
    let third = project.publish("third");

    backend
        .enter(PlaySessionStart::new(&minimal_world(), &project.root()))
        .expect("the third image must enter");

    let result = backend.step(1).expect("a scripted step");
    assert_eq!(names(&result), [vec![""; 0], vec![""; 0], vec![""; 0]]);
    assert_eq!(messages(backend.take_stderr_logs()), [""; 0]);
    assert_eq!(third.entered_with(), [Vec::<PlayLaunchValue>::new()]);
    assert_eq!(third.unloaded_by_games(), [Vec::<UnloadedComponent>::new()]);

    let fourth = project.publish("fourth");
    fourth.answer("Enter", &entry(RuntimeRole::Client, entered("fourth")));
    backend.reload_scripts(&project.root()).expect("a new image restarts");
    backend.exit().expect("a scripted exit");
    enter(&mut backend, &project.root()).expect("the fourth image must enter again");
    let result = backend.step(1).expect("a scripted step");
    assert_eq!(names(&result), [vec![""; 0], vec![""; 0], vec![""; 0]]);
}

#[test]
fn the_last_lines_of_a_child_that_does_not_start_its_game_are_kept() {
    let project = StandIn::new();
    let image = project.publish("first");
    image.write_to_stderr("Enter", "entering\nno such level\n");
    image.die_at("Enter");
    let mut backend = PlayChild::new();

    let error = enter(&mut backend, &project.root()).expect_err("a child that dies must fail the enter");

    assert!(error.to_string().contains("exited with status 9"), "{error}");
    assert_eq!(messages(backend.take_stderr_logs()), ["entering", "no such level"]);
    assert!(matches!(backend.step(1), Err(PlayError::NotActive)));

    image.write_to_stderr("SetViewport", "no display\n");
    image.die_at("SetViewport");
    backend.set_viewport(PlayViewport::default()).expect("no child yet");
    enter(&mut backend, &project.root()).expect_err("a child that dies before its game must fail the enter");
    assert_eq!(messages(backend.take_stderr_logs()), ["no display"]);
}

#[test]
fn lines_are_answered_with_while_the_game_steps_restarts_and_ends() {
    let project = StandIn::new();
    let first = project.publish("first");
    first.write_to_stderr("Shutdown", "first ends\n");
    let mut backend = PlayChild::new();
    enter(&mut backend, &project.root()).expect("the first image must enter");
    let second = project.publish("second");
    second.write_to_stderr("Step", "stepping\n");
    second.write_to_stderr("Shutdown", "second ends\n");
    backend.reload_scripts(&project.root()).expect("a new image restarts");
    assert_eq!(messages(backend.take_stderr_logs()), ["first ends"]);

    second.die_at("Step");
    backend.step(1).expect_err("a child that dies must fail the step");
    assert_eq!(messages(backend.take_stderr_logs()), ["stepping"]);
    backend.exit().expect_err("a dead child cannot exit");
    assert_eq!(messages(backend.take_stderr_logs()), [""; 0]);

    enter(&mut backend, &project.root()).expect("the image must enter again");
    backend.exit().expect("a scripted exit");
    assert_eq!(messages(backend.take_stderr_logs()), ["second ends"]);
}

#[test]
fn what_a_preview_wrote_is_not_the_next_games() {
    let project = StandIn::new();
    let image = project.publish("first");
    image.answer(
        "RenderFrame",
        &Response::RenderFrame(Ok(RenderedFrame {
            path: "/frames/one.png".into(),
            width: 64,
            height: 32,
            non_blank: true,
            mean_luma: 0.5,
            failed_loads: Vec::new(),
        })),
    );
    image.write_to_stderr("RenderFrame", "rendering a preview\n");
    let mut backend = PlayChild::new();
    backend
        .render_frame(&minimal_world(), &project.root(), 64, 32, Path::new("/frames/one.png"))
        .expect("a scripted render");

    image.write_to_stderr("Enter", "entering\n");
    enter(&mut backend, &project.root()).expect("the image must enter");
    backend.exit().expect("a scripted exit");

    assert_eq!(messages(backend.take_stderr_logs()), ["entering"]);
}

#[test]
fn a_headless_game_is_not_told_what_the_game_view_was_set_to() {
    let project = StandIn::new();
    let first = project.publish("first");
    let mut backend = PlayChild::new();
    let show = |backend: &mut PlayChild| {
        backend.set_viewport(PlayViewport::default()).expect("no child yet");
        backend
            .set_present(PresentTarget {
                ring_path: "/frames/ring".into(),
                descriptor: FrameDescriptor::new(1, 64, 32).expect("valid frame descriptor"),
                scale: 1.0,
            })
            .expect("no child yet");
    };
    show(&mut backend);

    backend
        .enter(PlaySessionStart {
            view: InstanceView::Headless,
            ..PlaySessionStart::new(&minimal_world(), &project.root())
        })
        .expect("the first image must enter");
    let second = project.publish("second");
    backend.reload_scripts(&project.root()).expect("a new image restarts");
    backend.exit().expect("a scripted exit");

    assert_eq!(first.told_of_the_game_view(), [false, false]);
    assert_eq!(second.told_of_the_game_view(), [false, false]);

    let third = project.publish("third");
    show(&mut backend);
    enter(&mut backend, &project.root()).expect("the third image must enter");
    assert_eq!(third.told_of_the_game_view(), [true, true]);
}

#[test]
fn a_preview_after_a_headless_game_has_the_game_views_size() {
    let project = StandIn::new();
    let image = project.publish("first");
    let mut backend = PlayChild::new();
    backend.set_viewport(PlayViewport::default()).expect("no child yet");
    backend
        .enter(PlaySessionStart {
            view: InstanceView::Headless,
            ..PlaySessionStart::new(&minimal_world(), &project.root())
        })
        .expect("the image must enter");
    backend.exit().expect("a scripted exit");
    assert_eq!(image.told_of_the_game_view(), [false, false]);

    image.answer("RenderFrame", &Response::RenderFrame(Err(PlayError::NotActive)));
    backend
        .render_frame(&minimal_world(), &project.root(), 64, 32, Path::new("/frames/one.png"))
        .expect_err("a scripted refusal");

    assert_eq!(image.told_of_the_game_view(), [true, false]);
}

#[test]
fn a_server_is_played_by_its_own_program_which_a_reload_compares_and_restarts() {
    let project = StandIn::new();
    let client = project.publish("client");
    let first = project.publish_as(RuntimeRole::Server, "first");
    let patched = ScriptReloadResult {
        mode: ScriptReloadMode::Patch,
        message: "patched".to_owned(),
    };
    first.answer("ReloadScripts", &Response::ReloadScripts(Ok(patched)));
    let mut backend = PlayChild::new();
    enter_server(&mut backend, &project.root()).expect("the server's image must enter");

    let rebuilt_client = project.publish("rebuilt client");
    let reload = backend.reload_scripts(&project.root()).expect("a reload in place");
    assert_eq!(reload.mode, ScriptReloadMode::Patch, "the server's program is current");

    let second = project.publish_as(RuntimeRole::Server, "second");
    let reload = backend.reload_scripts(&project.root()).expect("a new image restarts");
    assert_eq!(reload.mode, ScriptReloadMode::Full);
    backend.step(1).expect("a scripted step");

    assert_eq!(first.entered_with(), [given()]);
    assert_eq!(second.entered_with(), [given()]);
    assert_eq!([client.has_run(), rebuilt_client.has_run()], [false, false]);
}

#[test]
fn a_game_whose_program_plays_the_other_role_does_not_run() {
    let project = StandIn::new();
    let image = project.publish_as(RuntimeRole::Server, "server");
    image.answer("Enter", &entry(RuntimeRole::Client, PlayStepResult::default()));
    let mut backend = PlayChild::new();

    let error = enter_server(&mut backend, &project.root()).expect_err("a client's program is no server");

    assert!(
        matches!(
            error,
            PlayError::WrongRole {
                game: RuntimeRole::Server,
                program: RuntimeRole::Client,
            }
        ),
        "{error:?}"
    );
    assert!(matches!(backend.step(1), Err(PlayError::NotActive)));
}

/// Where a game shows its frames, in the ring file `name`.
fn shown_in(name: &str, generation: u64) -> PresentTarget {
    PresentTarget {
        ring_path: Path::new("/frames").join(name),
        descriptor: FrameDescriptor::new(generation, 64, 32).expect("valid frame descriptor"),
        scale: 1.0,
    }
}

/// A backend whose client died under a step, which leaves the dead child and
/// the ring of its game.
fn backend_of_a_dead_client(project: &StandIn) -> PlayChild {
    let client = project.publish("first");
    client.die_at("Step");
    let mut backend = PlayChild::new();
    backend.set_present(shown_in("first.ring", 1)).expect("no child yet");
    enter(&mut backend, &project.root()).expect("the client's image must enter");
    backend.step(1).expect_err("a child that dies must fail the step");
    backend
}

#[test]
fn the_start_after_a_game_died_has_the_view_set_since() {
    let project = StandIn::new();
    let mut backend = backend_of_a_dead_client(&project);
    let next = project.publish("next");
    let size = PlayViewport {
        width: 640,
        height: 360,
        ..PlayViewport::default()
    };

    backend.set_viewport(size).expect("the size is for the next child");
    backend
        .set_present(shown_in("next.ring", 2))
        .expect("the ring is for the next child");
    enter(&mut backend, &project.root()).expect("the next image must enter");

    let mut sizes = Vec::new();
    let mut rings = Vec::new();
    for request in next.requests() {
        match request {
            Request::SetViewport { viewport } => sizes.push(viewport),
            Request::SetPresent { present } => rings.push(present.ring_path),
            _ => {}
        }
    }
    assert_eq!(sizes, [size]);
    assert_eq!(rings, [Path::new("/frames/next.ring")]);
}

#[test]
fn frame_slots_shared_after_a_game_died_are_for_the_next_child() {
    let project = StandIn::new();
    let mut backend = backend_of_a_dead_client(&project);

    backend
        .share_frame_slots(rejected_frame_slots(2))
        .expect("a dead child must not refuse the slots of the next one");

    let error =
        enter(&mut backend, &project.root()).expect_err("the next child is sent the slots, which are one too many");
    assert!(matches!(error, PlayError::FramesNotShared(_)), "{error:?}");
}

#[test]
fn a_lost_child_says_how_it_was_lost_after_its_view_was_set() {
    let project = StandIn::new();
    let mut backend = backend_of_a_dead_client(&project);

    backend
        .set_viewport(PlayViewport::default())
        .expect("the size is for the next child");

    let error = backend.poll(None).expect_err("a dead child has no progress");
    assert!(error.to_string().contains("exited with status 9"), "{error}");
}

#[test]
fn a_preview_after_a_client_died_is_drawn_by_a_new_child_without_the_ring() {
    let project = StandIn::new();
    let mut backend = backend_of_a_dead_client(&project);
    let next = project.publish("next");
    next.answer("RenderFrame", &Response::RenderFrame(Err(PlayError::NotActive)));
    backend
        .set_viewport(PlayViewport::default())
        .expect("the size is for the next child");

    let error = backend
        .render_frame(&minimal_world(), &project.root(), 64, 32, Path::new("/frames/one.png"))
        .expect_err("a scripted refusal");

    assert!(matches!(error, PlayError::NotActive), "{error:?}");
    assert_eq!(next.told_of_the_game_view(), [true, false]);
}

/// A backend whose server died under a step, which leaves the dead child.
fn backend_of_a_dead_server(project: &StandIn) -> PlayChild {
    let server = project.publish_as(RuntimeRole::Server, "server");
    server.die_at("Step");
    let mut backend = PlayChild::new();
    backend.set_viewport(PlayViewport::default()).expect("no child yet");
    enter_server(&mut backend, &project.root()).expect("the server's image must enter");
    backend.step(1).expect_err("a child that dies must fail the step");
    backend
}

#[test]
fn a_preview_after_a_server_died_is_drawn_by_the_client() {
    let project = StandIn::new();
    let client = project.publish("client");
    client.answer("RenderFrame", &Response::RenderFrame(Err(PlayError::NotActive)));
    let mut backend = backend_of_a_dead_server(&project);

    let error = backend
        .render_frame(&minimal_world(), &project.root(), 64, 32, Path::new("/frames/one.png"))
        .expect_err("a scripted refusal");

    assert!(matches!(error, PlayError::NotActive), "{error:?}");
    assert_eq!(client.told_of_the_game_view(), [true, false]);
}

#[test]
fn a_bake_after_a_game_died_runs_in_the_prebuilt_child() {
    assert!(
        std::env::var_os(CHILD_PATH_VAR).is_some(),
        "{CHILD_PATH_VAR} must be set to the compiled acacia-play-child binary"
    );
    for backend_of_a_dead_game in [backend_of_a_dead_client, backend_of_a_dead_server] {
        let project = StandIn::new();
        let mut backend = backend_of_a_dead_game(&project);

        let bake = backend.bake_nav_mesh(&[], &[], &NavBakeParams::default());

        let answer = format!("{bake:?}");
        assert!(!answer.contains("exited with status"), "{answer}");
    }
}
