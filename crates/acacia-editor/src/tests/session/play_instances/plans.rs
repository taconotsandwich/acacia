//! The plans Play offers and starts: those of the editor, of the project and
//! of the packages, the choice among them, and what Play refuses to start.

use std::path::{Path, PathBuf};

use acacia_paths::AcaciaPaths;

use crate::host::tests::play_plans::MATCH;
use crate::package::PresetCounts;
use crate::session::{
    CLIENT_PLAN, EditorSession, PlayPlanCount, PlayPlanOption, PlayPlanSource, PlayPlans, SessionPlanError,
};
use crate::state::ConsoleLevel;

use super::games::world;
use super::*;

/// Two plans of the project. The first game of "duel" plays the world of
/// index 1, and the second one the open world.
const DUEL_AND_SOLO: &str = r#"
[[plans.solo.instance]]
name = "one"

[[plans.duel.instance]]
name = "red"
world = "assets/worlds/arena.acacia"

[[plans.duel.instance]]
name = "blue"
view = "headless"
launch = { "player.color" = "blue" }
"#;

/// A plan of a server and a client that name no world.
const SERVED: &str = r#"
[[plans.served.instance]]
name = "host"
role = "server"

[[plans.served.instance]]
name = "player"
"#;

/// A project with `plans`, the package of the presets, the world "arena" and
/// a folder for the editor's state beside it.
struct Project {
    temp: tempfile::TempDir,
}

impl Project {
    fn new(plans: &str) -> Self {
        crate::initialize_editor_registry();
        let project = Self {
            temp: tempfile::tempdir().unwrap(),
        };
        project.write_plans(plans);
        let worlds = project.root().join("assets/worlds");
        std::fs::create_dir_all(&worlds).unwrap();
        acacia_node::write_node_file(&worlds.join("arena.acacia"), &world(1)).unwrap();
        project
    }

    fn root(&self) -> PathBuf {
        self.temp.path().join("arena-game")
    }

    fn write_plans(&self, plans: &str) {
        self.write_manifest(&[MATCH.package], plans);
    }

    fn write_manifest(&self, packages: &[&str], plans: &str) {
        std::fs::create_dir_all(self.root()).unwrap();
        let manifest = format!(
            "[project]\nversion = \"0.1.0\"\n\n\
             [engine.packages]\nenabled = {packages:?}\n{plans}"
        );
        std::fs::write(
            acacia_project::manifest::find_project_manifest(self.root()).unwrap(),
            manifest,
        )
        .unwrap();
    }

    fn paths(&self) -> AcaciaPaths {
        AcaciaPaths::from_root(self.temp.path().join("editor-state"))
    }

    /// The file the editor keeps the choice for this project in.
    fn choice_file(&self) -> PathBuf {
        self.paths()
            .scene_view_file(&self.root())
            .with_file_name("play-plan.toml")
    }

    /// The project open in the editor, with three games to start.
    fn open(&self) -> Play {
        self.open_at(&self.root())
    }

    fn open_at(&self, root: &Path) -> Play {
        let mut play = Play::of_project(root, [Game::default(), Game::default(), Game::default()]);
        play.session.set_user_paths(Some(self.paths()));
        play
    }
}

const KEPT: PresetCounts<Option<u16>> = PresetCounts {
    servers: None,
    clients: None,
    bots: None,
};

fn clients(count: u16) -> PresetCounts<Option<u16>> {
    PresetCounts {
        clients: Some(count),
        ..KEPT
    }
}

/// The names of the plans on offer.
fn offered(session: &EditorSession) -> Vec<String> {
    let plans = session.play_plans().unwrap();
    plans.into_iter().map(|plan| plan.name).collect()
}

/// The plan Play starts.
fn chosen(session: &EditorSession) -> PlayPlanOption {
    let mut plans = session.play_plans().unwrap();
    plans.retain(|plan| plan.chosen);
    assert_eq!(plans.len(), 1, "one plan is chosen: {plans:?}");
    plans.remove(0)
}

/// The numbers `plan` starts with, as servers, clients and bots.
fn numbers(plan: &PlayPlanOption) -> [u16; 3] {
    let counts = plan.counts.unwrap();
    [counts.servers.value, counts.clients.value, counts.bots.value]
}

