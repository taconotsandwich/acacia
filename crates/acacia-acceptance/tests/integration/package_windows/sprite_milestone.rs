//! The first acceptance milestone: create a sprite clip, author a behavior graph that plays
//! it, bind `Animator2D`, preview it, interrupt it, inspect its result, save, reopen, and undo
//! and redo the edits.
//!
//! This file proves what needs no script build, through session commands and the routes the
//! Animation Inspector's window dispatches, below the UI: the clip, its preview under a real
//! playback, interrupting it and reading how it ended, the machine, the history, the reopen,
//! and the machine's own interruption on a bare VM running the bytes the import compiled.
//! `play` proves the rest in the compiled child, where a brain runs the machine on a bound
//! `Animator2D` and the inspectors answer.
//!
//! The Animation panel's controls have their own UI tests in the editor's `animation_sprite`
//! suite. The graph commands are tested at this same level in `behavior_graphs`.

use acacia_graph_editor::session::GraphEditing;
use std::cell::RefCell;
use std::path::Path;

use acacia_animation3d_editor::session::{AnimationEditing, SpriteFrames, SpritePreviewing};
use acacia_behavior::authoring::BehaviorGraphDescriptorKeys as Keys;
use acacia_behavior::{
    BehaviorGraph, BehaviorVm, ExitCause, LayerStatus, LeafKind, LeafResult, VmYield,
};
use acacia_core::AssetId;
use acacia_core::playback::{
    PlaybackHistoryEntry, PlaybackHistoryEvent, PlaybackPhase, PlaybackResult, PlaybackRow,
};
use acacia_editor::session::{AssetCreation, EditorSession};
use acacia_graph::{EdgeId, GraphAssetValue, GraphValue, NodeId};
use acacia_graph_editor::{AnimationInspection, EntrySelection};
use serde_json::{Value, json};

use super::animation_inspection::{MENU, NOTHING, WINDOW, routed};
use super::behavior_graphs::{
    connect, enter, errors, field, imported, imported_runtime_bytes, named, property_key, set_text,
    write_manifest,
};
use super::graph_schemas::{GRAPH_EDITOR, create, services};
use acacia_editor_host::editor_services::fixture::install_linked_editors;

mod play;

const PACKAGES: [&str; 3] = ["acacia-graph", "acacia-behavior", "acacia-animation2d"];
const INSPECT: &str = "Acacia.Editor.Authoring.Animation.Inspect";
const OPEN_PREVIEW: &str = "Acacia.Editor.Authoring.Animation.OpenPreview";
const PLAY_SPRITE_CLIP: &str = "acacia.animation2d.play-sprite-clip";
const PLAY_SPRITE_CLIP_NODE: &str = "acacia.behavior.task.acacia.animation2d.play-sprite-clip";
const SPRITE_KIND: &str = "acacia.render2d.sprite";
const CLIP_PATH: &str = "assets/animations/SpriteClip.acaciadata";
const MANIFEST: &str = r#"{
  "schemaVersion": 1,
  "tasks": [{
    "id": "acacia.animation2d.play-sprite-clip",
    "fullName": "Acacia.Engine.Animation2D.PlaySpriteClipTask",
    "name": "PlaySpriteClipTask",
    "category": "Animation", "tooltip": "Plays a sprite clip on an Animator2D.",
    "fields": [
      {"name": "Clip", "kind": "assetRef",
       "assetType": "acacia.animation2d.spriteanimationclip", "required": true},
      {"name": "Target", "kind": "identifier",
       "identifierType": "Acacia.Engine.Animation.AnimatorTarget",
       "required": false, "default": 0},
      {"name": "Playback", "kind": "identifier",
       "identifierType": "Acacia.Engine.Animation.PlaybackKey",
       "required": false, "default": 0},
      {"name": "Speed", "kind": "float", "required": false, "default": 1.0},
      {"name": "Replacement", "kind": "enum",
       "enumType": "Acacia.Engine.Animation2D.SpriteReplacement",
       "values": ["Interrupt", "Reject"], "required": false, "default": "Interrupt"},
      {"name": "Completion", "kind": "enum",
       "enumType": "Acacia.Engine.Animation.AnimationTaskCompletion",
       "values": ["WhenFinished", "WhenStarted"], "required": false, "default": "WhenFinished"}
    ]
  }],
  "leaves": []
}"#;

