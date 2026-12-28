//! The roles Play checks and builds before it starts the games of a plan.

use super::*;
use crate::play_builds::{PendingPlayBuilds, PlayBuildCheck, PlayBuildPoll};
use crate::play_presentation::{PlayBuildProgress, RebuildDecision};
use acacia_asset::RuntimeRole;
use acacia_editor::package::PresetCounts;
use acacia_editor::play::{PlayError, PlayModeBackend, PlaySessionStart, PlayStepResult, PlayViewport};
use acacia_editor_protocol::routes::PlayAction;
use acacia_node::NodeFile;
use acacia_project::native_plugins::TARGET_TRIPLE;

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

/// A built library for the editor that the project lacks: a client's build is
/// missing, and making it fails before the server's half.
fn lost_library() -> String {
    let library = acacia_dylib::dylib_filename("game");
    format!(
        "[native_plugins]\n\
         game = {{ importers = false, editor = true, library = {{ {TARGET_TRIPLE} = \"plugins/{library}\" }} }}\n"
    )
}

/// The project of the fixture with [`PLANS`] and `tables` in its manifest.
pub(super) fn planned(tables: &str) -> Fixture {
    with_plans(Fixture::new(), tables)
}

/// `f` with [`PLANS`] and `tables` in the manifest of its project.
pub(super) fn with_plans(f: Fixture, tables: &str) -> Fixture {
    let manifest = acacia_project::manifest::find_project_manifest(f.temp.path()).unwrap();
    let project = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(manifest, format!("{project}{tables}{PLANS}")).unwrap();
    f
}

