//! The first acceptance milestone as a project runs it. A script build declares the engine's
//! sprite task, the machine is authored on that declaration, a 2D node binds the machine and an
//! `Animator2D`, and the compiled child runs the saved world while the Behavior and Animation
//! Inspectors answer through the routes their windows use.
//!
//! A behavior graph has no preview of its own: its brain needs the managed runtime, so what
//! interrupts a playback and reads its result here is Play. The clip's own preview runs a real
//! `Animator2D` and is asserted as it is, on its frames.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use acacia_animation3d_editor::session::SpritePreviewing;
use acacia_behavior::authoring::BehaviorGraphDescriptorKeys as Keys;
use acacia_core::AssetId;
use acacia_editor::host::EditorHost;
use acacia_editor::play::ipc_backend::IpcPlayBackend;
use acacia_editor::presentation::asset_structure::AssetStructurePanel;
use acacia_editor::presentation::inspector::{InspectorPanel, InspectorRow};
use acacia_editor::presentation::options::filter_assets_by_kind;
use acacia_editor::session::{EditorSession, InspectorFieldEdit};
use acacia_editor::state::{NewNodeParent, NodeDimension};
use acacia_editor_protocol::{EditorHostRequest, EditorHostValue};
use acacia_graph::{GraphDocument, GraphElementId, GraphSourceDocument, NodeId};
use acacia_graph_editor::{AnimationInspection, AnimationRow, BehaviorInspection, EntrySelection};
use serde_json::{Value, json};

use super::super::behavior_graphs::{errors, field, imported, set_text};
use super::super::graph_schemas::{GRAPH_EDITOR, project_session};
use super::{
    Machine, add_clip_key_edit, author_clip, author_machine, import_sprites, pick_asset,
    preview_clip,
};
use acacia_editor_host::editor_services::EditorServices;
use acacia_editor_host::editor_services::fixture::install_linked_editors;
use acacia_graph_editor::graph_projection::{GraphProjector, GraphPropertyProjection};

const PACKAGES: [&str; 4] = [
    "acacia-graph",
    "acacia-behavior",
    "acacia-animation2d",
    "acacia-script-cs",
];
const BRAIN_NAME: &str = "HeroBrain";
const WORLD_PATH: &str = "assets/worlds/hero.acacia";
const DEPENDENCIES: &str = "Acacia.Editor.Assets.EditorAssets.GetDependencies";
const ASSET_TYPE: &str = "graph.asset_type";
/// A child can take this long to load what its world names.
const CHILD_TIMEOUT: Duration = Duration::from_secs(120);
/// The brain runs its graph only on the stride picked in the Inspector, so a brain that runs shows
/// the pick reached the child as the value its sparse enum declares.
const BRAIN: &str = r#"using Acacia.Engine;
using Acacia.Engine.Behavior;
using Acacia.Engine.Gameplay;

public enum Gait
{
    Walk = 3,
    Sprint = 40,
    Back = -7,
}

public sealed partial class HeroBrain : AgentBrain, IAwake
{
    public AssetRef<BehaviorGraphAsset> Behavior;
    public Gait Stride = Gait.Sprint;

    public void Awake()
    {
        if (Stride == Gait.Back)
            Graph = Behavior;
        else
            Debug.LogError($"HeroBrain came up with stride {Stride}");
    }

    [Condition]
    public bool AttackPressed() => false;

    [Condition]
    public bool Hit() => false;
}
"#;

fn play_child() -> PathBuf {
    let child = std::env::var_os("ACACIA_PLAY_CHILD_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/acacia-dev/play-child-fixture/debug/acacia-play-child")
        });
    assert!(
        child.is_file(),
        "stage the compiled play child at {child:?}"
    );
    child
}

