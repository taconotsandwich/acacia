//! The running world as the Hierarchy and the Inspector show it: read from
//! the session as diffs, and only while a panel shows it.

use std::path::Path;
use std::sync::{Arc, Mutex};

use acacia_node::{NodeData, NodeFile};
use uuid::Uuid;

use crate::play::{
    LiveNodeEdit, PlayError, PlayModeBackend, PlayStepResult, PlayViewport, PlayWorldDiff,
    PlayWorldQuery, PlayWorldTracker, PlayWorldView,
};
use crate::presentation::hierarchy::world_hierarchy_rows;

use super::play::{inspector, lamp_session};
use super::play_node_actions::lamp_and_fan_session;
use super::{EditorSession, InspectorFieldEdit, InspectorNodeAction};

#[path = "play_hierarchy_actions.rs"]
mod hierarchy_actions;

#[path = "play_host_values.rs"]
mod host_values;

#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-physics2d",
    feature = "editor-package-acacia-audio"
))]
#[path = "play_section_enable.rs"]
mod section_enable;

/// The running game's world, which a test changes the way the game would.
#[derive(Debug, Default)]
struct Game {
    nodes: Vec<NodeData>,
    /// How many times the editor asked for the world.
    asked: usize,
    /// The live edits the editor sent, with the node it sent each with.
    applied: Vec<(NodeData, LiveNodeEdit)>,
    /// Whether the game refuses the live edits it gets.
    refuses: bool,
}

type SharedGame = Arc<Mutex<Game>>;

#[derive(Debug)]
struct RunningGame {
    game: SharedGame,
    sent: PlayWorldTracker,
    active: bool,
}

impl RunningGame {
    fn new(game: &SharedGame) -> Self {
        Self {
            game: Arc::clone(game),
            sent: PlayWorldTracker::default(),
            active: false,
        }
    }
}

impl PlayModeBackend for RunningGame {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(
        &mut self,
        world: &NodeFile,
        _project_root: &Path,
    ) -> Result<PlayStepResult, PlayError> {
        self.active = true;
        self.sent = PlayWorldTracker::default();
        self.game.lock().unwrap().nodes = world.nodes.clone();
        Ok(PlayStepResult {
            frame: 0,
            logs: Vec::new(),
        })
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        Ok(PlayStepResult {
            frame: u64::from(frames),
            logs: Vec::new(),
        })
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.active = false;
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        self.game.lock().unwrap().asked += 1;
        Err(PlayError::backend("the editor reads the world as diffs"))
    }

    fn snapshot_since(&mut self, query: PlayWorldQuery) -> Result<PlayWorldDiff, PlayError> {
        let mut game = self.game.lock().unwrap();
        game.asked += 1;
        Ok(self.sent.diff(query, game.nodes.clone(), None))
    }

    fn is_active(&self) -> bool {
        self.active
    }

    fn scripts_loaded(&self) -> bool {
        false
    }

    fn delete_nodes(&mut self, ids: &[Uuid]) -> Result<(), PlayError> {
        let mut game = self.game.lock().unwrap();
        if game.refuses
            || ids
                .iter()
                .any(|id| !game.nodes.iter().any(|node| node.id == *id))
        {
            return Err(PlayError::backend("the game refused deletion"));
        }
        game.nodes.retain(|node| !ids.contains(&node.id));
        Ok(())
    }

    fn duplicate_nodes(&mut self, ids: &[Uuid]) -> Result<Vec<Uuid>, PlayError> {
        let mut game = self.game.lock().unwrap();
        if game.refuses {
            return Err(PlayError::backend("the game refused duplication"));
        }
        let mut copies = Vec::new();
        for id in ids {
            let mut node = game
                .nodes
                .iter()
                .find(|node| node.id == *id)
                .cloned()
                .ok_or_else(|| PlayError::backend("the node no longer exists"))?;
            node.id = Uuid::new_v4();
            copies.push(node);
        }
        let ids = copies.iter().map(|node| node.id).collect();
        game.nodes.extend(copies);
        Ok(ids)
    }

    fn apply_node(&mut self, node: &NodeData, edit: &LiveNodeEdit) -> Result<(), PlayError> {
        let mut game = self.game.lock().unwrap();
        if game.refuses {
            return Err(PlayError::backend("the game refused the edit"));
        }
        game.applied.push((node.clone(), edit.clone()));
        if let Some(held) = game.nodes.iter_mut().find(|held| held.id == node.id) {
            *held = node.clone();
        }
        Ok(())
    }
}