/// Two imported sprites, by asset id.
fn import_sprites(session: &mut EditorSession, project: &Path) -> Vec<String> {
    std::fs::create_dir_all(project.join("assets/sprites")).unwrap();
    (0..2)
        .map(|index| {
            let relative = format!("assets/sprites/hero{index}.png");
            std::fs::write(
                project.join(&relative),
                include_bytes!("../../../../acacia-editor-app/assets/ui/icons/flag.png"),
            )
            .unwrap();
            let registered = session.register_asset(&relative);
            assert!(registered.is_success(), "{}", registered.message);
            let image = session
                .snapshot()
                .assets
                .into_iter()
                .find(|asset| asset.path == relative)
                .unwrap()
                .id;
            let kind = session.set_asset_field(&image, "/asset_kind", "sprite");
            assert!(kind.is_success(), "{}", kind.message);
            let reimported = session.reimport_asset(&image);
            assert!(reimported.is_success(), "{}", reimported.message);
            let prefix = format!("{relative}#");
            session
                .snapshot()
                .assets
                .into_iter()
                .find(|asset| asset.kind == SPRITE_KIND && asset.path.starts_with(&prefix))
                .unwrap()
                .id
        })
        .collect()
}

fn add_frame(session: &mut EditorSession, sprite: &str, duration: &str) {
    let stamp = session.snapshot().animation_selection.clip_stamp;
    let added = session.add_animation_frame(&stamp);
    assert!(added.is_success(), "{}", added.message);
    let stamp = session.snapshot().animation_selection.duration_stamp;
    let assigned = session.set_animation_frame_sprite(&stamp, sprite);
    assert!(assigned.is_success(), "{}", assigned.message);
    let stamp = session.snapshot().animation_selection.duration_stamp;
    let timed = session.edit_animation_key_duration(&stamp, duration);
    assert!(timed.is_success(), "{}", timed.message);
}

fn set_condition(session: &mut EditorSession, edge: EdgeId, condition: &str) {
    let (edited, _) = session.graphs_mut().set_graph_edge_property(
        edge,
        property_key(Keys::PROPERTY_CONDITION),
        Some(GraphValue::String(condition.to_string())),
    );
    assert!(edited.is_success(), "{}", edited.message);
}

/// A new clip of two imported frames, imported in turn. It stays selected.
fn author_clip(session: &mut EditorSession, sprites: &[String]) -> String {
    let created = session.create_and_select_asset(AssetCreation::SpriteClip);
    assert!(created.is_success(), "{}", created.message);
    let clip = session.snapshot().selected_asset_id;
    add_frame(session, &sprites[0], "0.125");
    add_frame(session, &sprites[1], "0.25");
    let panel = session.snapshot().animation_panel.unwrap();
    assert_eq!(panel.problems, Vec::<String>::new());
    assert!((panel.duration - 0.375).abs() < 1e-4);
    let reimported = session.reimport_asset(&clip);
    assert!(reimported.is_success(), "{}", reimported.message);
    clip
}

/// Preview the selected clip: a real Animator2D resolves the frame. It opens held on the
/// selected frame, the one just added, and a restart plays from the first.
fn preview_clip(session: &mut EditorSession, sprites: &[String]) {
    session.sync_animation_preview(true);
    assert_eq!(session.snapshot().animation_preview.unwrap().frame, Some(1));
    session.restart_animation_preview();
    assert_eq!(session.snapshot().animation_preview.unwrap().frame, Some(0));
    assert!(session.advance_animation_preview(0.15));
    let preview = session.snapshot().animation_preview.unwrap();
    assert_eq!(preview.frame, Some(1));
    assert_eq!(preview.frame_asset, sprites[1]);
    session.pause_animation_preview();
}

/// A playback as the inspection route says it.
fn playback(reading: &Value, result: PlaybackResult) -> PlaybackRow {
    let rows: Vec<PlaybackRow> =
        serde_json::from_value(reading["sprites"][0]["playbacks"].clone()).unwrap();
    rows.into_iter()
        .find(|row| row.result == result)
        .unwrap_or_else(|| panic!("nothing {result:?} in {reading}"))
}

fn history(reading: &Value) -> Vec<PlaybackHistoryEvent> {
    let entries: Vec<PlaybackHistoryEntry> =
        serde_json::from_value(reading["history"].clone()).unwrap();
    entries.into_iter().map(|entry| entry.event).collect()
}