/// Answer a route as a window's editor context does, by dispatching it.
fn routed(route: &str, arguments: Value, session: &mut EditorSession) -> Result<Value, String> {
    let Value::Object(fields) = arguments else {
        panic!("route arguments are an object");
    };
    let request = fields
        .into_iter()
        .fold(EditorHostRequest::new(route), |request, (name, value)| {
            request.with_argument(name, EditorHostValue::from_json(value))
        });
    let response = EditorHost::new().dispatch(session, request);
    if let Some(error) = response.error {
        return Err(error.message);
    }
    serde_json::to_value(response.value.unwrap_or(EditorHostValue::Null))
        .map_err(|error| error.to_string())
}

/// The project opened as the editor opens it, with its component manifest.
fn editor_on(project: &Path) -> Rc<EditorServices> {
    acacia_editor_host::managed_editor::fixture::install_harness_overrides();
    let (_, session) = acacia_editor_host::project_init::open_project(project).unwrap();
    acacia_editor_host::editor_services::fixture::services_for_session(session)
}

fn short(asset: &str) -> String {
    asset.chars().take(8).collect()
}

fn console(session: &EditorSession) -> Vec<String> {
    session
        .snapshot()
        .console_entries
        .iter()
        .map(|entry| entry.message.clone())
        .collect()
}

fn property_row(session: &EditorSession, node: NodeId, property: &str) -> GraphPropertyProjection {
    let snapshot = session.graph_snapshot().unwrap();
    let selected = [GraphElementId::Node(node)].into_iter().collect();
    GraphProjector::new(snapshot.schema.as_deref())
        .project(&snapshot.region_document(), &selected)
        .unwrap()
        .properties
        .into_iter()
        .find(|row| row.owner == node.uuid() && row.property == field(property))
        .unwrap_or_else(|| panic!("a row for {property}"))
}

fn raised_on(session: &EditorSession, code: &str) -> Vec<Option<GraphElementId>> {
    session
        .graph_snapshot()
        .unwrap()
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code == code)
        .map(|diagnostic| diagnostic.element)
        .collect()
}

fn saved(path: &Path) -> GraphDocument {
    GraphSourceDocument::parse(&std::fs::read(path).unwrap())
        .unwrap()
        .into_graph()
}

fn world_text(session: &EditorSession) -> String {
    acacia_node::to_toml_string(&session.to_node_file().unwrap()).unwrap()
}

/// A 2D node holding an `Animator2D` with no clip of its own, so anything it plays comes from the
/// task, and the brain running `graph`. Each edit is one step of the history.
fn bind_hero(session: &mut EditorSession, graph: &str) -> String {
    let created = session.new_world_with_root(Some(WORLD_PATH.to_string()), NodeDimension::D2);
    assert!(created.is_success(), "{}", created.message);
    let (created, hero) = session.create_node_with_options(
        Some("Hero"),
        NewNodeParent::TopLevel,
        None,
        NodeDimension::D2,
    );
    assert!(created.is_success(), "{}", created.message);
    let hero = hero.unwrap();
    let attached = session.attach_component_to_node(&hero, "Animator2D");
    assert!(attached.is_success(), "{}", attached.message);
    let attached = session.attach_script_to_node(&hero, BRAIN_NAME);
    assert!(attached.is_success(), "{}", attached.message);
    let bound = session.set_node_script_field(&hero, BRAIN_NAME, "Behavior", graph);
    assert!(bound.is_success(), "{}", bound.message);
    let saved = session.save_world();
    assert!(saved.is_success(), "{}", saved.message);
    hero
}

/// The row the Inspector shows for a field of the brain on the selected node.
fn brain_row(session: &EditorSession, field: &str) -> InspectorRow {
    let snapshot = session.snapshot();
    InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot))
        .rows
        .into_iter()
        .find(|row| row.script && row.field_key == field)
        .unwrap_or_else(|| panic!("the Inspector shows {field}"))
}

fn brain_holds(session: &EditorSession, field: &str) -> Option<acacia_binary::Value> {
    let world = session.to_node_file().unwrap();
    let fields = world
        .nodes
        .iter()
        .find_map(|node| node.scripts.get(BRAIN_NAME))?;
    fields.as_table()?.get(field).cloned()
}