pub(super) fn choose(f: &Fixture, plan: &str) {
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

/// Refuses every game, because the build of this role is missing: that of its
/// scripts, or else that of its program.
#[derive(Clone, Copy, Debug)]
struct Unbuilt {
    role: RuntimeRole,
    scripts: bool,
}

impl Unbuilt {
    fn program(role: RuntimeRole) -> Self {
        Self { role, scripts: false }
    }

    fn scripts(role: RuntimeRole) -> Self {
        Self { role, scripts: true }
    }
}

impl PlayModeBackend for Unbuilt {
    fn set_viewport(&mut self, _: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }
    fn enter(&mut self, start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        Err(if self.scripts {
            PlayError::ScriptsNotBuilt {
                role: self.role,
                scripts_dir: start.project_root.join("builds"),
            }
        } else {
            PlayError::NativeScriptsNotBuilt {
                project_root: start.project_root.to_owned(),
                role: self.role,
                reason: "the program was never built".to_owned(),
            }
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
    fn new_instance(&self) -> Option<Box<dyn PlayModeBackend + Send>> {
        Some(Box::new(*self))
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
        let backend = Unbuilt::program(role);
        f.session.borrow_mut().install_play_backend(backend).unwrap();

        let entry = f.play.enter_or_build(&f.background, None, None).unwrap();
        let start = entry.into_build().expect("the missing build starts");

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

/// Have Play ask about the builds of the plan "served", whose scripts are
/// built, let `meanwhile` happen, then play anyway. Every game is refused over
/// the server's program. This is the job that follows.
fn recovered(meanwhile: impl FnOnce(&Fixture)) -> acacia_editor::session::EditorJobSnapshot {
    let mut f = planned(&lost_library());
    let backend = Unbuilt::program(RuntimeRole::Server);
    f.session.borrow_mut().install_play_backend(backend).unwrap();
    for role in [RuntimeRole::Client, RuntimeRole::Server] {
        super::play_wait::mark_fresh(&f, role);
    }
    choose(&f, "served");
    assert!(f.play.begin_build_check().unwrap());
    f.play.wait_for_build_check();
    let progress = f.play.advance_build_check(&f.background, None).unwrap();
    assert!(matches!(progress, PlayBuildProgress::Prompt(_)));
    meanwhile(&f);
    let start = f
        .play
        .decide_rebuild(RebuildDecision::PlayAnyway, &f.background, None)
        .unwrap()
        .expect("the missing builds start");
    assert!(start.worker_started, "{}", start.result.message);
    f.finish();
    let mut jobs = f.session.borrow().jobs();
    assert_eq!(jobs.len(), 1, "one refusal starts one build, not {jobs:?}");
    jobs.remove(0)
}

#[test]
fn a_start_with_both_builds_missing_builds_them_in_one_job() {
    let job = recovered(|_| {});
    assert_eq!(job.label, "Build Plugins");
    assert_eq!(job.status, EditorJobStatus::Failed);
    let client_first = !job.message.contains("the server build failed");
    assert!(client_first, "{}", job.message);
}

#[test]
fn a_build_that_is_there_by_the_time_of_the_refusal_is_not_made_again() {
    let job = recovered(|f| {
        let manifest = acacia_project::manifest::find_project_manifest(f.temp.path()).unwrap();
        let project = std::fs::read_to_string(&manifest).unwrap();
        std::fs::write(manifest, project.replace(&lost_library(), LOST_PLUGIN)).unwrap();
    });
    let server_alone = job.message.contains("the server build failed");
    assert!(server_alone, "{}", job.message);
}

#[test]
fn the_missing_builds_are_those_of_the_named_plan_or_of_the_one_chosen_by_then() {
    let f = planned(&lost_library());
    let plans = [
        ("served", BuildRoles::BOTH),
        ("servers", BuildRoles::SERVER),
        ("Client", BuildRoles::CLIENT),
        ("browser", NONE),
    ];
    for (plan, roles) in plans {
        let missing = PendingPlayBuilds {
            scripts: roles,
            native_plugins: roles,
        };
        choose(&f, "Client");
        assert_eq!(f.play.missing_builds(Some(plan)), missing, "{plan}");
        choose(&f, plan);
        assert_eq!(f.play.missing_builds(None), missing, "{plan}");
    }
}

/// Enter Play as a route does, with `plan` or the chosen one.
fn enter_by_route(f: &Fixture, plan: Option<&str>) -> crate::live_routes::RequestOutcome {
    use acacia_editor_protocol::{
        EditorHostRequest,
        routes::{ApplicationRoute, api},
    };
    let mut request = EditorHostRequest::new(api::EDITOR_SESSION_APPLICATION_ENTER_PLAY_MODE);
    if let Some(plan) = plan {
        request = request.with_argument("plan", plan.into());
    }
    crate::live_routes::dispatch_play_application_route(
        &f.play,
        &f.background,
        None,
        ApplicationRoute::EditorApplicationEnterPlayMode,
        &request,
    )
    .unwrap()
}

/// The session job `outcome` says its work goes on as.
fn job_of(outcome: &crate::live_routes::RequestOutcome) -> acacia_editor::session::EditorJobId {
    assert!(outcome.response.is_success(), "{:?}", outcome.response);
    let Some(crate::live_routes::RouteWork::Running(job)) = outcome.work else {
        panic!("the route started no build: {:?}", outcome.work);
    };
    job
}

/// A project whose plans have scripts to build and no program, played by
/// games that run nothing.
fn scripted() -> Fixture {
    let f = planned(LOST_PLUGIN);
    let backend = crate::test_support::games::Games::default();
    f.session.borrow_mut().install_play_backend(backend).unwrap();
    f
}

fn games(f: &Fixture) -> Vec<String> {
    let games = f.session.borrow().play_instances();
    games.into_iter().map(|game| game.name).collect()
}

#[test]
fn the_route_that_enters_play_builds_what_its_plan_lacks_and_then_plays_that_plan() {
    let mut f = scripted();

    let started = enter_by_route(&f, Some("served"));

    let job = job_of(&started);
    assert_eq!(f.session.borrow().jobs()[0].id, job);
    assert!(!f.play.status().backend_active);
    f.release.send(()).unwrap();
    f.finish();
    let built = f.builder.roles.lock().unwrap().clone();
    assert_eq!(built, [RuntimeRole::Client, RuntimeRole::Server]);
    assert!(f.play.status().backend_active);
    assert_eq!(games(&f), ["server", "player"]);
    assert_eq!(f.builds(), 1);
    assert_eq!(super::play_wait::errors(&f), [""; 0]);

    let again = enter_by_route(&f, Some("served"));
    assert_eq!(again.work, None, "a plan that plays has nothing built for it");
    assert!(!again.response.is_success());
    f.play.exit().unwrap();
}

#[test]
fn the_game_view_route_builds_what_the_chosen_plan_lacks() {
    let mut f = scripted();
    choose(&f, "served");
    let enter = |f: &Fixture| crate::live_routes::game_view_play(&f.play, &f.background, None, PlayAction::Enter);

    job_of(&enter(&f));

    f.release.send(()).unwrap();
    f.finish();
    assert_eq!(games(&f), ["server", "player"]);
    f.play.exit().unwrap();

    choose(&f, "Client");
    let entered = enter(&f);
    assert_eq!(entered.work, None);
    let state = serde_json::to_value(entered.response.value).unwrap();
    assert_eq!(state["state"], "Playing");
    f.play.exit().unwrap();
}

#[test]
fn a_plan_entered_by_a_route_waits_for_the_build_that_runs_and_the_one_after_it() {
    let mut f = scripted();
    f.save_script();
    f.tick(QUIET);
    let running = f.session.borrow().jobs()[0].id;

    let waits = enter_by_route(&f, Some("served"));

    assert_eq!(job_of(&waits), running);
    f.finish();
    assert!(!f.play.status().backend_active, "the server's scripts come next");
    f.finish();
    let built = f.builder.roles.lock().unwrap().clone();
    assert_eq!(built, [RuntimeRole::Client, RuntimeRole::Server]);
    assert_eq!(games(&f), ["server", "player"]);
    f.play.exit().unwrap();
}

#[test]
fn a_game_refused_over_its_scripts_has_them_built_once() {
    for (plan, role) in [("Client", RuntimeRole::Client), ("servers", RuntimeRole::Server)] {
        let mut f = planned(LOST_PLUGIN);
        let backend = Unbuilt::scripts(role);
        f.session.borrow_mut().install_play_backend(backend).unwrap();

        job_of(&enter_by_route(&f, Some(plan)));
        f.finish();

        assert_eq!(*f.builder.roles.lock().unwrap(), [role], "{plan}");
        assert!(!f.background.is_building(), "{plan}");
        assert!(!f.play.status().backend_active, "{plan}");
        let errors = super::play_wait::errors(&f);
        let [error] = errors.as_slice() else {
            panic!("the refusal after the build is said once, not {errors:?}");
        };
        assert!(error.contains("compiled scripts are not available"), "{error}");
    }
}

#[test]
fn a_build_that_failed_leaves_the_plan_a_route_named_unplayed() {
    let mut f = scripted();
    *f.builder.failure.lock().unwrap() = Some(EditorProjectError::DotnetBuildFailed("no compiler".into()));

    job_of(&enter_by_route(&f, Some("served")));
    f.finish();
    assert!(!f.play.status().backend_active);

    f.play.enter(None).unwrap();
    assert_eq!(games(&f), ["client"]);
    f.play.exit().unwrap();
}