/// The Animation Inspector on that preview, through the routes its window dispatches: it reads
/// the playback as it reads any other, interrupts it, finds how it ended, follows its row back
/// to the clip, and has nothing more to read once the preview closes.
fn inspect_preview(session: &mut EditorSession, clip: &str, sprite: &str) {
    let asset = clip.parse::<AssetId>().unwrap();
    session.restart_animation_preview();
    let session = RefCell::new(session);
    let routes =
        |route: &str, arguments: Value| routed(route, arguments, &mut session.borrow_mut());
    let mut inspection = AnimationInspection::default();
    inspection.refresh(&routes).unwrap();
    assert!(
        inspection.status().starts_with("Previewing"),
        "{}",
        inspection.status()
    );

    inspection.step_preview(0.0625, &routes).unwrap();
    let reading = routes(INSPECT, json!({})).unwrap();
    assert_eq!(reading["status"], "ok");
    assert_eq!(reading["previewing"], true);
    let running = playback(&reading, PlaybackResult::Active);
    assert!(running.handle.is_valid());
    assert_eq!(
        reading["source"],
        format!("preview:{}", running.owner.id()),
        "the preview owns its playback"
    );
    assert_eq!(running.asset, Some(asset));
    assert_eq!(running.time, Some(0.0625));
    assert!((running.progress.unwrap() - 1.0 / 6.0).abs() < 1e-4);
    assert_eq!(running.phase, PlaybackPhase::Playing);
    assert!(history(&reading).contains(&PlaybackHistoryEvent::Started {
        handle: running.handle,
        owner: running.owner,
        asset: Some(asset),
    }));

    inspection.interrupt_preview(&routes).unwrap();
    assert_eq!(inspection.notice(), "");
    let reading = routes(INSPECT, json!({})).unwrap();
    let ended = playback(&reading, PlaybackResult::Cancelled);
    assert_eq!(ended.handle, running.handle);
    assert_eq!(ended.owner, running.owner);
    assert_eq!(ended.time, Some(0.0625));
    assert_eq!(ended.phase, PlaybackPhase::Holding);
    assert!(history(&reading).contains(&PlaybackHistoryEvent::Ended {
        handle: running.handle,
        result: PlaybackResult::Cancelled,
    }));

    // Stepping on moves nothing, and the panel draws the result from the same reading.
    inspection.step_preview(0.0625, &routes).unwrap();
    let reading = routes(INSPECT, json!({})).unwrap();
    assert_eq!(
        playback(&reading, PlaybackResult::Cancelled).time,
        Some(0.0625)
    );
    let row = inspection
        .playback()
        .iter()
        .find(|row| row.text.ends_with("Cancelled"))
        .unwrap()
        .clone();
    assert!(
        row.text.contains(&format!("handle {}", ended.handle.id())),
        "{}",
        row.text
    );

    // Selecting the row goes to the clip.
    let selected = session.borrow_mut().select_asset(sprite);
    assert!(selected.is_success(), "{}", selected.message);
    assert_eq!(inspection.select(&row, &routes), Ok(EntrySelection::Shown));
    assert_eq!(session.borrow().snapshot().selected_asset_id, clip);

    // Once closed, what it read goes with it.
    inspection.close_preview(&routes).unwrap();
    assert_eq!(inspection.status(), NOTHING);
    assert_eq!(
        inspection.select(&row, &routes),
        Ok(EntrySelection::OldSession)
    );
    assert!(session.borrow().preview_owners().is_empty());
    assert_eq!(routes(INSPECT, json!({})).unwrap()["status"], "none");
}

/// A graph whose leaves run managed code is told to run in Play, whichever way it is asked for.
fn assert_runs_in_play(session: &mut EditorSession, arguments: Value) {
    let answer = routed(OPEN_PREVIEW, arguments, session).unwrap();
    assert_eq!(answer["status"], "refused", "{answer}");
    assert_eq!(answer["reason"], "runs_in_play", "{answer}");
    let detail = answer["detail"].as_str().unwrap();
    assert!(
        detail.contains("managed code") && detail.contains("runs in Play"),
        "{detail}"
    );
    assert!(session.preview_owners().is_empty());
}

/// What `author_machine` leaves to be edited further.
struct Machine {
    tree: NodeId,
    play: NodeId,
}

