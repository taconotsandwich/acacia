//! The roles the Build Scripts command builds the project's scripts for.

use super::*;
use acacia_asset::RuntimeRole::{self, Client, Server};
use acacia_editor::package::PresetCounts;
use acacia_editor_host::render_coordinator::tick::EditorSurfaceMetrics;
use acacia_editor_host::test_support::script_builds::ScriptBuilds;
use acacia_editor_ui::workflow::EditorWorkflow;
use acacia_ui_api::UIActionId;
use transport::{Backend, project_with};

const PLANS: &str = "[[plans.served.instance]]\nname = \"server\"\nrole = \"server\"\n\
                     [[plans.served.instance]]\nname = \"player\"\n\
                     [[plans.servers.instance]]\nname = \"server\"\nrole = \"server\"\n";

/// The halves the command builds while Play runs `plan`, or outside Play.
fn built(plan: Option<&'static str>) -> Vec<RuntimeRole> {
    let (temp, mut app, thread, _) = project_with(Backend::default(), PLANS);
    let manifest = temp.path().join("test-project.acaprj");
    let project = std::fs::read_to_string(&manifest).unwrap();
    let scripted = project.replace("enabled = []", "enabled = [\"acacia-script-cs\"]");
    std::fs::write(manifest, scripted).unwrap();
    if let Some(plan) = plan {
        thread
            .handle()
            .with_session(move |session| {
                session.choose_play_plan(plan, PresetCounts::default()).unwrap();
                session.enter_play_mode().unwrap();
            })
            .unwrap();
        run_until_idle(&mut app);
    }
    let builds = thread
        .handle()
        .with_services(|services| ScriptBuilds::of(services.background()))
        .unwrap();

    let workflow = app.world.resource::<EditorWorkflow>().clone();
    let command = UIActionId::from_name("--build-scripts");
    let metrics = EditorSurfaceMetrics {
        world: None,
        asset_preview: None,
        game_view: None,
    };
    workflow.dispatch(command, &thread.handle(), metrics).unwrap().unwrap();
    run_until_idle(&mut app);

    let halves = thread
        .handle()
        .with_services(move |services| builds.take(services.background()))
        .unwrap();
    app.shutdown().unwrap();
    thread.stop().unwrap();
    halves.into_iter().map(|(role, _)| role).collect()
}

#[test]
fn build_scripts_covers_the_roles_of_the_running_games() {
    assert_eq!(built(None), [Client]);
    assert_eq!(built(Some("Client")), [Client]);
    assert_eq!(built(Some("served")), [Client, Server]);
    assert_eq!(built(Some("servers")), [Client, Server]);
}