/// Attaching the brain seeded its enum fields with values while their rows speak in names, and a
/// pick in the Inspector stores the value of the member it names. Saves the world.
fn pick_stride(session: &mut EditorSession, hero: &str) {
    let selected = session.select_node(hero);
    assert!(selected.is_success(), "{}", selected.message);
    for field in ["_clock", "_pausePolicy"] {
        let held = brain_holds(session, field);
        assert!(
            matches!(held, Some(acacia_binary::Value::Integer(_))),
            "{field} holds {held:?}"
        );
    }
    let row = brain_row(session, "Stride");
    assert_eq!(row.value, "Sprint");
    assert_eq!(row.selected_index, 1);
    assert_eq!(
        brain_holds(session, "Stride"),
        Some(acacia_binary::Value::Integer(40))
    );
    let picked = session.edit_inspector_field(&row.stamp, InspectorFieldEdit::Value("Back"));
    assert!(picked.is_success(), "{}", picked.message);
    let row = brain_row(session, "Stride");
    assert_eq!(row.value, "Back");
    assert_eq!(row.selected_index, 2);
    assert_eq!(
        brain_holds(session, "Stride"),
        Some(acacia_binary::Value::Integer(-7))
    );
    let saved = session.save_world();
    assert!(saved.is_success(), "{}", saved.message);
}

/// Both inspector models, read the way their windows read them.
#[derive(Default)]
struct Inspectors {
    behavior: BehaviorInspection,
    animation: AnimationInspection,
}

impl Inspectors {
    fn refresh(&mut self, services: &Rc<EditorServices>) {
        let routes = |route: &str, arguments: Value| {
            routed(route, arguments, &mut services.session().borrow_mut())
        };
        self.behavior.refresh(&routes).unwrap();
        self.animation.refresh(&routes).unwrap();
    }

    /// Move a condition on, as its row in the Behavior Inspector does.
    fn toggle(&mut self, services: &Rc<EditorServices>, condition: &str) {
        let index = self
            .behavior
            .conditions()
            .iter()
            .position(|offered| offered.name == condition)
            .unwrap_or_else(|| panic!("the panel offers {condition}: {:#?}", self.lines()));
        let routes = |route: &str, arguments: Value| {
            routed(route, arguments, &mut services.session().borrow_mut())
        };
        self.behavior.toggle_condition(index, &routes).unwrap();
    }

    fn lines(&self) -> Vec<String> {
        let behavior = self.behavior.rows().iter().chain(self.behavior.history());
        let animation = self.animation.playback().iter();
        let animation = animation.chain(self.animation.history());
        behavior
            .map(|row| row.text.clone())
            .chain(animation.map(|row| row.text.clone()))
            .collect()
    }

    fn in_state(&self, state: &str) -> bool {
        self.behavior
            .rows()
            .iter()
            .any(|row| row.text.contains(state))
    }

    fn playing(&self, clip: &str) -> Option<&AnimationRow> {
        self.animation
            .playback()
            .iter()
            .find(|row| row.text.contains(&short(clip)))
    }

    fn history_with(&self, text: &str) -> Option<String> {
        self.behavior
            .history()
            .iter()
            .map(|row| &row.text)
            .chain(self.animation.history().iter().map(|row| &row.text))
            .find(|line| line.contains(text))
            .cloned()
    }
}

/// A paused child runs a frame when told to, and loads what its world names as frames run.
fn step_until(
    services: &Rc<EditorServices>,
    seen: &mut Inspectors,
    waiting_for: &str,
    done: impl Fn(&Inspectors) -> bool,
) {
    let deadline = Instant::now() + CHILD_TIMEOUT;
    loop {
        seen.refresh(services);
        if done(seen) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "no {waiting_for}: {} {:#?} {:?}",
            seen.animation.status(),
            seen.lines(),
            console(&services.session().borrow())
        );
        services.session().borrow_mut().step_play_mode(1).unwrap();
    }
}

fn enter_paused(services: &Rc<EditorServices>) {
    let mut session = services.session().borrow_mut();
    session
        .install_play_backend(
            IpcPlayBackend::spawn_with_timeout(&play_child(), CHILD_TIMEOUT).unwrap(),
        )
        .unwrap();
    session.enter_play_mode().unwrap();
    session.pause_play_mode().unwrap();
}