/// The plans of the snapshot the session last published.
fn published(session: &EditorSession) -> PlayPlans {
    session.snapshot_handle().read().snapshot.play_plans.clone()
}

/// The name of the plan the published snapshot says is chosen, and the names
/// of all it shows.
fn published_names(session: &EditorSession) -> (String, Vec<String>) {
    let plans = published(session);
    let names = plans.options.into_iter().map(|plan| plan.name).collect();
    (plans.chosen, names)
}

fn shown<const N: usize>(chosen: &str, names: [&str; N]) -> (String, Vec<String>) {
    (chosen.to_owned(), names.map(str::to_owned).into())
}

/// The node each game started with, which tells its world.
fn started_worlds(play: &mut Play) -> Vec<uuid::Uuid> {
    (0..play.session.play_instances().len())
        .map(|index| {
            play.session.focus_play_instance(index).unwrap();
            play.session.play_snapshot().unwrap().nodes[0].id
        })
        .collect()
}

fn started_names(play: &Play) -> Vec<String> {
    let games = play.session.play_instances();
    games.into_iter().map(|game| game.name).collect()
}

/// The text Play refuses the plan "refused" with, which is all of the
/// project's plans, once it is certain that nothing started.
fn refusal(instances: &str) -> String {
    let project = Project::new(instances);
    let mut play = project.open();
    play.session.set_console_clear_on_play(true);
    play.session
        .push_console_entry(crate::state::ConsoleEntry::warn("kept", "test"));

    let refusal = play.session.enter_play_plan(Some("refused")).unwrap_err();

    assert!(play.calls().is_empty(), "a game started");
    assert_eq!(play.session.play_session_state(), Stopped);
    assert_eq!(said(&play, "kept"), 1, "a refused Play leaves the Console");
    refusal.to_string()
}

#[test]
fn play_offers_the_editors_plan_then_the_projects_then_the_packages() {
    let project = Project::new(DUEL_AND_SOLO);
    let play = project.open();

    let plans = play.session.play_plans().unwrap();

    let option = |name: &str, source| PlayPlanOption {
        name: name.to_owned(),
        source,
        chosen: name == CLIENT_PLAN,
        counts: None,
    };
    let preset = PlayPlanOption {
        counts: Some(MATCH.counts.map(|count| PlayPlanCount {
            value: count.default,
            default: count.default,
            limit: count.limit,
        })),
        ..option("match", PlayPlanSource::Package("acacia-http"))
    };
    assert_eq!(
        plans,
        [
            option("Client", PlayPlanSource::Editor),
            option("duel", PlayPlanSource::Project),
            option("solo", PlayPlanSource::Project),
            preset,
        ]
    );
}

#[test]
fn without_a_manifest_or_a_project_the_client_plan_is_the_only_one() {
    let project = Project::new("");
    std::fs::remove_file(acacia_project::manifest::find_project_manifest(std::path::Path::new(&project.root())).unwrap()).unwrap();

    assert_eq!(offered(&project.open().session), ["Client"]);
    assert_eq!(offered(&EditorSession::new()), ["Client"]);
}

#[test]
fn a_preset_is_on_offer_only_with_its_package() {
    let project = Project::new("");
    let mut play = project.open();

    let with: [&[&str]; 2] = [&["acacia-http"], &["acacia-http-server"]];
    for packages in with {
        project.write_manifest(packages, DUEL_AND_SOLO);
        assert_eq!(
            offered(&play.session),
            ["Client", "duel", "solo", "match"],
            "{packages:?}"
        );
    }
    let without: [&[&str]; 2] = [&[], &["acacia-persistence"]];
    for packages in without {
        project.write_manifest(packages, DUEL_AND_SOLO);
        assert_eq!(offered(&play.session), ["Client", "duel", "solo"], "{packages:?}");
    }
    let refusal = play.session.choose_play_plan("match", KEPT).unwrap_err();
    assert_eq!(
        refusal.to_string(),
        "Play has no plan 'match'; its plans are: Client, duel, solo"
    );
}

#[test]
fn a_name_the_project_uses_is_the_projects() {
    let project = Project::new("[[plans.match.instance]]\nname = \"own\"\n");
    let mut play = project.open();

    let plan = play.session.play_plans().unwrap().remove(1);
    assert_eq!((plan.name.as_str(), plan.source), ("match", PlayPlanSource::Project));
    assert_eq!(plan.counts, None);
    assert_eq!(offered(&play.session), ["Client", "match"]);

    play.session.enter_play_plan(Some("match")).unwrap();
    assert_eq!(started_names(&play), ["own"]);
}