/// A machine with a state whose tree plays the sprite task, and a transition out of it. The
/// task's clip is left for the caller to pick.
fn author_machine(session: &mut EditorSession) -> Machine {
    let created = session.create_and_select_asset(AssetCreation::Template {
        kind: "graph",
        template: Keys::TEMPLATE_PARALLEL_REGIONS,
    });
    assert!(created.is_success(), "{}", created.message);
    let document = session.graphs().graph_snapshot().unwrap().document;
    enter(session, named(&document, "Gameplay").id);
    let idle = named(&document, "Idle");
    let attacking = create(session, Keys::NODE_STATE);
    set_text(session, attacking.id, Keys::PROPERTY_NAME, "Attacking");
    let attack = connect(session, &idle, &attacking);
    set_condition(session, attack, "AttackPressed");
    let interrupt = connect(session, &attacking, &idle);
    set_condition(session, interrupt, "Hit");
    enter(session, attacking.id);
    let tree = create(session, Keys::NODE_BT);
    set_text(session, tree.id, Keys::PROPERTY_NAME, "AttackTree");
    enter(session, tree.id);
    let sequence = create(session, Keys::NODE_SEQUENCE);
    enter(session, sequence.id);
    let play = create(session, PLAY_SPRITE_CLIP_NODE);
    Machine {
        tree: tree.id,
        play: play.id,
    }
}

fn pick_asset(session: &mut EditorSession, node: NodeId, property: &str, asset: AssetId) {
    let (assigned, _) = session.graphs_mut().set_graph_node_property(
        node,
        property_key(&field(property)),
        Some(GraphValue::Asset(GraphAssetValue {
            asset,
            expected: None,
        })),
    );
    assert!(assigned.is_success(), "{}", assigned.message);
}

/// Select `clip` and make its first frame longer.
fn add_clip_key_edit(session: &mut EditorSession, clip: &str) {
    let selected = session.select_asset(clip);
    assert!(selected.is_success(), "{}", selected.message);
    session.select_animation_key(0);
    let stamp = session.snapshot().animation_selection.duration_stamp;
    let timed = session.edit_animation_key_duration(&stamp, "0.25");
    assert!(timed.is_success(), "{}", timed.message);
}

/// Ticks `vm` once, with `pressed` conditions true and every task still running. Returns
/// the tasks that ran, with their configs, and why any task ended.
fn tick(vm: &mut BehaviorVm, pressed: &[&str]) -> (Vec<(String, Vec<u8>)>, Vec<ExitCause>) {
    let (mut tasks, mut exits) = (Vec::new(), Vec::new());
    let mut yielded = vm.begin_tick(0.25).unwrap();
    loop {
        yielded = match yielded {
            VmYield::Complete(_) => return (tasks, exits),
            VmYield::Leaf(request) => {
                let leaf = &vm.graph().required_leaves()[request.index as usize];
                let name = leaf.name().to_string();
                let result = match request.kind {
                    LeafKind::Condition => LeafResult::Condition(pressed.contains(&name.as_str())),
                    LeafKind::Action => LeafResult::Action,
                    LeafKind::Task => {
                        tasks.push((name, leaf.config().unwrap_or_default().to_vec()));
                        LeafResult::Task(LayerStatus::Running)
                    }
                };
                vm.submit(result).unwrap()
            }
            VmYield::TaskExited(exit) => {
                exits.push(exit.cause);
                vm.continue_event().unwrap()
            }
            _ => vm.continue_event().unwrap(),
        };
    }
}