/// The lamp world in Play, its game shared with the test.
fn playing() -> (EditorSession, SharedGame) {
    playing_with(lamp_session())
}

/// `session` in Play, its game shared with the test.
fn playing_with(mut session: EditorSession) -> (EditorSession, SharedGame) {
    let game = SharedGame::default();
    session
        .install_play_backend(RunningGame::new(&game))
        .unwrap();
    session.enter_play_mode().unwrap();
    (session, game)
}

fn hierarchy(session: &EditorSession) -> Vec<String> {
    world_hierarchy_rows(&session.snapshot())
        .into_iter()
        .map(|row| row.name)
        .collect()
}

/// A node the game spawns at the root, shaped like the lamp.
fn spawn(game: &SharedGame, name: &str) -> Uuid {
    let mut game = game.lock().unwrap();
    let mut node = game.nodes[0].clone();
    node.id = Uuid::new_v4();
    node.name = name.into();
    node.parent = None;
    let id = node.id;
    game.nodes.push(node);
    id
}

fn hierarchy_view() -> Option<PlayWorldView> {
    Some(PlayWorldView::default())
}

/// Spawn `name` in the game and inspect it, as selecting it in the
/// Hierarchy does.
fn inspect_spawned(session: &mut EditorSession, game: &SharedGame, name: &str) -> Uuid {
    session.set_play_world_view(hierarchy_view());
    let id = spawn(game, name);
    session.step_play_mode(1).unwrap();
    session.select_node(&id.to_string());
    session.set_play_world_view(Some(PlayWorldView {
        inspect: Some(id),
        ui_canvases: false,
    }));
    session.step_play_mode(1).unwrap();
    id
}

/// Do `action` to the node the Inspector shows, then step so the editor
/// reads back what the game made of it.
fn act(session: &mut EditorSession, action: InspectorNodeAction<'_>) {
    let target = inspector(session).target.stamp;
    let result = session.act_on_inspector_node(&target, action);
    assert!(result.is_success(), "{result:?}");
    session.step_play_mode(1).unwrap();
}

/// The live edits the game got since the last call, by the node each sent.
fn sent(game: &SharedGame) -> Vec<(Uuid, LiveNodeEdit)> {
    std::mem::take(&mut game.lock().unwrap().applied)
        .into_iter()
        .map(|(node, edit)| (node.id, edit))
        .collect()
}

/// The game's node `id`.
fn game_node(game: &SharedGame, id: Uuid) -> NodeData {
    let game = game.lock().unwrap();
    game.nodes
        .iter()
        .find(|node| node.id == id)
        .unwrap()
        .clone()
}

/// The authored world's node names.
fn authored(session: &EditorSession) -> Vec<String> {
    session
        .snapshot()
        .nodes
        .iter()
        .map(|node| node.name.clone())
        .collect()
}

#[test]
fn hierarchy_rename_during_play_reaches_the_running_game() {
    let (mut session, game) = playing();
    let lamp = game.lock().unwrap().nodes[0].id;
    session.begin_node_rename(&lamp.to_string());
    let result = session.finish_node_rename(&lamp.to_string(), "Lantern");
    assert!(result.is_success(), "{result:?}");
    assert_eq!(sent(&game), [(lamp, LiveNodeEdit::Name)]);
    assert_eq!(game_node(&game, lamp).name.as_ref(), "Lantern");
    session.exit_play_mode().unwrap();
}

#[test]
fn hierarchy_rename_of_an_uninspected_spawned_node_reaches_the_running_game() {
    let (mut session, game) = playing();
    session.set_play_world_view(hierarchy_view());
    let bullet = spawn(&game, "Bullet");
    session.step_play_mode(1).unwrap();
    let undo = session.snapshot().undo_label;
    session.begin_node_rename(&bullet.to_string());
    assert!(crate::presentation::rename::RenameSession::world(&session.snapshot()).is_some());
    let result = session.finish_node_rename(&bullet.to_string(), "Shell");
    assert!(result.is_success(), "{result:?}");
    assert_eq!(sent(&game), [(bullet, LiveNodeEdit::Name)]);
    assert_eq!(game_node(&game, bullet).name.as_ref(), "Shell");
    assert_eq!(authored(&session), ["Lamp"]);
    assert_eq!(session.snapshot().undo_label, undo);
    session.exit_play_mode().unwrap();
}