#[test]
fn a_manifest_that_cannot_be_read_is_refused_and_not_fatal() {
    let project = Project::new("[[plans.broken.instance]]\nname = \"Not Kebab\"\n");
    let mut play = project.open();

    let error = play.session.play_plans().unwrap_err();
    assert!(matches!(error, SessionPlanError::Manifest(_)), "{error:?}");
    assert!(
        error.to_string().starts_with("The project's plans cannot be read: "),
        "{error}"
    );
    play.session.choose_play_plan("broken", KEPT).unwrap_err();
    play.session.enter_play_plan(Some("broken")).unwrap_err();
    assert!(play.calls().is_empty());

    project.write_manifest(&["acacia-of-another-engine"], "");
    let error = play.session.play_plans().unwrap_err();
    assert!(matches!(error, SessionPlanError::Manifest(_)), "{error:?}");
    assert!(error.to_string().contains("acacia-of-another-engine"), "{error}");
}

#[test]
fn the_snapshot_shows_the_plans_play_offers_and_the_chosen_one() {
    let project = Project::new(DUEL_AND_SOLO);
    let mut play = project.open();
    play.session.publish_snapshot();
    let offers = |chosen: &str, session: &EditorSession| PlayPlans {
        chosen: chosen.to_owned(),
        options: session.play_plans().unwrap(),
        problem: None,
    };
    assert_eq!(published(&play.session), offers(CLIENT_PLAN, &play.session));

    play.session.choose_play_plan("match", clients(3)).unwrap();

    assert_eq!(published(&play.session), offers("match", &play.session));
    assert_eq!(numbers(&chosen(&play.session)), [0, 3, 0]);
}

#[test]
fn the_snapshot_shows_why_the_plans_cannot_be_read_beside_the_client() {
    let project = Project::new(DUEL_AND_SOLO);
    let mut play = project.open();
    play.session.choose_play_plan("duel", KEPT).unwrap();
    project.write_plans("[[plans.broken.instance]]\nname = \"Not Kebab\"\n");
    let reason = play.session.play_plans().unwrap_err().to_string();
    let client = |chosen| PlayPlanOption {
        name: CLIENT_PLAN.to_owned(),
        source: PlayPlanSource::Editor,
        chosen,
        counts: None,
    };

    assert!(play.session.reread_play_plans());
    play.session.publish_snapshot();
    assert_eq!(
        published(&play.session),
        PlayPlans {
            chosen: "duel".to_owned(),
            options: vec![client(false)],
            problem: Some(reason.clone()),
        },
        "Play starts the chosen plan alone"
    );
    assert!(!play.session.reread_play_plans(), "the reason is published");

    play.session.choose_play_plan(CLIENT_PLAN, KEPT).unwrap();
    assert_eq!(
        published(&play.session),
        PlayPlans {
            chosen: CLIENT_PLAN.to_owned(),
            options: vec![client(true)],
            problem: Some(reason),
        }
    );
}

#[test]
fn the_snapshot_follows_a_manifest_the_choice_or_play_found_changed() {
    let project = Project::new("");
    let mut play = project.open();
    play.session.publish_snapshot();
    assert_eq!(published_names(&play.session), shown("Client", ["Client", "match"]));

    project.write_plans(DUEL_AND_SOLO);
    play.session.choose_play_plan("duel", KEPT).unwrap();
    assert_eq!(
        published_names(&play.session),
        shown("duel", ["Client", "duel", "solo", "match"])
    );

    project.write_plans("");
    play.session.enter_play_mode().unwrap();
    assert_eq!(published_names(&play.session), shown("Client", ["Client", "match"]));
}

