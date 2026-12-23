//! A project whose published Play image is a shell script that speaks the
//! protocol, so a case decides what the child answers and writes, and reads
//! what it was asked.

use std::path::{Path, PathBuf};
use std::process::Command;

use acacia_project::{
    manifest::ProjectManifest, native_plugins::play_image::ProjectPlayImage, play_plan::InstanceView,
};
use acacia_scripting_core::ScriptReloadMode;

use super::{publish_image, scratch_project};
use crate::ipc::{self, Request, RequestEnvelope, Response};
use crate::{
    FrameDescriptor, PlayChild, PlayError, PlayFailedLoad, PlayLaunchValue, PlayLog, PlayModeBackend, PlayProgress,
    PlayRunMode, PlaySessionStart, PlayStepResult, PlayViewport, PresentTarget, RenderedFrame,
    backend_contract::minimal_world,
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

impl StandIn {
    fn new() -> Self {
        Self {
            project: scratch_project("parallel = false\n"),
        }
    }

    fn root(&self) -> PathBuf {
        self.project.path().canonicalize().expect("project root")
    }

    /// Publish a child that enters, runs and ends without a word, as the image
    /// the project's next start runs.
    fn publish(&self, name: &str) -> Image {
        let project = self.root();
        let manifest = ProjectManifest::load(&project).expect("project manifest");
        let program = publish_image(
            &project,
            &acacia_project::native_plugins::play_image::image_root(&project),
            name,
            ProjectPlayImage::fingerprint(&manifest).unwrap(),
        );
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
        image.answer("Enter", &Response::Step(Ok(PlayStepResult::default())));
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

fn enter(backend: &mut PlayChild, project_root: &Path) -> Result<PlayStepResult, PlayError> {
    backend.enter(PlaySessionStart {
        launch_values: &given(),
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
    first.answer("Enter", &Response::Step(Ok(entered("first"))));
    let mut backend = PlayChild::new();
    let result = enter(&mut backend, &project.root()).expect("the first image must enter");
    assert_eq!(
        names(&result),
        [vec!["first entered"], vec!["first"], vec!["first"]],
        "the first entry is answered as it is"
    );
    backend.set_run_mode(PlayRunMode::Running).expect("a running game");

    let second = project.publish("second");
    second.answer("Enter", &Response::Step(Ok(entered("second"))));
    second.answer("Step", &Response::Step(Ok(stepped("stepped"))));
    let reload = backend.reload_scripts(&project.root()).expect("a new image restarts");
    assert_eq!(reload.mode, ScriptReloadMode::Full);

    assert_eq!(first.entered_with(), [given()]);
    assert_eq!(second.entered_with(), [given()]);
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
    second.answer("Enter", &Response::Step(Ok(entered("second"))));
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
    second.answer("Enter", &Response::Step(Ok(entered("second"))));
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

    let fourth = project.publish("fourth");
    fourth.answer("Enter", &Response::Step(Ok(entered("fourth"))));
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