#[test]
fn hierarchy_rename_host_route_reaches_the_running_game_once() {
    use acacia_editor_protocol::EditorHostRequest;

    let (mut session, game) = playing();
    let bullet = inspect_spawned(&mut session, &game, "Bullet");
    let request = EditorHostRequest::new("Acacia.Editor.World.WorldNodes.Rename")
        .with_argument("node", bullet.to_string().into())
        .with_argument("name", "Shell".into());
    let response = crate::host::EditorHost::new().dispatch(&mut session, request);
    assert!(response.is_success(), "{response:?}");
    assert_eq!(sent(&game), [(bullet, LiveNodeEdit::Name)]);
    assert_eq!(game_node(&game, bullet).name.as_ref(), "Shell");
    session.exit_play_mode().unwrap();
}

#[test]
fn a_node_the_game_spawns_shows_in_the_hierarchy_and_leaves_when_destroyed() {
    let (mut session, game) = playing();
    session.set_play_world_view(hierarchy_view());
    session.step_play_mode(1).unwrap();
    assert_eq!(hierarchy(&session), ["Lamp"]);

    let bullet = spawn(&game, "Bullet");
    session.step_play_mode(1).unwrap();
    assert_eq!(hierarchy(&session), ["Lamp", "Bullet"]);

    game.lock().unwrap().nodes.retain(|node| node.id != bullet);
    session.step_play_mode(1).unwrap();
    assert_eq!(hierarchy(&session), ["Lamp"]);

    spawn(&game, "Spark");
    session.step_play_mode(1).unwrap();
    session.exit_play_mode().unwrap();
    assert_eq!(
        hierarchy(&session),
        ["Lamp"],
        "a stopped session shows the authored world again"
    );
}

#[test]
fn the_world_is_not_asked_for_while_no_panel_shows_it() {
    let (mut session, game) = playing();

    for _ in 0..3 {
        session.step_play_mode(1).unwrap();
    }
    session.publish_snapshot();
    assert_eq!(
        game.lock().unwrap().asked,
        0,
        "neither a step nor a published snapshot asks for a world no panel shows"
    );

    session.set_play_world_view(hierarchy_view());
    session.step_play_mode(1).unwrap();
    assert_eq!(
        game.lock().unwrap().asked,
        1,
        "a shown panel rides on the step"
    );
    session.exit_play_mode().unwrap();
}

#[test]
fn a_paused_session_is_asked_only_for_what_the_editor_does_not_hold() {
    let (mut session, game) = playing();
    session.pause_play_mode().unwrap();
    session.set_play_world_view(hierarchy_view());

    assert_eq!(session.sync_play_world(), Ok(true));
    assert_eq!(session.sync_play_world(), Ok(false));
    assert_eq!(game.lock().unwrap().asked, 1, "the editor holds the world");

    let lamp = game.lock().unwrap().nodes[0].id;
    session.set_play_world_view(Some(PlayWorldView {
        inspect: Some(lamp),
        ui_canvases: false,
    }));
    session.sync_play_world().unwrap();
    session.sync_play_world().unwrap();
    assert_eq!(
        game.lock().unwrap().asked,
        2,
        "a node to inspect is read once"
    );
    session.exit_play_mode().unwrap();
}

#[test]
fn the_inspector_shows_the_running_values_of_the_node_it_targets() {
    let (mut session, game) = playing();
    let lamp = {
        let mut game = game.lock().unwrap();
        let lamp = &mut game.nodes[0];
        let mut light = acacia_binary::Table::new();
        light.insert("weight".to_owned(), acacia_binary::Value::Float(0.25));
        lamp.components
            .insert("Light".to_owned(), acacia_binary::Value::Table(light));
        lamp.id
    };
    session.set_play_world_view(Some(PlayWorldView {
        inspect: Some(lamp),
        ui_canvases: false,
    }));

    session.step_play_mode(1).unwrap();

    let weight = inspector(&session)
        .rows
        .into_iter()
        .find(|row| row.component == "Light" && row.field_key == "weight")
        .expect("the Inspector shows the Light's weight");
    assert_eq!(
        weight.value, "0.250",
        "the running weight, not the authored one"
    );
    session.exit_play_mode().unwrap();
}