#[test]
fn the_snapshot_shows_a_preset_only_while_the_project_enables_its_package() {
    let project = Project::new("");
    let mut play = project.open();
    let follow = |play: &mut Play| {
        assert!(play.session.reread_play_plans(), "the plans on offer changed");
        play.session.publish_snapshot();
        assert!(!play.session.reread_play_plans(), "the change is published");
        published_names(&play.session)
    };
    play.session.publish_snapshot();
    assert_eq!(published_names(&play.session), shown("Client", ["Client", "match"]));

    project.write_manifest(&[], "");
    assert_eq!(follow(&mut play), shown("Client", ["Client"]));

    let namesake = "[[plans.match.instance]]\nname = \"one\"\n";
    project.write_manifest(&[MATCH.package], namesake);
    assert_eq!(follow(&mut play), shown("Client", ["Client", "match"]));
    let plans = published(&play.session).options;
    assert_eq!(plans[1].source, PlayPlanSource::Project);
}

#[test]
fn the_plans_are_read_again_only_once_the_manifests_stamp_moves() {
    use std::time::{Duration, SystemTime};
    let project = Project::new("");
    let read_at = SystemTime::now() - Duration::from_secs(60);
    let write = |plan: &str, modified: SystemTime| {
        project.write_plans(&format!("[[plans.{plan}.instance]]\nname = \"one\"\n"));
        let manifest = std::fs::File::options()
            .write(true)
            .open(acacia_project::manifest::find_project_manifest(std::path::Path::new(&project.root())).unwrap())
            .unwrap();
        manifest.set_modified(modified).unwrap();
    };
    let mut play = project.open();
    write("duel", read_at);
    play.session.publish_snapshot();
    assert_eq!(
        published_names(&play.session),
        shown("Client", ["Client", "match"]),
        "a publish reads no file"
    );
    assert!(play.session.reread_play_plans(), "a changed file is read");
    play.session.publish_snapshot();
    assert_eq!(
        published_names(&play.session),
        shown("Client", ["Client", "duel", "match"])
    );

    // The same length and time: the stamp vouches for the last read.
    write("solo", read_at);
    assert!(!play.session.reread_play_plans(), "an unchanged stamp reads no file");

    write("solo", read_at + Duration::from_secs(30));
    assert!(play.session.reread_play_plans(), "a changed stamp reads the file");
    play.session.publish_snapshot();
    assert_eq!(
        published_names(&play.session),
        shown("Client", ["Client", "solo", "match"])
    );
}

#[test]
fn the_client_plan_starts_one_essential_client_with_a_window_in_the_open_world() {
    let project = Project::new(DUEL_AND_SOLO);
    let mut play = project.open();

    play.session.enter_play_mode().unwrap();

    assert_eq!(play.calls_to("enter"), [entered(0, "")]);
    assert_eq!(play.session.play_instances(), [status("client", Playing, 0)]);
    assert_eq!(play.session.play_snapshot().unwrap().nodes[0].id, authored_node());
    play.end(0, End::Crashed).unwrap_err();
    assert_eq!(play.session.play_session_state(), Failed);
}

#[test]
fn a_chosen_plan_starts_each_game_in_its_world_and_view() {
    let project = Project::new(DUEL_AND_SOLO);
    let mut play = project.open();

    let answer = play.session.choose_play_plan("duel", KEPT).unwrap();
    assert_eq!(answer.message, "Play starts 'duel'.");
    assert_eq!(chosen(&play.session).name, "duel");
    play.calls();
    play.session.enter_play_mode().unwrap();

    assert_eq!(
        play.calls_to("enter"),
        [
            "0 enter instance.name=red instance.view=window",
            "1 enter instance.name=blue instance.view=headless player.color=blue headless",
        ]
    );
    let views: Vec<InstanceView> = play.session.play_instances().iter().map(|game| game.view).collect();
    assert_eq!(views, [InstanceView::Window, InstanceView::Headless]);
    assert_eq!(play.session.play_snapshot().unwrap().nodes[0].id, running_node(1));
    play.session.focus_play_instance(1).unwrap();
    assert_eq!(play.session.play_snapshot().unwrap().nodes[0].id, authored_node());
}

#[test]
fn a_plan_named_for_one_play_leaves_the_choice() {
    let project = Project::new(DUEL_AND_SOLO);
    let mut play = project.open();
    play.session.choose_play_plan("duel", KEPT).unwrap();

    play.session.enter_play_plan(Some("solo")).unwrap();
    assert_eq!(started_names(&play), ["one"]);
    assert_eq!(chosen(&play.session).name, "duel");
    play.session.exit_play_mode().unwrap();

    play.session.enter_play_plan(Some("Client")).unwrap();
    assert_eq!(started_names(&play), ["client"]);
    assert_eq!(chosen(&play.session).name, "duel");
}

