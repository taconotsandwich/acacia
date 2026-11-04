//! The first acceptance milestone, as far as the editor reaches before behavior animation
//! bindings can be authored: create a sprite clip, author a behavior graph that plays it,
//! preview the clip, interrupt the state playing it, inspect the result, save, reopen, and
//! undo and redo the edits.
//!
//! This drives session commands, below the UI. The Animation panel's controls have their
//! own UI tests in the editor's `animation_sprite` suite. The graph commands are tested at
//! this same level in `behavior_graphs`.
//!
//! What it cannot cover without `feat(editor): author behavior animation bindings`:
//!
//! - The task row: it is written out here to mirror `PlaySpriteClipTask.Config`, where a
//!   person would be offered the engine's task from a script build's manifest.
//! - Choosing the animator target, binding graph parameters, picking only compatible clips,
//!   and setting the replacement and completion policies. `Clip` is set here as a raw asset
//!   value and the other rows keep their defaults.
//! - Connecting a transition to the task's completion, with its success and failure. The
//!   interruption here is an authored condition.
//! - Static diagnostics for a clip of the wrong kind or an animator a task cannot own, and
//!   navigating between the node and its clip.
//! - Binding an `Animator2D` to the graph and previewing the two together. The preview here
//!   plays the clip on its own, and the graph runs on a bare VM with no animator behind it,
//!   so an interruption shows as the task's exit and not as a playback's result. What the
//!   task does about that exit is covered by the managed task tests.

use std::path::Path;

use acacia_behavior::authoring::BehaviorGraphDescriptorKeys as Keys;
use acacia_behavior::{
    BehaviorGraph, BehaviorVm, ExitCause, LayerStatus, LeafKind, LeafResult, VmYield,
};
use acacia_core::AssetId;
use acacia_editor::session::{AssetCreation, EditorSession};
use acacia_graph::{EdgeId, GraphAssetValue, GraphValue};

use super::behavior_graph_tests::{
    connect, enter, errors, field, imported, imported_runtime_bytes, named, property_key, set_text,
    write_manifest,
};
use super::graph_schema_tests::{GRAPH_EDITOR, create, install, services};

const PACKAGES: [&str; 3] = ["acacia-graph", "acacia-behavior", "acacia-animation2d"];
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
       "assetType": "Acacia.Engine.Animation2D.SpriteAnimationClip", "required": true},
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
    let (edited, _) = session.set_graph_edge_property(
        edge,
        property_key(Keys::PROPERTY_CONDITION),
        Some(GraphValue::String(condition.to_string())),
    );
    assert!(edited.is_success(), "{}", edited.message);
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
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("milestone");
    let services_a = services(&project, &PACKAGES);
    write_manifest(&project, MANIFEST);
    install(&services_a, &project, &[GRAPH_EDITOR]);
    let clip_source = project.join(CLIP_PATH);

    let (sprites, clip, graph_asset, authored) = {
        let mut session = services_a.session().borrow_mut();
        let sprites = import_sprites(&mut session, &project);

        // Create the clip and give it frames.
        let created = session.create_and_select_asset(AssetCreation::SpriteClip);
        assert!(created.is_success(), "{}", created.message);
        let clip = session.snapshot().selected_asset_id;
        add_frame(&mut session, &sprites[0], "0.125");
        add_frame(&mut session, &sprites[1], "0.25");
        let panel = session.snapshot().animation_panel.unwrap();
        assert_eq!(panel.problems, Vec::<String>::new());
        assert!((panel.duration - 0.375).abs() < 1e-4);
        let reimported = session.reimport_asset(&clip);
        assert!(reimported.is_success(), "{}", reimported.message);

        // Preview it: a real Animator2D resolves the frame. It opens held on the
        // selected frame, the one just added, and a restart plays from the first.
        session.sync_animation_preview(true);
        assert_eq!(session.snapshot().animation_preview.unwrap().frame, Some(1));
        session.restart_animation_preview();
        assert_eq!(session.snapshot().animation_preview.unwrap().frame, Some(0));
        assert!(session.advance_animation_preview(0.15));
        let preview = session.snapshot().animation_preview.unwrap();
        assert_eq!(preview.frame, Some(1));
        assert_eq!(preview.frame_asset, sprites[1]);
        session.pause_animation_preview();

        // Author a machine with a state whose tree plays it, and a transition out of it.
        let created =
            session.create_and_select_asset(AssetCreation::Graph(Keys::TEMPLATE_PARALLEL_REGIONS));
        assert!(created.is_success(), "{}", created.message);
        let document = session.graph_snapshot().unwrap().document;
        enter(&mut session, named(&document, "Gameplay").id);
        let idle = named(&document, "Idle");
        let attacking = create(&mut session, Keys::NODE_STATE);
        set_text(&mut session, attacking.id, Keys::PROPERTY_NAME, "Attacking");
        let attack = connect(&mut session, &idle, &attacking);
        set_condition(&mut session, attack, "AttackPressed");
        let interrupt = connect(&mut session, &attacking, &idle);
        set_condition(&mut session, interrupt, "Hit");
        enter(&mut session, attacking.id);
        let tree = create(&mut session, Keys::NODE_BT);
        set_text(&mut session, tree.id, Keys::PROPERTY_NAME, "AttackTree");
        enter(&mut session, tree.id);
        let sequence = create(&mut session, Keys::NODE_SEQUENCE);
        enter(&mut session, sequence.id);
        let play = create(&mut session, PLAY_SPRITE_CLIP_NODE);
        let (assigned, _) = session.set_graph_node_property(
            play.id,
            property_key(&field("Clip")),
            Some(GraphValue::Asset(GraphAssetValue {
                asset: clip.parse::<AssetId>().unwrap(),
                expected: None,
            })),
        );
        assert!(assigned.is_success(), "{}", assigned.message);
        imported(&session);
        assert_eq!(errors(&session), Vec::<String>::new());

        // Undo and redo the graph edit.
        let authored = session.graph_snapshot().unwrap();
        assert!(session.undo().is_success());
        assert_ne!(
            session.graph_snapshot().unwrap().document,
            authored.document
        );
        assert!(session.redo().is_success());
        assert_eq!(
            session.graph_snapshot().unwrap().document,
            authored.document
        );
        imported(&session);

        // And an edit to the clip, in the same history.
        let selected = session.select_asset(&clip);
        assert!(selected.is_success(), "{}", selected.message);
        session.select_animation_key(0);
        let before = std::fs::read(&clip_source).unwrap();
        let stamp = session.snapshot().animation_selection.duration_stamp;
        let timed = session.edit_animation_key_duration(&stamp, "0.25");
        assert!(timed.is_success(), "{}", timed.message);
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
    let services_b = crate::startup::tests::services_for_session(session);
    install(&services_b, &project, &[GRAPH_EDITOR]);
    {
        let mut session = services_b.session().borrow_mut();
        let opened = session.open_graph_asset(&graph_asset.to_string());
        assert!(opened.is_success(), "{}", opened.message);
        assert_eq!(session.graph_snapshot().unwrap().document, authored);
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