/// A node the game created is selected and edited like an authored one: the
/// Inspector shows it from the running world, and its edits reach the game
/// without changing the authored world or its history.
#[test]
fn a_node_the_game_created_is_selected_and_edited_in_the_running_game() {
    let (mut session, game) = playing();
    session.set_play_world_view(hierarchy_view());
    let bullet = spawn(&game, "Bullet");
    session.step_play_mode(1).unwrap();
    let undo = session.snapshot().undo_label;

    session.select_node(&bullet.to_string());
    session.set_play_world_view(Some(PlayWorldView {
        inspect: Some(bullet),
        ui_canvases: false,
    }));
    session.step_play_mode(1).unwrap();
    let panel = inspector(&session);
    assert_eq!(panel.target.name, "Bullet");
    let weight = panel
        .rows
        .iter()
        .find(|row| row.component == "Light" && row.field_key == "weight")
        .expect("the Inspector shows the Bullet's Light");
    assert!(
        session
            .edit_inspector_field(&weight.stamp, InspectorFieldEdit::Value("0.5"))
            .is_success()
    );
    let node = inspector(&session).target.stamp;
    assert!(
        session
            .act_on_inspector_node(&node, InspectorNodeAction::SetActive(false))
            .is_success()
    );

    let applied = std::mem::take(&mut game.lock().unwrap().applied);
    let sent = applied
        .iter()
        .map(|(node, edit)| (node.id, edit.clone()))
        .collect::<Vec<_>>();
    assert_eq!(
        sent,
        [
            (bullet, LiveNodeEdit::ComponentFields("Light".to_string())),
            (bullet, LiveNodeEdit::Active),
        ]
    );
    let light = applied[0].0.components.get("Light");
    assert_eq!(
        light
            .and_then(acacia_binary::Value::as_table)
            .and_then(|light| light.get("weight")),
        Some(&acacia_binary::Value::Float(0.5)),
        "the game gets the edited weight"
    );
    let snapshot = session.snapshot();
    let authored = snapshot
        .nodes
        .iter()
        .map(|node| node.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(authored, ["Lamp"], "the authored world is unchanged");
    assert_eq!(snapshot.undo_label, undo, "nothing is recorded");

    session.exit_play_mode().unwrap();
    assert!(
        session.snapshot().selected_node_ids.is_empty(),
        "the selection leaves with the node the game created"
    );
}

/// A node the game created takes a component attached, reset and removed in
/// the running game alone, as Unity's Inspector allows in Play.
#[test]
fn a_node_the_game_created_takes_components_attached_reset_and_removed() {
    let (mut session, game) = playing_with(lamp_and_fan_session());
    let bullet = inspect_spawned(&mut session, &game, "Bullet");
    let undo = session.snapshot().undo_label;

    act(&mut session, InspectorNodeAction::AttachComponent("Fan"));
    assert!(
        inspector(&session)
            .rows
            .iter()
            .any(|row| row.component == "Fan"),
        "the Inspector shows the Fan the game took"
    );
    act(&mut session, InspectorNodeAction::ResetComponent("Light"));
    act(&mut session, InspectorNodeAction::RemoveComponent("Fan"));

    assert_eq!(
        sent(&game),
        [
            (bullet, LiveNodeEdit::ComponentFields("Fan".to_string())),
            (bullet, LiveNodeEdit::ComponentFields("Light".to_string())),
            (bullet, LiveNodeEdit::ComponentRemoved("Fan".to_string())),
        ]
    );
    assert!(!game_node(&game, bullet).components.contains_key("Fan"));
    assert_eq!(
        authored(&session),
        ["Lamp"],
        "the authored world is unchanged"
    );
    assert_eq!(session.snapshot().undo_label, undo, "nothing is recorded");
    session.exit_play_mode().unwrap();
}

/// A node the game created takes a script attached and detached in the
/// running game alone.
#[test]
fn a_node_the_game_created_takes_scripts_attached_and_detached() {
    let (mut session, game) = playing_with(lamp_and_fan_session());
    let bullet = inspect_spawned(&mut session, &game, "Bullet");
    let undo = session.snapshot().undo_label;

    act(&mut session, InspectorNodeAction::AttachScript("Game.Spin"));
    assert!(game_node(&game, bullet).scripts.contains_key("Game.Spin"));
    act(&mut session, InspectorNodeAction::DetachScript("Game.Spin"));

    assert_eq!(
        sent(&game),
        [
            (bullet, LiveNodeEdit::Scripts),
            (bullet, LiveNodeEdit::Scripts)
        ]
    );
    assert!(!game_node(&game, bullet).scripts.contains_key("Game.Spin"));
    assert_eq!(
        authored(&session),
        ["Lamp"],
        "the authored world is unchanged"
    );
    assert_eq!(session.snapshot().undo_label, undo, "nothing is recorded");
    session.exit_play_mode().unwrap();
}

/// A node the game created is renamed from the Inspector in the running game
/// alone, and the Hierarchy shows the name the game took.
#[test]
fn a_node_the_game_created_is_renamed_in_the_running_game() {
    let (mut session, game) = playing();
    let bullet = inspect_spawned(&mut session, &game, "Bullet");
    let undo = session.snapshot().undo_label;

    let target = inspector(&session).target;
    assert!(
        target.can_rename,
        "the Inspector offers the running node's name"
    );
    let renamed = session.rename_inspector_target(&target.stamp, "Shell");
    assert!(renamed.is_success(), "{renamed:?}");
    session.step_play_mode(1).unwrap();

    assert_eq!(sent(&game), [(bullet, LiveNodeEdit::Name)]);
    assert_eq!(hierarchy(&session), ["Lamp", "Shell"]);
    assert_eq!(
        authored(&session),
        ["Lamp"],
        "the authored world is unchanged"
    );
    assert_eq!(session.snapshot().undo_label, undo, "nothing is recorded");
    session.exit_play_mode().unwrap();
}

/// The Inspector locked on a node the game created keeps showing it while
/// the selection moves on, as Unity's does, until Play ends and the node
/// with it.
#[test]
fn an_inspector_locked_on_a_node_the_game_created_keeps_it() {
    let (mut session, game) = playing();
    inspect_spawned(&mut session, &game, "Bullet");
    session.set_inspector_locked(true);
    let lamp = session.snapshot().nodes[0].id.clone();
    session.select_node(&lamp);
    session.step_play_mode(1).unwrap();

    assert!(session.snapshot().inspector_locked);
    assert_eq!(inspector(&session).target.name, "Bullet");
    session.exit_play_mode().unwrap();
    assert!(
        !session.snapshot().inspector_locked,
        "the lock leaves with the node the game created"
    );
    assert_eq!(inspector(&session).target.name, "Lamp");
}

/// Selection history cannot replay while Play runs. Once Play ends, a
/// selection made off a runtime node undoes to nothing, without a warning.
#[test]
fn selection_history_off_a_runtime_node_is_refused_in_play_and_scrubbed_on_stop() {
    let (mut session, game) = playing();
    inspect_spawned(&mut session, &game, "Bullet");
    let lamp = session.snapshot().nodes[0].id.clone();
    session.select_node(&lamp);

    let head = session.undo_history_head();
    assert!(!session.undo().is_success());
    assert!(!session.redo().is_success());
    assert_eq!(session.undo_history_head(), head);
    assert_eq!(session.snapshot().selected_node_ids, [lamp]);
    session.exit_play_mode().unwrap();
    session.undo();
    assert!(session.snapshot().selected_node_ids.is_empty());

    let warnings = session
        .snapshot()
        .console_entries
        .into_iter()
        .filter(|entry| entry.message.contains("no longer exists"))
        .collect::<Vec<_>>();
    assert!(warnings.is_empty(), "{warnings:?}");
}

/// An edit the game refuses on a node it created fails with the reason once.
#[test]
fn an_edit_the_game_refuses_on_a_node_it_created_says_why_once() {
    let (mut session, game) = playing();
    inspect_spawned(&mut session, &game, "Bullet");
    game.lock().unwrap().refuses = true;

    let target = inspector(&session).target.stamp;
    let result = session.act_on_inspector_node(&target, InspectorNodeAction::SetActive(false));

    assert!(!result.is_success());
    assert_eq!(
        result.message,
        "Running node edit blocked: the game refused the edit"
    );
    session.exit_play_mode().unwrap();
}