/// The handle and owner a playback row names.
fn identity_of(text: &str) -> (u64, u64) {
    let (_, rest) = text.split_once("handle ").unwrap();
    let (handle, rest) = rest.split_once(", owner ").unwrap();
    let (owner, _) = rest.split_once(", ").unwrap();
    (handle.parse().unwrap(), owner.parse().unwrap())
}

/// The time a playback row of `clip` has reached.
fn time_of(text: &str, clip: &str) -> f32 {
    let (_, rest) = text.split_once(&format!("{}: ", short(clip))).unwrap();
    rest.split_once('s').unwrap().0.parse().unwrap()
}

/// Force the machine into its attack and wait for the task to play `clip`.
fn attack(services: &Rc<EditorServices>, seen: &mut Inspectors, clip: &str) -> AnimationRow {
    step_until(services, seen, "brain", |seen| {
        !seen.behavior.conditions().is_empty() && seen.in_state("Gameplay: Idle")
    });
    // An `Idle` state holds no task and the animator no clip, so nothing plays yet.
    assert!(seen.playing(clip).is_none(), "{:#?}", seen.lines());
    seen.toggle(services, "AttackPressed");
    step_until(services, seen, "playback of the clip", |seen| {
        seen.in_state("Gameplay: Attacking") && seen.playing(clip).is_some()
    });
    seen.playing(clip).unwrap().clone()
}