#[test]
fn a_plan_nobody_offers_is_refused_with_those_on_offer() {
    let project = Project::new(DUEL_AND_SOLO);
    let mut play = project.open();
    let unknown = "Play has no plan 'duet'; its plans are: Client, duel, solo, match";

    let refusal = play.session.enter_play_plan(Some("duet")).unwrap_err();
    assert_eq!(refusal.to_string(), unknown);
    let refusal = play.session.choose_play_plan("duet", KEPT).unwrap_err();
    assert_eq!(refusal.to_string(), unknown);

    assert!(play.calls().is_empty());
    assert_eq!(play.session.play_session_state(), Stopped);
    assert_eq!(chosen(&play.session).name, CLIENT_PLAN);
}

#[test]
fn a_web_instance_is_refused() {
    assert_eq!(
        refusal(
            "[[plans.refused.instance]]\nname = \"native\"\n\
             [[plans.refused.instance]]\nname = \"page\"\ntarget = \"web\"\n"
        ),
        "Plan 'refused': instance 'page' runs on the web; run it with acacia run --plan refused"
    );
}

#[test]
fn a_reference_to_the_session_is_refused() {
    assert_eq!(
        refusal(
            "[[plans.refused.instance]]\nname = \"player\"\n\
             launch = { \"net.connect\" = \"{player-two:net.address}{session:web.url}\" }\n\
             [[plans.refused.instance]]\nname = \"player-two\"\n"
        ),
        "Plan 'refused': instance 'player' refers to '{session:web.url}', which Play has no value for; \
         run it with acacia run --plan refused"
    );
}

#[test]
fn a_world_given_as_a_launch_value_is_refused() {
    assert_eq!(
        refusal(
            "[[plans.refused.instance]]\nname = \"player\"\n\
             launch = { \"world.startup\" = \"assets/worlds/arena.acacia\" }\n"
        ),
        "Plan 'refused': instance 'player' sets the launch value 'world.startup', which Play does not read; \
         name its world with `world`"
    );
}

#[test]
fn a_world_that_does_not_exist_is_refused() {
    let text = refusal(
        "[[plans.refused.instance]]\nname = \"native\"\n\
         [[plans.refused.instance]]\nname = \"lost\"\nworld = \"assets/worlds/gone.acacia\"\n",
    );

    let start = "Plan 'refused': instance 'lost' cannot start in 'assets/worlds/gone.acacia': ";
    assert!(text.starts_with(start) && text.len() > start.len(), "{text}");
}

#[test]
fn only_a_game_without_a_world_of_its_own_needs_an_open_one() {
    let project = Project::new(
        "[[plans.placed.instance]]\nname = \"one\"\nworld = \"assets/worlds/arena.acacia\"\n\
         [[plans.placed.instance]]\nname = \"two\"\nworld = \"assets/worlds/arena.acacia\"\n",
    );
    let mut play = project.open();
    play.session.close_world_document();

    let refusal = play.session.enter_play_mode().unwrap_err();
    assert_eq!(refusal.to_string(), "No world document is loaded to play.");
    assert!(play.calls().is_empty());

    play.session.enter_play_plan(Some("placed")).unwrap();
    assert_eq!(started_worlds(&mut play), [running_node(1); 2]);
}

/// The nodes the games of "served" start with in a project of `manifest`,
/// whose open world has unsaved changes.
fn served_worlds(manifest: &str) -> Vec<uuid::Uuid> {
    let project = Project::new(manifest);
    let worlds = project.root().join("assets/worlds");
    acacia_node::write_node_file(&worlds.join("main.acacia"), &world(0)).unwrap();
    acacia_node::write_node_file(&worlds.join("hall.acacia"), &world(2)).unwrap();
    let mut play = project.open();
    play.session.enter_play_plan(Some("served")).unwrap();
    started_worlds(&mut play)
}

fn server_world(world: &str) -> String {
    format!("[build]\nserver_startup_world = \"assets/worlds/{world}.acacia\"\n")
}

