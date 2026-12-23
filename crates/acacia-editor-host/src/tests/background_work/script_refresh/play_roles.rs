//! The roles Play checks and builds before it starts the games of a plan.

use super::*;
use crate::play_builds::{PendingPlayBuilds, PlayBuildCheck, PlayBuildPoll};
use crate::play_presentation::{PlayBuildProgress, RebuildDecision};
use acacia_asset::RuntimeRole;
use acacia_editor::package::PresetCounts;
use acacia_editor::play::{PlayError, PlayModeBackend, PlaySessionStart, PlayStepResult, PlayViewport};
use acacia_node::NodeFile;

const NONE: BuildRoles = BuildRoles {
    client: false,
    server: false,
};

const PLANS: &str = r#"
[[plans.served.instance]]
name = "server"
role = "server"
[[plans.served.instance]]
name = "player"
[[plans.servers.instance]]
name = "server"
role = "server"
count = 2
[[plans.browser.instance]]
name = "player"
target = "web"
"#;

/// A plugin whose crate is gone: a check passes over it, and a build of it
/// fails before it starts a compiler.
const LOST_PLUGIN: &str = "[native_plugins]\ngame = { path = \"missing\", importers = false }\n";

/// The project of the fixture with [`PLANS`] and `tables` in its manifest.
fn planned(tables: &str) -> Fixture {
    let f = Fixture::new();
    let manifest = f.temp.path().join("acacia.toml");
    let project = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(manifest, format!("{project}{tables}{PLANS}")).unwrap();
    f
}

fn choose(f: &Fixture, plan: &str) {
    f.session
        .borrow_mut()
        .choose_play_plan(plan, PresetCounts::default())
        .unwrap();
}

fn checked(f: &Fixture) -> PlayBuildCheck {
    assert!(f.play.begin_build_check().unwrap());
    f.play.wait_for_build_check();
    let PlayBuildPoll::Ready(Ok(check)) = f.play.poll_build_check() else {
        panic!("the build check of the project ended");
    };
    check
}

#[test]
fn a_check_covers_the_roles_the_chosen_plan_starts() {
    let f = planned("");
    for (plan, scripts, native_plugins) in [
        ("Client", BuildRoles::CLIENT, NONE),
        ("served", BuildRoles::BOTH, BuildRoles::SERVER),
        ("servers", BuildRoles::SERVER, BuildRoles::SERVER),
    ] {
        choose(&f, plan);
        let pending = PendingPlayBuilds {
            scripts,
            native_plugins,
        };
        assert_eq!(checked(&f).pending(), pending, "{plan}");
        f.play.cancel_build_check();
    }
}

#[test]
fn play_refuses_a_plan_it_cannot_start_before_it_builds_anything() {
    let f = planned("");
    choose(&f, "browser");
    assert!(f.play.begin_build_check().unwrap());
    f.play.wait_for_build_check();

    let Err(refused) = f.play.advance_build_check(&f.background, None) else {
        panic!("Play started a game in a browser");
    };

    assert!(refused.to_string().contains("'player'"), "{refused}");
    assert!(f.session.borrow().jobs().is_empty());
}

#[test]
fn a_rebuild_compiles_the_scripts_of_each_role_the_plan_starts() {
    for (plan, built) in [
        ("Client", &[RuntimeRole::Client][..]),
        ("served", &[RuntimeRole::Client, RuntimeRole::Server]),
        ("servers", &[RuntimeRole::Server]),
    ] {
        let mut f = planned(LOST_PLUGIN);
        choose(&f, plan);
        assert!(f.play.begin_build_check().unwrap());
        f.play.wait_for_build_check();
        let progress = f.play.advance_build_check(&f.background, None).unwrap();
        assert!(matches!(progress, PlayBuildProgress::Prompt(_)), "{plan}");
        let start = f
            .play
            .decide_rebuild(RebuildDecision::Build, &f.background, None)
            .unwrap()
            .unwrap();
        assert!(start.worker_started, "{}", start.result.message);
        for _ in 1..built.len() {
            f.release.send(()).unwrap();
        }
        f.finish();
        assert_eq!(*f.builder.roles.lock().unwrap(), built, "{plan}");
    }
}

/// Refuses every game, because the build of this role is missing.
#[derive(Debug)]
struct Unbuilt(RuntimeRole);

impl PlayModeBackend for Unbuilt {
    fn set_viewport(&mut self, _: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }
    fn enter(&mut self, start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        Err(PlayError::NativeScriptsNotBuilt {
            project_root: start.project_root.to_owned(),
            role: self.0,
            reason: "the program was never built".to_owned(),
        })
    }
    fn step(&mut self, _: u32) -> Result<PlayStepResult, PlayError> {
        Err(PlayError::NotActive)
    }
    fn exit(&mut self) -> Result<(), PlayError> {
        Ok(())
    }
    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        Err(PlayError::NotActive)
    }
    fn is_active(&self) -> bool {
        false
    }
    fn scripts_loaded(&self) -> bool {
        false
    }
}

#[test]
fn a_game_refused_over_its_missing_build_has_that_role_built() {
    for (role, failure) in [
        (RuntimeRole::Client, "Build Plugins failed: "),
        (RuntimeRole::Server, "Build Plugins failed: the server build failed: "),
    ] {
        let mut f = planned(LOST_PLUGIN);
        f.session.borrow_mut().install_play_backend(Unbuilt(role)).unwrap();

        let start = f
            .play
            .enter_or_build_native_plugins(&f.background, None)
            .unwrap()
            .expect("the missing build starts");

        assert!(start.worker_started, "{}", start.result.message);
        f.finish();
        let jobs = f.session.borrow().jobs();
        let [job] = jobs.as_slice() else {
            panic!("one refusal starts one build, not {jobs:?}");
        };
        assert_eq!(job.status, EditorJobStatus::Failed);
        assert!(job.message.starts_with(failure), "{}", job.message);
        assert_eq!(
            job.message.contains("the server build failed"),
            role.is_server(),
            "{}",
            job.message
        );
    }
}