#[test]
#[ignore = "builds C# scripts and runs them in the compiled play child"]
fn an_authored_machine_plays_a_sprite_clip_in_the_child_and_is_kept_across_a_reopen() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("hero");
    drop(project_session(&project, &PACKAGES));
    acacia_gpu_test_support::play_project_on_linked_gpu(&project);
    let scripts = project.join("assets/scripts/csharp");
    std::fs::create_dir_all(&scripts).unwrap();
    std::fs::write(scripts.join("HeroBrain.cs"), BRAIN).unwrap();

    let editor = editor_on(&project);
    {
        let built = editor.session().borrow_mut().build_scripts();
        assert!(built.is_success(), "{}", built.message);
    }
    // The palette holds the task the build wove, with no manifest written out by hand.
    install_linked_editors(&editor, &project, &[GRAPH_EDITOR]);

    // The clip, its preview, and the machine playing it. The task's row offers the clip and no
    // other asset, flags an asset of another type where it stands, and the clip then knows the
    // graph depends on it.
    let (clip, graph, machine) = {
        let mut session = editor.session().borrow_mut();
        let sprites = import_sprites(&mut session, &project);
        let clip = author_clip(&mut session, &sprites);
        preview_clip(&mut session, &sprites);
        let machine = author_machine(&mut session);
        let row = property_row(&session, machine.play, "Clip");
        assert_eq!(row.control_kind, "asset");
        let offered: Vec<_> = filter_assets_by_kind(&session.snapshot().assets, &row.asset_kind)
            .into_iter()
            .map(|asset| asset.id.clone())
            .collect();
        assert_eq!(offered, std::slice::from_ref(&clip));
        pick_asset(
            &mut session,
            machine.play,
            "Clip",
            sprites[0].parse::<AssetId>().unwrap(),
        );
        assert_eq!(
            raised_on(&session, ASSET_TYPE),
            [Some(GraphElementId::Node(machine.play))]
        );
        pick_asset(
            &mut session,
            machine.play,
            "Clip",
            clip.parse::<AssetId>().unwrap(),
        );
        assert!(raised_on(&session, ASSET_TYPE).is_empty());
        assert_eq!(errors(&session), Vec::<String>::new());
        imported(&session);
        let graph = session.graph_snapshot().unwrap().asset_id.to_string();
        let depends = routed(DEPENDENCIES, json!({ "id": clip }), &mut session).unwrap();
        assert!(
            depends["referencedBy"]
                .as_array()
                .unwrap()
                .iter()
                .any(|asset| asset.as_str() == Some(graph.as_str())),
            "{depends}"
        );
        (clip, graph, machine)
    };

    // Bind them on a node and save the world. Undo and redo walk the binding, and the Inspector
    // picks the stride the brain needs before it runs its graph.
    let bound_world = {
        let mut session = editor.session().borrow_mut();
        let hero = bind_hero(&mut session, &graph);
        let bound = world_text(&session);
        assert!(bound.contains(&graph), "{bound}");
        assert!(session.undo().is_success());
        assert!(
            !world_text(&session).contains(&graph),
            "the binding is taken back"
        );
        assert!(session.redo().is_success());
        assert_eq!(world_text(&session), bound);
        pick_stride(&mut session, &hero);
        world_text(&session)
    };
    assert!(bound_world.contains(&graph), "{bound_world}");

    enter_paused(&editor);
    let mut seen = Inspectors::default();
    let playing = attack(&editor, &mut seen, &clip);

    // The inspectors answer for the running task: the state, the task's execution, and a playback
    // of the clip under the handle and owner the task holds.
    assert!(playing.text.contains("Playing"), "{}", playing.text);
    assert!(playing.text.contains("Active"), "{}", playing.text);
    let (handle, owner) = identity_of(&playing.text);
    assert!(handle > 0 && owner > 0, "{}", playing.text);
    assert!(
        seen.history_with(&format!(
            "started handle {handle}, owner {owner}, {}",
            short(&clip)
        ))
        .is_some(),
        "{:#?}",
        seen.lines()
    );
    assert!(seen.in_state(" running"), "{:#?}", seen.lines());
    assert!(
        seen.history_with("transition Gameplay: Idle -> Attacking")
            .is_some(),
        "{:#?}",
        seen.lines()
    );
    assert!(
        seen.animation.status().starts_with("Playing"),
        "{}",
        seen.animation.status()
    );
    // It is really running, and its row leads to what was authored.
    let reached = time_of(&playing.text, &clip);
    step_until(&editor, &mut seen, "time passing", |seen| {
        seen.playing(&clip)
            .is_some_and(|row| time_of(&row.text, &clip) > reached)
    });
    let routes = |route: &str, arguments: Value| {
        routed(route, arguments, &mut editor.session().borrow_mut())
    };
    assert_eq!(
        seen.animation.select(&playing, &routes),
        Ok(EntrySelection::Shown)
    );
    assert_eq!(editor.session().borrow().snapshot().selected_asset_id, clip);

    // Interrupt it through the authored transition. The machine leaves the state, the task says
    // why it left, and the playback's history holds how it ended.
    seen.toggle(&editor, "AttackPressed");
    seen.toggle(&editor, "Hit");
    step_until(&editor, &mut seen, "interruption", |seen| {
        seen.in_state("Gameplay: Idle")
            && seen
                .history_with(&format!("ended handle {handle}"))
                .is_some()
    });
    assert!(
        seen.history_with("transition Gameplay: Attacking -> Idle")
            .is_some(),
        "{:#?}",
        seen.lines()
    );
    let left = seen
        .history_with("task_exited AttackTree")
        .unwrap_or_else(|| panic!("{:#?}", seen.lines()));
    assert!(left.contains("Preempted"), "{left}");
    assert!(!seen.in_state(" running"), "{:#?}", seen.lines());
    let ended = seen
        .history_with(&format!("ended handle {handle}"))
        .unwrap();
    assert!(ended.contains("Cancelled"), "{ended}");
    step_until(&editor, &mut seen, "the row to leave", |seen| {
        seen.playing(&clip).is_none()
    });

    // Ending Play leaves what it read stale, and the authored world as it was.
    editor.session().borrow_mut().exit_play_mode().unwrap();
    assert_eq!(
        seen.animation.select(&playing, &routes),
        Ok(EntrySelection::OldSession)
    );
    assert_eq!(world_text(&editor.session().borrow()), bound_world);

    // Undo and redo walk one history back through the clip and the graph, on what is edited and
    // on what is saved. The binding walked its own earlier.
    let (document, final_clip) = undo_and_redo(&editor, &project, &clip, &graph, &machine);

    let reimported = editor.session().borrow_mut().reimport_asset(&clip);
    assert!(reimported.is_success(), "{}", reimported.message);
    editor.shutdown_with_host();

    // A new editor finds them as they were left, and what it saved still runs.
    let editor = editor_on(&project);
    install_linked_editors(&editor, &project, &[GRAPH_EDITOR]);
    {
        let mut session = editor.session().borrow_mut();
        let opened = session.open_graph_asset(&graph);
        assert!(opened.is_success(), "{}", opened.message);
        assert_eq!(session.graph_snapshot().unwrap().document, document);
        assert_eq!(errors(&session), Vec::<String>::new());
        let selected = session.select_asset(&clip);
        assert!(selected.is_success(), "{}", selected.message);
        let panel = session.snapshot().animation_panel.unwrap();
        assert_eq!(panel.problems, Vec::<String>::new());
        assert!((panel.duration - 0.5).abs() < 1e-4, "{}", panel.duration);
        session.sync_animation_preview(true);
        assert!(session.snapshot().animation_preview.is_some());
        let opened = session.open_world(WORLD_PATH);
        assert!(opened.is_success(), "{}", opened.message);
        assert_eq!(world_text(&session), bound_world);
    }
    assert_eq!(
        std::fs::read(project.join(super::CLIP_PATH)).unwrap(),
        final_clip
    );
    enter_paused(&editor);
    let mut seen = Inspectors::default();
    let playing = attack(&editor, &mut seen, &clip);
    assert!(playing.text.contains("Active"), "{}", playing.text);
    editor.session().borrow_mut().exit_play_mode().unwrap();
    editor.shutdown_with_host();
}