#[test]
fn a_sprite_clip_is_played_by_an_authored_graph_interrupted_and_kept_across_a_reopen() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("milestone");
    let services_a = services(&project, &PACKAGES);
    write_manifest(&project, MANIFEST);
    install_linked_editors(&services_a, &project, &[GRAPH_EDITOR]);
    let clip_source = project.join(CLIP_PATH);

    // The inspector opens in a project animating only in 2D.
    services_a.execute_extension_command(MENU).unwrap();
    services_a.sync_extension_windows();
    assert_eq!(services_a.extension_window_error(WINDOW), None);

    let (sprites, clip, graph_asset, authored) = {
        let mut session = services_a.session().borrow_mut();
        let sprites = import_sprites(&mut session, &project);

        let clip = author_clip(&mut session, &sprites);
        preview_clip(&mut session, &sprites);
        inspect_preview(&mut session, &clip, &sprites[0]);
        let machine = author_machine(&mut session);
        pick_asset(
            &mut session,
            machine.play,
            "Clip",
            clip.parse::<AssetId>().unwrap(),
        );
        imported(&session);
        assert_eq!(errors(&session), Vec::<String>::new());
        assert_runs_in_play(&mut session, json!({}));

        // Undo and redo the graph edit.
        let authored = session.graphs().graph_snapshot().unwrap();
        assert!(session.undo().is_success());
        assert_ne!(
            session.graphs().graph_snapshot().unwrap().document,
            authored.document
        );
        assert!(session.redo().is_success());
        assert_eq!(
            session.graphs().graph_snapshot().unwrap().document,
            authored.document
        );
        imported(&session);

        // And an edit to the clip, in the same history.
        let before = std::fs::read(&clip_source).unwrap();
        add_clip_key_edit(&mut session, &clip);
        let edited = std::fs::read(&clip_source).unwrap();
        assert_ne!(edited, before);
        assert!(session.undo().is_success());
        assert_eq!(std::fs::read(&clip_source).unwrap(), before);
        assert!(session.redo().is_success());
        assert_eq!(std::fs::read(&clip_source).unwrap(), edited);
        let reimported = session.reimport_asset(&clip);
        assert!(reimported.is_success(), "{}", reimported.message);

        (sprites, clip, authored.asset_id, authored.document)
    };
    services_a.shutdown_with_host();
    let saved_clip = std::fs::read(&clip_source).unwrap();

    // A new editor on the same project finds both as they were left.
    let (session, _) = EditorSession::open_project(&project).unwrap();
    let services_b = acacia_editor_host::editor_services::fixture::services_for_session(session);
    install_linked_editors(&services_b, &project, &[GRAPH_EDITOR]);
    {
        let mut session = services_b.session().borrow_mut();
        assert_runs_in_play(&mut session, json!({ "graph": graph_asset.to_string() }));
        let opened = session
            .graphs_mut()
            .open_graph_asset(&graph_asset.to_string());
        assert!(opened.is_success(), "{}", opened.message);
        assert_eq!(
            session.graphs().graph_snapshot().unwrap().document,
            authored
        );
        assert_eq!(errors(&session), Vec::<String>::new());

        let selected = session.select_asset(&clip);
        assert!(selected.is_success(), "{}", selected.message);
        let panel = session.snapshot().animation_panel.unwrap();
        assert_eq!(panel.problems, Vec::<String>::new());
        assert!((panel.duration - 0.5).abs() < 1e-4);
        session.sync_animation_preview(true);
        let preview = session.snapshot().animation_preview.unwrap();
        assert_eq!(preview.frame_asset, sprites[0]);
        assert_eq!(std::fs::read(&clip_source).unwrap(), saved_clip);
    }
    services_b.shutdown_with_host();

    // What the import compiled plays the clip, and the authored transition interrupts it.
    let graph =
        BehaviorGraph::from_runtime_bytes(&imported_runtime_bytes(&project, graph_asset)).unwrap();
    let mut vm = BehaviorVm::new(graph);
    tick(&mut vm, &[]);
    assert_eq!(
        vm.capture_snapshot().active_path(),
        ["Root:bt", "Gameplay:Idle", "Body:Idle"]
    );
    tick(&mut vm, &["AttackPressed"]);
    let (tasks, _) = tick(&mut vm, &[]);
    let (task, config) = &tasks[0];
    assert_eq!(task, PLAY_SPRITE_CLIP);
    let clip_uuid = clip.parse::<AssetId>().unwrap().uuid();
    assert!(
        config
            .windows(16)
            .any(|window| window == clip_uuid.as_bytes())
    );

    // Inspecting it names the state and the task still running.
    let inspected = vm.inspect();
    assert!(
        inspected
            .states
            .iter()
            .any(|state| state.region == "Gameplay" && state.state == "Attacking")
    );
    assert!(
        inspected
            .tasks
            .iter()
            .any(|task| task.leaf == PLAY_SPRITE_CLIP)
    );

    let (_, exits) = tick(&mut vm, &["Hit"]);
    assert_eq!(exits, [ExitCause::Preempted]);
    assert_eq!(
        vm.capture_snapshot().active_path(),
        ["Root:bt", "Gameplay:Idle", "Body:Idle"]
    );
    let inspected = vm.inspect();
    assert!(
        !inspected
            .tasks
            .iter()
            .any(|task| task.leaf == PLAY_SPRITE_CLIP)
    );
}