#[test]
fn a_server_starts_in_the_world_of_its_plan_then_of_the_project_then_in_the_open_one() {
    let arena = server_world("arena");
    let named = SERVED.replace("\"server\"\n", "\"server\"\nworld = \"assets/worlds/hall.acacia\"\n");

    assert_eq!(
        served_worlds(&(arena.clone() + &named)),
        [running_node(2), authored_node()]
    );
    assert_eq!(served_worlds(&(arena + SERVED)), [running_node(1), authored_node()]);
    assert_eq!(served_worlds(SERVED), [authored_node(); 2]);
}

#[test]
fn a_game_whose_world_is_the_open_one_starts_with_its_unsaved_changes() {
    assert_eq!(served_worlds(&(server_world("main") + SERVED)), [authored_node(); 2]);
    for path in ["assets/worlds/main.acacia", "./assets/worlds/main.acacia"] {
        let world = format!("\nworld = \"{path}\"\n");
        let named = SERVED
            .replace("\"server\"\n", &format!("\"server\"{world}"))
            .replace("\"player\"\n", &format!("\"player\"{world}"));
        assert_eq!(served_worlds(&named), [authored_node(); 2], "{path}");
    }
}

#[test]
fn a_world_of_the_projects_servers_that_does_not_exist_is_refused() {
    let project = Project::new(&(server_world("gone") + SERVED));
    let mut play = project.open();

    let text = play.session.enter_play_plan(Some("served")).unwrap_err().to_string();

    let start = "Plan 'served': instance 'host' cannot start in 'assets/worlds/gone.acacia': ";
    assert!(text.starts_with(start), "{text}");
    assert!(play.calls().is_empty());
}

#[test]
fn play_needs_the_builds_of_the_roles_its_plan_starts() {
    use RuntimeRole::{Client, Server};
    let project = Project::new(&format!("{DUEL_AND_SOLO}{SERVED}"));
    let mut play = project.open();
    assert_eq!(play.session.play_roles(None).unwrap(), [Client]);

    for (plan, roles) in [
        ("duel", vec![Client, Client]),
        ("served", vec![Server, Client]),
        ("match", vec![Client, Client]),
    ] {
        assert_eq!(play.session.play_roles(Some(plan)).unwrap(), roles, "{plan}");
        play.session.choose_play_plan(plan, KEPT).unwrap();
        assert_eq!(play.session.play_roles(None).unwrap(), roles, "{plan}");
    }
    assert_eq!(play.session.play_roles(Some("duel")).unwrap(), [Client, Client]);
    let refusal = play.session.play_roles(Some("nowhere")).unwrap_err();
    assert!(refusal.to_string().contains("'nowhere'"), "{refusal}");

    play.session.choose_play_plan("served", KEPT).unwrap();
    project.write_plans("");
    assert_eq!(play.session.play_roles(None).unwrap(), [Client], "the plan is gone");

    project.write_plans("[[plans.served.instance]]\nname = \"page\"\ntarget = \"web\"\n");
    let refusal = play.session.play_roles(None).unwrap_err();
    assert!(matches!(refusal, SessionPlanError::WebInstance { .. }), "{refusal:?}");
    std::fs::write(
        acacia_project::manifest::find_project_manifest(project.root()).unwrap(),
        "[",
    )
    .unwrap();
    let refusal = play.session.play_roles(None).unwrap_err();
    assert!(matches!(refusal, SessionPlanError::Manifest(_)), "{refusal:?}");
}

#[test]
fn a_chosen_plan_that_is_gone_gives_way_to_the_client_and_says_so_once() {
    let project = Project::new(DUEL_AND_SOLO);
    let mut play = project.open();
    play.session.choose_play_plan("duel", KEPT).unwrap();
    project.write_plans("");
    assert_eq!(chosen(&play.session).name, CLIENT_PLAN);

    for _ in 0..2 {
        play.session.set_console_clear_on_play(false);
        play.session.enter_play_mode().unwrap();
        assert_eq!(started_names(&play), ["client"]);
        assert_eq!(said(&play, "Play starts 'Client': the chosen plan 'duel' is gone."), 1);
        play.session.exit_play_mode().unwrap();
    }
    let warning = play.session.snapshot().console_entries;
    let warning = warning.iter().find(|entry| entry.message.contains("is gone")).unwrap();
    assert_eq!(warning.level, ConsoleLevel::Warn);

    project.write_plans(DUEL_AND_SOLO);
    assert_eq!(
        chosen(&project.open().session).name,
        CLIENT_PLAN,
        "the choice is made anew"
    );
}