/// Make an edit to the graph and to the clip after a world edit, then take all three back and
/// bring them again. Returns the graph and the clip as they end.
fn undo_and_redo(
    editor: &Rc<EditorServices>,
    project: &Path,
    clip: &str,
    graph: &str,
    machine: &Machine,
) -> (GraphDocument, Vec<u8>) {
    let mut session = editor.session().borrow_mut();
    let source = project.join(super::CLIP_PATH);
    let opened = session.open_graph_asset(graph);
    assert!(opened.is_success(), "{}", opened.message);
    let before_graph = session.graph_snapshot().unwrap();
    set_text(
        &mut session,
        machine.tree,
        Keys::PROPERTY_NAME,
        "StrikeTree",
    );
    let after_graph = session.graph_snapshot().unwrap();
    assert_ne!(after_graph.document, before_graph.document);
    assert_eq!(saved(&after_graph.source_path), after_graph.document);
    let before_clip = std::fs::read(&source).unwrap();
    add_clip_key_edit(&mut session, clip);
    let after_clip = std::fs::read(&source).unwrap();
    assert_ne!(after_clip, before_clip);

    assert!(session.undo().is_success());
    assert_eq!(std::fs::read(&source).unwrap(), before_clip);
    // Selecting the clip is a step of its own, and it closed the graph's editor.
    assert!(session.undo().is_success());
    assert_eq!(session.snapshot().selected_asset_id, graph);
    assert!(session.undo().is_success());
    assert_eq!(saved(&before_graph.source_path), before_graph.document);
    let opened = session.open_graph_asset(graph);
    assert!(opened.is_success(), "{}", opened.message);
    assert_eq!(
        session.graph_snapshot().unwrap().document,
        before_graph.document
    );

    assert!(session.redo().is_success());
    let redone = session.graph_snapshot().unwrap();
    assert_eq!(redone.document, after_graph.document);
    assert_eq!(saved(&redone.source_path), after_graph.document);
    assert!(session.redo().is_success());
    assert_eq!(session.snapshot().selected_asset_id, clip);
    assert!(session.redo().is_success());
    assert_eq!(std::fs::read(&source).unwrap(), after_clip);

    imported(&session);
    (after_graph.document, after_clip)
}
