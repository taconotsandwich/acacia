//! A plan with a dedicated server and a client, each in a real child: the
//! program, the scripts and the world of its role.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use acacia_asset::RuntimeRole;
use acacia_editor::project::{
    BuildCancelHandle, BuildScriptsParams, prepare_build_scripts_params, run_build_scripts_blocking,
};
use acacia_editor::session::EditorSession;
use acacia_editor::state::{EditorState, Node};
use acacia_editor_play::{PlayChild, PlaySessionState};

const ROLES: [RuntimeRole; 2] = [RuntimeRole::Server, RuntimeRole::Client];
const SERVER_WORLD: &str = "assets/worlds/server.acacia";

/// The client joins at the door the server opens. The server starts in the
/// world the project builds servers with, the client in the open document.
const MANIFEST: &str = r#"
[project]
name = "server-plan-test"
[engine]
version = "0.1.0"
[engine.packages]
enabled = ["acacia-script-rs", "acacia-script-cs", "acacia-input"]
[native_plugins]
program_probe = { path = "program_probe", importers = false }
[build]
server_startup_world = "assets/worlds/server.acacia"
[[plans.hosted.instance]]
name = "host"
role = "server"
[[plans.hosted.instance]]
name = "player"
launch = { "game.join" = "{host:game.door}" }
"#;

/// Each program opens or joins the game with what its role compiles.
const MANAGED_PROBE: &str = r#"
using Acacia.Engine;
public sealed partial class DoorProbe : AcaciaScript3D, IStart {
    public void Start() {
#if ACACIA_SERVER
        LaunchValues.Publish("game.door", "7777");
#else
        LaunchValues.Publish("game.joined", LaunchValues.TryGet("game.join", out string door) ? door : "none");
#endif
        LaunchValues.Publish("csharp.process", System.Environment.ProcessId.ToString());
    }
}
"#;

/// A tool of the editor that reads the input package, which no server has.
const INPUT_TOOL: &str = r#"
#if ACACIA_EDITOR
using Acacia.Engine;
using Acacia.Engine.Input;
public sealed partial class InputFrameTool : AcaciaScript3D, IUpdate {
    public ulong Frame { get; private set; }
    public void Update() { Frame = Input.FrameNumber; }
}
#endif
"#;

/// A Rust script that says which role its program was built for, and in which
/// `build` of the project.
fn program_probe(build: &str) -> String {
    format!(
        r#"
use acacia::script::{{script, ScriptCtx, Start}};
#[script]
#[derive(Clone, Default)]
pub struct ProgramProbe;
impl Start for ProgramProbe {{
    fn start(&mut self, cx: &mut ScriptCtx) {{
        let role = if option_env!("ACACIA_SERVER").is_some() {{ "server" }} else {{ "client" }};
        let mut values = cx.resource_mut::<acacia::app::LaunchValues>().unwrap();
        values.publish("rust.program", format!("{{role}} {build}")).unwrap();
    }}
}}
"#
    )
}

/// A world of the node `name`, with both probes, over one node of each role.
fn world(name: &str) -> acacia_node::NodeFile {
    acacia_node::parse_node_file(&format!(
        r#"
[node_file]
id = "55000000-0000-0000-0000-000000000000"
name = "server-plan"
format_version = {node_format}
[[node]]
id = "55000000-0000-0000-0000-000000000001"
name = "{name}"
dimension = "3d"
[node.scripts.DoorProbe]
[node.scripts."program_probe::ProgramProbe"]
[[node]]
id = "55000000-0000-0000-0000-000000000002"
name = "{name}Camera"
parent = "55000000-0000-0000-0000-000000000001"
dimension = "3d"
[node.components.NodeRole]
role = "client"
[[node]]
id = "55000000-0000-0000-0000-000000000003"
name = "{name}Rules"
parent = "55000000-0000-0000-0000-000000000001"
dimension = "3d"
[node.components.NodeRole]
role = "server"
"#,
        node_format = acacia_node::NODE_FILE_FORMAT
    ))
    .unwrap()
}

fn write_project(root: &Path) {
    acacia_project::cargo_workspace::write_default(root, &["program_probe"]).unwrap();
    super::write_script_crate(root, "program_probe", &program_probe("first"));
    std::fs::write(root.join("acacia.toml"), MANIFEST).unwrap();
    let scripts = root.join("assets/scripts/csharp");
    std::fs::create_dir_all(&scripts).unwrap();
    std::fs::write(scripts.join("DoorProbe.cs"), MANAGED_PROBE).unwrap();
    std::fs::write(scripts.join("InputFrameTool.cs"), INPUT_TOOL).unwrap();
    std::fs::create_dir_all(root.join("assets/worlds")).unwrap();
    acacia_node::write_node_file(&root.join(SERVER_WORLD), &world("Host")).unwrap();
    super::write_import_manifest(root);
    for role in ROLES {
        super::share_target(root, role);
    }
}