#[test]
fn a_chosen_preset_whose_package_is_disabled_is_a_plan_that_is_gone() {
    let project = Project::new("");
    let mut play = project.open();
    play.session.choose_play_plan("match", KEPT).unwrap();
    project.write_manifest(&[], "");
    assert_eq!(chosen(&play.session).name, CLIENT_PLAN);
    play.session.set_console_clear_on_play(false);

    for _ in 0..2 {
        play.session.enter_play_mode().unwrap();
        assert_eq!(started_names(&play), ["client"]);
        assert_eq!(said(&play, "Play starts 'Client': the chosen plan 'match' is gone."), 1);
        play.session.exit_play_mode().unwrap();
    }
}

#[test]
fn a_chosen_plan_that_is_gone_is_told_of_after_the_console_was_cleared() {
    let project = Project::new(DUEL_AND_SOLO);
    let mut play = project.open();
    play.session.choose_play_plan("duel", KEPT).unwrap();
    project.write_plans("");
    play.session.set_console_clear_on_play(true);

    play.session.enter_play_mode().unwrap();

    assert_eq!(said(&play, "the chosen plan 'duel' is gone"), 1);
}

#[test]
fn a_preset_starts_the_numbers_the_user_set_of_it() {
    let project = Project::new("");
    let mut play = project.open();
    play.session.choose_play_plan("match", KEPT).unwrap();
    assert_eq!(numbers(&chosen(&play.session)), [0, 2, 0]);

    play.session.enter_play_mode().unwrap();
    assert_eq!(
        play.calls_to("enter"),
        [
            "0 enter instance.name=client-1 instance.view=window player.project=arena-game",
            "1 enter instance.name=client-2 instance.view=window player.project=arena-game",
        ]
    );
    play.session.exit_play_mode().unwrap();

    play.session.choose_play_plan("match", clients(3)).unwrap();
    play.session.choose_play_plan(CLIENT_PLAN, KEPT).unwrap();
    play.session.choose_play_plan("match", KEPT).unwrap();
    assert_eq!(
        numbers(&chosen(&play.session)),
        [0, 3, 0],
        "a number stays until it is set"
    );
    play.session.enter_play_mode().unwrap();
    assert_eq!(started_names(&play), ["client-1", "client-2", "client-3"]);
}

#[test]
fn a_number_above_its_limit_is_refused_and_changes_nothing() {
    let project = Project::new("");
    let mut play = project.open();
    let [server, client, bot] = [
        PresetCounts {
            servers: Some(2),
            ..KEPT
        },
        clients(4),
        PresetCounts { bots: Some(5), ..KEPT },
    ];
    for (counts, text) in [
        (server, "Plan 'match' starts at most 1 servers, not 2."),
        (client, "Plan 'match' starts at most 3 clients, not 4."),
        (bot, "Plan 'match' starts at most 4 bots, not 5."),
    ] {
        let refusal = play.session.choose_play_plan("match", counts).unwrap_err();
        assert_eq!(refusal.to_string(), text);
    }
    assert_eq!(chosen(&play.session).name, CLIENT_PLAN);

    let most = PresetCounts {
        servers: Some(1),
        clients: Some(3),
        bots: Some(4),
    };
    play.session.choose_play_plan("match", most).unwrap();
    assert_eq!(numbers(&chosen(&play.session)), [1, 3, 4]);
}

#[test]
fn only_a_preset_takes_numbers() {
    let project = Project::new(DUEL_AND_SOLO);
    let mut play = project.open();

    for plan in ["Client", "duel"] {
        let refusal = play.session.choose_play_plan(plan, clients(1)).unwrap_err();
        assert_eq!(
            refusal.to_string(),
            format!("Plan '{plan}' is no preset, so it takes no number of servers, clients or bots.")
        );
    }
    assert_eq!(chosen(&play.session).name, CLIENT_PLAN);
}