/// Compile the C# scripts for `role`, and say whether the input tool is
/// among them.
fn build_managed_scripts(root: &Path, role: RuntimeRole) -> bool {
    let params = BuildScriptsParams {
        role,
        ..prepare_build_scripts_params(root.to_str().unwrap()).unwrap()
    };
    let built = run_build_scripts_blocking(&params, &BuildCancelHandle::new(), |_| {}).unwrap();
    let assembly = std::fs::read(built.script_assembly_path.unwrap()).unwrap();
    let has = |name: &str| assembly.windows(name.len()).any(|window| window == name.as_bytes());
    assert!(has("DoorProbe"), "{role:?}");
    has("InputFrameTool")
}

/// The project open in the editor, with the client's world as its document.
fn open(root: &Path) -> EditorSession {
    let world = world("Player");
    let mut state = EditorState::default();
    state.set_project("Server Plan", root.to_str().unwrap(), "Ready");
    state.set_world_document("assets/worlds/client.acacia", &world.header);
    state.set_nodes(world.nodes.into_iter().map(Node::from_node_data).collect());
    let mut session = EditorSession::from_state(state);
    session.install_play_backend(PlayChild::new()).unwrap();
    session
}

/// What the game `index` published, with its process apart.
fn published(session: &EditorSession, index: usize) -> (BTreeMap<String, String>, String) {
    let mut values: BTreeMap<_, _> = session
        .play_published_values(index)
        .iter()
        .map(|published| (published.key.clone(), published.value.clone()))
        .collect();
    let process = values.remove("csharp.process");
    let process = process.unwrap_or_else(|| panic!("game {index} runs its C# script: {values:?}"));
    (values, process)
}

fn is_running(process: &str) -> bool {
    Command::new("kill")
        .args(["-0", process])
        .stderr(Stdio::null())
        .status()
        .unwrap()
        .success()
}

/// Play the plan until both games ran their scripts, and find each with the
/// code of its role from `build`. Returns the processes they run in.
fn play_both_roles(session: &mut EditorSession, build: &str) -> [String; 2] {
    for _ in 0..3 {
        session.step_play_mode(1).unwrap();
    }
    let (host, host_process) = published(session, 0);
    let (player, player_process) = published(session, 1);
    let values = |entries: [(&str, String); 2]| BTreeMap::from(entries.map(|(key, value)| (key.to_owned(), value)));
    assert_eq!(
        host,
        values([
            ("game.door", "7777".to_owned()),
            ("rust.program", format!("server {build}")),
        ])
    );
    assert_eq!(
        player,
        values([
            ("game.joined", "7777".to_owned()),
            ("rust.program", format!("client {build}")),
        ])
    );
    let processes = [host_process, player_process];
    assert_ne!(processes[0], processes[1]);
    assert!(processes.iter().all(|process| is_running(process)), "{processes:?}");
    processes
}

/// The names of the nodes in the world the game `index` runs, sorted.
fn nodes_of_game(session: &mut EditorSession, index: usize) -> Vec<String> {
    session.focus_play_instance(index).unwrap();
    let nodes = session.play_snapshot().unwrap().nodes;
    let mut names: Vec<_> = nodes.iter().map(|node| node.name.to_string()).collect();
    names.sort();
    names
}

#[test]
#[ignore = "builds the Play images of both roles twice and managed scripts, and boots CoreCLR in two children"]
fn a_plan_plays_a_server_beside_its_client() {
    super::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let root: PathBuf = temp.path().canonicalize().unwrap();
    write_project(&root);
    assert_eq!(ROLES.map(|role| build_managed_scripts(&root, role)), [false, true]);
    for role in ROLES {
        super::build(&root, role);
    }
    let mut session = open(&root);

    session.enter_play_plan(Some("hosted")).unwrap();
    let first = play_both_roles(&mut session, "first");
    let held = [["Host", "HostRules"], ["Player", "PlayerCamera"]];
    assert_eq!([0, 1].map(|index| nodes_of_game(&mut session, index)), held);

    std::fs::write(root.join("program_probe/src/lib.rs"), program_probe("second")).unwrap();
    for role in ROLES {
        super::build(&root, role);
    }
    let reload = session.reload_active_play_scripts().unwrap();
    assert!(reload.message.contains("Restarted"), "{}", reload.message);
    let second = play_both_roles(&mut session, "second");
    assert!(!first.iter().any(|process| is_running(process)), "{first:?}");
    assert_eq!([0, 1].map(|index| nodes_of_game(&mut session, index)), held);

    session.exit_play_mode().unwrap();
    assert_eq!(session.play_session_state(), PlaySessionState::Stopped);
    assert!(!second.iter().any(|process| is_running(process)), "{second:?}");
}