#[test]
fn a_preset_that_makes_no_sound_plan_starts_nothing() {
    let project = Project::new("");
    let mut play = project.open();
    let mut refused = |counts| {
        play.session.choose_play_plan("match", counts).unwrap();
        let refusal = play.session.enter_play_mode().unwrap_err().to_string();
        assert!(play.calls().is_empty());
        assert_eq!(play.session.play_session_state(), Stopped);
        refusal
    };

    assert_eq!(
        refused(clients(0)),
        "Plan 'match' cannot be made: a match needs a client"
    );
    let bots = PresetCounts {
        bots: Some(1),
        ..clients(1)
    };
    let unresolved = refused(bots);
    assert!(
        unresolved.starts_with("Plan 'match': the launch value 'net.connect' of instance 'bot' refers to 'server'"),
        "{unresolved}"
    );
}

#[test]
fn the_choice_is_kept_for_the_user_and_the_project() {
    let project = Project::new(DUEL_AND_SOLO);
    let manifest = || std::fs::read_to_string(acacia_project::manifest::find_project_manifest(std::path::Path::new(&project.root())).unwrap()).unwrap();
    let before = manifest();
    let mut play = project.open();
    play.session.choose_play_plan("match", clients(3)).unwrap();

    let reopened = project.open();
    assert_eq!(chosen(&reopened.session).name, "match");
    assert_eq!(numbers(&chosen(&reopened.session)), [0, 3, 0]);
    let other = project.open_at(&project.temp.path().join("another-game"));
    assert_eq!(chosen(&other.session).name, CLIENT_PLAN);
    assert_eq!(manifest(), before, "the project holds nothing of the choice");
    assert!(project.choice_file().is_file());
}

#[test]
fn a_stored_number_above_the_limit_counts_as_the_limit() {
    let project = Project::new("");
    project.open().session.choose_play_plan("match", clients(3)).unwrap();
    let stored = std::fs::read_to_string(project.choice_file()).unwrap();
    assert!(stored.contains("clients = 3"), "{stored}");
    std::fs::write(project.choice_file(), stored.replace("clients = 3", "clients = 30")).unwrap();

    assert_eq!(numbers(&chosen(&project.open().session)), [0, 3, 0]);
}

#[test]
fn a_stored_choice_that_cannot_be_read_is_rejected_in_the_console() {
    let project = Project::new(DUEL_AND_SOLO);
    project.open().session.choose_play_plan("duel", KEPT).unwrap();
    let stored = std::fs::read_to_string(project.choice_file()).unwrap();
    assert_eq!(said(&project.open(), "choice of a Play plan"), 0);

    let newer = stored.replace("schema = 0", "schema = 7");
    for (text, reason) in [
        (newer.as_str(), "unsupported version 7; expected 0"),
        ("plan = 1", "invalid type"),
    ] {
        std::fs::write(project.choice_file(), text).unwrap();
        let play = project.open();
        assert_eq!(said(&play, "Rejected the saved choice of a Play plan: "), 1);
        assert_eq!(said(&play, reason), 1, "{reason}");
        assert_eq!(chosen(&play.session).name, CLIENT_PLAN);
    }
}

#[test]
fn a_choice_that_cannot_be_stored_still_holds_for_the_session() {
    let project = Project::new(DUEL_AND_SOLO);
    let mut play = project.open();
    std::fs::create_dir_all(project.choice_file()).unwrap();

    play.session.choose_play_plan("duel", KEPT).unwrap();

    assert_eq!(said(&play, "Could not save the choice of a Play plan: "), 1);
    assert_eq!(chosen(&play.session).name, "duel");
}

#[test]
fn a_session_that_opens_another_project_takes_up_its_choice() {
    let project = Project::new(DUEL_AND_SOLO);
    let other = project.temp.path().join("another-game");
    let (mut session, _) = EditorSession::create_project(&other, None).unwrap();
    session.set_user_paths(Some(project.paths()));

    session.replace_project(project.root()).unwrap();
    assert_eq!(chosen(&session).name, CLIENT_PLAN);
    session.choose_play_plan("duel", KEPT).unwrap();

    session.publish_snapshot();
    assert_eq!(
        published_names(&session),
        shown("duel", ["Client", "duel", "solo", "match"])
    );

    session.replace_project(&other).unwrap();
    assert_eq!(chosen(&session).name, CLIENT_PLAN);
    session.publish_snapshot();
    assert_eq!(published_names(&session), shown("Client", ["Client"]));
    session.replace_project(project.root()).unwrap();
    assert_eq!(chosen(&session).name, "duel");
}
