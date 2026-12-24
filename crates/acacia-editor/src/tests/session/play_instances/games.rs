//! Games a test puts in Play together. All of them write what the editor asks
//! of them into one list, and each does what the test wants of it.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use acacia_asset::RuntimeRole;
use acacia_inspection::{InspectionReply, InspectionRequest, InspectionUnavailable, PlaySessionId};
use acacia_node::{NODE_FILE_FORMAT, NodeData, NodeFile, NodeHeader, NodeSettings, UnloadedComponent};
use acacia_project::play_plan::{InstanceSpec, InstanceTarget, InstanceView, PlayPlan};
use acacia_scripting_core::ScriptReloadMode;
use uuid::Uuid;

use crate::play::{
    LiveNodeEdit, NavBakeParams, NavBakeReport, PlayCursor, PlayError, PlayFailedLoad, PlayInput, PlayInputState,
    PlayLaunchValue, PlayLog, PlayLogLevel, PlayModeBackend, PlayProgress, PlayRunMode, PlaySessionStart,
    PlaySessionState, PlayStepResult, PlayTextInput, PlayViewport, PlayWorldDiff, PlayWorldQuery, PlayWorldTracker,
    PresentTarget, RenderedFrame, ScriptReloadResult, SharedFrameSlots,
};
use crate::session::EditorSession;
use crate::state::{EditorState, Node, NodeDimension};

use super::super::GameStart;

/// The names of the games, in the order Play starts them.
pub(super) const NAMES: [&str; 3] = ["client", "server", "bot"];

/// How a game ends on its own.
#[derive(Clone, Copy, Debug)]
pub(super) enum End {
    /// Its process is gone.
    Crashed,
    /// It failed, and its process is still there to be stopped.
    Hung,
}

/// What a test wants of one game.
#[derive(Debug, Default)]
pub(super) struct Game {
    pub(super) own_loop: bool,
    pub(super) presents: bool,
    pub(super) headless: bool,
    pub(super) role: RuntimeRole,
    /// The nodes the game's world holds beside its own one.
    pub(super) holds: Vec<Uuid>,
    /// The launch values the plan gives the game.
    pub(super) launch_values: Vec<PlayLaunchValue>,
    /// How the game reloads its scripts, when it has any.
    pub(super) scripts: Option<ScriptReloadMode>,
    /// The calls the game refuses, by the name of the backend's method.
    pub(super) refuses: Vec<&'static str>,
    /// How the game ends in its next step.
    pub(super) ends: Option<End>,
    pub(super) cursor: PlayCursor,
    pub(super) text_input: PlayTextInput,
    /// What the game says as it enters, or else in its next step.
    pub(super) logs: Vec<PlayLog>,
    /// The values the game publishes as it enters, or else in its next step.
    pub(super) publishes: Vec<PlayLaunchValue>,
    /// The lines the game's process wrote to its stderr.
    pub(super) stderr: Vec<&'static str>,
    /// What the game fails to decode in its next step.
    pub(super) failed_loads: Vec<PlayFailedLoad>,
    /// The session the game runs, once it entered.
    pub(super) session: Option<PlaySessionId>,
    /// The components the editor said the game does not load, as it entered.
    pub(super) unloaded_components: Vec<UnloadedComponent>,
    /// Each node the editor had the game apply an edit of, as it was sent.
    pub(super) applied: Vec<NodeData>,
}

impl Game {
    pub(super) fn looping() -> Self {
        Self {
            own_loop: true,
            ..Self::default()
        }
    }

    pub(super) fn presenting() -> Self {
        Self {
            presents: true,
            ..Self::default()
        }
    }

    pub(super) fn refusing(call: &'static str) -> Self {
        Self {
            refuses: vec![call],
            ..Self::default()
        }
    }

    /// A game whose world holds `nodes` too.
    pub(super) fn holding(nodes: impl IntoIterator<Item = Uuid>) -> Self {
        Self {
            holds: nodes.into_iter().collect(),
            ..Self::default()
        }
    }

    /// A game whose plan gives it `value` as `key`.
    pub(super) fn given(key: &str, value: &str) -> Self {
        Self {
            launch_values: vec![PlayLaunchValue::new(key, value)],
            ..Self::default()
        }
    }

    pub(super) fn scripted(mode: ScriptReloadMode) -> Self {
        Self {
            scripts: Some(mode),
            ..Self::default()
        }
    }
}

#[derive(Debug, Default)]
struct Stage {
    games: Vec<Game>,
    /// What the editor asked, as the game's index and the call.
    calls: Vec<String>,
    /// How many games have a backend.
    backends: usize,
    one_game_only: bool,
}

type SharedStage = Arc<Mutex<Stage>>;

#[derive(Debug)]
struct StagedGame {
    index: usize,
    stage: SharedStage,
    active: bool,
    frame: u64,
    nodes: Vec<NodeData>,
    sent: PlayWorldTracker,
}

impl StagedGame {
    fn new(stage: &SharedStage) -> Self {
        let mut staged = stage.lock().unwrap();
        staged.backends += 1;
        Self {
            index: staged.backends - 1,
            stage: Arc::clone(stage),
            active: false,
            frame: 0,
            nodes: Vec::new(),
            sent: PlayWorldTracker::default(),
        }
    }

    fn game<T>(&self, read: impl FnOnce(&mut Game) -> T) -> T {
        read(&mut self.stage.lock().unwrap().games[self.index])
    }

    /// Note the call to `method`, and refuse it when the test wants so.
    fn called(&self, method: &'static str, with: &str) -> Result<(), PlayError> {
        let mut stage = self.stage.lock().unwrap();
        stage.calls.push(format!("{} {method}{with}", self.index));
        if stage.games[self.index].refuses.contains(&method) {
            return Err(PlayError::backend(format!("{method} refused")));
        }
        Ok(())
    }

    /// What the game answers its enter or a step with.
    fn answer(&self) -> PlayStepResult {
        self.game(|game| PlayStepResult {
            frame: self.frame,
            logs: std::mem::take(&mut game.logs),
            failed_loads: std::mem::take(&mut game.failed_loads),
            published_values: std::mem::take(&mut game.publishes),
        })
    }

    /// The error the game ends with now, if the test wants it to.
    fn end(&mut self) -> Option<String> {
        let end = self.game(|game| game.ends.take())?;
        self.active = matches!(end, End::Hung);
        Some(format!("{} ended", NAMES[self.index]))
    }
}

impl Drop for StagedGame {
    fn drop(&mut self) {
        if let Ok(mut stage) = self.stage.lock() {
            stage.backends -= 1;
            stage.calls.push(format!("{} dropped", self.index));
        }
    }
}

impl PlayModeBackend for StagedGame {
    fn set_viewport(&mut self, viewport: PlayViewport) -> Result<(), PlayError> {
        let focus = if viewport.focused { " focused" } else { "" };
        self.called(
            "set_viewport",
            &format!(" {}x{}{focus}", viewport.width, viewport.height),
        )
    }

    fn enter(&mut self, start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        let mut with: String = start
            .launch_values
            .iter()
            .map(|given| format!(" {}={}", given.key, given.value))
            .collect();
        if start.view == InstanceView::Headless {
            with.push_str(" headless");
        }
        if start.role.is_server() {
            with.push_str(" as server");
        }
        self.called("enter", &with).map_err(|_| PlayError::Undecodable {
            message: "enter refused".to_owned(),
            load: failed_load(self.index),
        })?;
        self.active = true;
        self.frame = 0;
        self.nodes.clone_from(&start.world.nodes);
        self.sent = PlayWorldTracker::default();
        self.game(|game| {
            game.session = Some(PlaySessionId::fresh());
            game.unloaded_components = start.unloaded_components.to_vec();
        });
        Ok(self.answer())
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        self.called("step", &format!(" {frames}"))?;
        if let Some(error) = self.end() {
            return Err(PlayError::backend(error));
        }
        self.frame += u64::from(frames);
        Ok(self.answer())
    }

    fn poll(&mut self, world: Option<PlayWorldQuery>) -> Result<PlayProgress, PlayError> {
        self.called("poll", if world.is_some() { " with the world" } else { "" })?;
        self.frame += 1;
        let answer = self.answer();
        Ok(PlayProgress {
            frame: answer.frame,
            logs: answer.logs,
            failed_loads: answer.failed_loads,
            published_values: answer.published_values,
            runtime_error: self.end(),
            world: world.map(|query| Ok(self.sent.diff(query, self.nodes.clone(), None))),
            ..PlayProgress::default()
        })
    }

    fn set_run_mode(&mut self, mode: PlayRunMode) -> Result<(), PlayError> {
        if !self.game(|game| game.own_loop) {
            return Err(PlayError::backend("this game is stepped"));
        }
        self.called("set_run_mode", &format!(" {mode:?}"))
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.called("exit", "")?;
        self.active = false;
        Ok(())
    }

    fn take_stderr_logs(&mut self) -> Vec<PlayLog> {
        self.game(|game| std::mem::take(&mut game.stderr))
            .into_iter()
            .map(|line| PlayLog::new(PlayLogLevel::Warn, line, "stderr"))
            .collect()
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        self.called("snapshot", "")?;
        Ok(NodeFile {
            nodes: self.nodes.clone(),
            ..world(self.index)
        })
    }

    fn snapshot_since(&mut self, query: PlayWorldQuery) -> Result<PlayWorldDiff, PlayError> {
        self.called("snapshot_since", "")?;
        Ok(self.sent.diff(query, self.nodes.clone(), None))
    }

    fn camera_status(&self) -> Option<String> {
        Some(format!("the {}'s camera", NAMES[self.index]))
    }

    fn cursor(&self) -> PlayCursor {
        self.game(|game| game.cursor)
    }

    fn text_input(&self) -> PlayTextInput {
        self.game(|game| game.text_input)
    }

    fn input_state(&self) -> Result<PlayInputState, PlayError> {
        self.called("input_state", "")?;
        Ok(PlayInputState {
            keyboard_text: NAMES[self.index].to_owned(),
            ..PlayInputState::default()
        })
    }

    fn send_command(&mut self, script: &str, field: &str, value: &str) -> Result<(), PlayError> {
        self.called("send_command", &format!(" {script}.{field}={value}"))
    }

    fn send_input(&mut self, input: PlayInput) -> Result<(), PlayError> {
        self.called("send_input", &format!(" {input:?}"))
    }

    fn render_frame(
        &mut self,
        _world: &NodeFile,
        _project_root: &Path,
        width: u32,
        height: u32,
        output: &Path,
    ) -> Result<RenderedFrame, PlayError> {
        self.called("render_frame", "")?;
        Ok(RenderedFrame {
            path: output.to_path_buf(),
            width,
            height,
            non_blank: false,
            mean_luma: 0.0,
            failed_loads: Vec::new(),
        })
    }

    fn bake_nav_mesh(
        &mut self,
        _vertices: &[f32],
        _indices: &[u32],
        _params: &NavBakeParams,
    ) -> Result<NavBakeReport, PlayError> {
        self.called("bake_nav_mesh", "")?;
        Err(PlayError::backend("nothing to bake"))
    }

    fn apply_node(&mut self, node: &NodeData, _edit: &LiveNodeEdit) -> Result<(), PlayError> {
        self.called("apply_node", &format!(" {}", node.name))?;
        self.game(|game| game.applied.push(node.clone()));
        Ok(())
    }

    fn delete_nodes(&mut self, ids: &[Uuid]) -> Result<(), PlayError> {
        self.called("delete_nodes", "")?;
        self.nodes.retain(|node| !ids.contains(&node.id));
        Ok(())
    }

    fn duplicate_nodes(&mut self, _ids: &[Uuid]) -> Result<Vec<Uuid>, PlayError> {
        self.called("duplicate_nodes", "")?;
        Ok(Vec::new())
    }

    fn reload_scripts(&mut self, _project_root: &Path) -> Result<ScriptReloadResult, PlayError> {
        self.called("reload_scripts", "")?;
        Ok(ScriptReloadResult {
            mode: self.game(|game| game.scripts).expect("a game with scripts reloads"),
            message: "reloaded".to_owned(),
        })
    }

    fn refresh_imports(&mut self) -> Result<(), PlayError> {
        self.called("refresh_imports", "")
    }

    fn set_present(&mut self, present: PresentTarget) -> Result<(), PlayError> {
        if !self.game(|game| game.presents) {
            return Err(PlayError::backend("this game draws nothing"));
        }
        let descriptor = present.descriptor;
        self.called(
            "set_present",
            &format!(" {}x{}", descriptor.width(), descriptor.height()),
        )
    }

    fn share_frame_slots(&mut self, _slots: SharedFrameSlots) -> Result<(), PlayError> {
        self.called("share_frame_slots", "")
            .map_err(|error| PlayError::FramesNotShared(error.to_string()))
    }

    fn inspection_session(&self) -> Option<PlaySessionId> {
        self.game(|game| game.session)
    }

    fn inspect(&mut self, _request: InspectionRequest) -> InspectionReply {
        let _ = self.called("inspect", "");
        Err(InspectionUnavailable::Unsupported)
    }

    fn inspection_command(&mut self, _request: InspectionRequest) -> InspectionReply {
        let _ = self.called("inspection_command", "");
        Err(InspectionUnavailable::Unsupported)
    }

    fn new_instance(&self) -> Option<Box<dyn PlayModeBackend + Send>> {
        if self.stage.lock().unwrap().one_game_only {
            return None;
        }
        Some(Box::new(Self::new(&self.stage)))
    }

    fn is_active(&self) -> bool {
        self.active
    }

    fn scripts_loaded(&self) -> bool {
        self.active && self.game(|game| game.scripts.is_some())
    }
}

/// A session with a game for each place in Play's list.
pub(super) struct Play {
    pub(super) session: EditorSession,
    stage: SharedStage,
}

impl Play {
    /// A session with `games` to start, whose open world holds one node.
    pub(super) fn with(games: impl IntoIterator<Item = Game>) -> Self {
        Self::of_project(Path::new("/tmp/play-instances-without-a-project"), games)
    }

    /// As [`with`](Self::with), with the project at `root` open.
    pub(super) fn of_project(root: &Path, games: impl IntoIterator<Item = Game>) -> Self {
        let stage = SharedStage::default();
        stage.lock().unwrap().games = games.into_iter().collect();
        let mut state = EditorState::default();
        state.set_project("Play", root.to_string_lossy(), "Loaded");
        state.set_world_document("assets/worlds/main.acacia", &world(0).header);
        state.set_nodes(vec![Node::new_with_dimension(
            authored_node().to_string(),
            "Lamp",
            NodeDimension::D3,
        )]);
        let mut session = EditorSession::from_state(state);
        session.install_play_backend(StagedGame::new(&stage)).unwrap();
        Self { session, stage }
    }

    /// Play with `games` running, the first one alone essential, and none of
    /// what starting them asked in the list of calls.
    pub(super) fn running(games: impl IntoIterator<Item = Game>) -> Self {
        let mut play = Self::with(games);
        play.enter().unwrap();
        play.calls();
        play
    }

    /// Start every game, the first one alone essential.
    pub(super) fn enter(&mut self) -> Result<(), PlayError> {
        self.enter_with(&[0])
    }

    /// Start every game, those at `essential` as essential ones.
    pub(super) fn enter_with(&mut self, essential: &[usize]) -> Result<(), PlayError> {
        let plan = PlayPlan {
            instances: self
                .stage()
                .games
                .iter()
                .enumerate()
                .map(|(index, game)| spec(index, game, essential.contains(&index)))
                .collect(),
        };
        let resolved = plan.resolve().unwrap();
        let games = resolved
            .instances()
            .iter()
            .enumerate()
            .map(|(index, instance)| {
                let mut world = world(index);
                world
                    .nodes
                    .extend(self.stage().games[index].holds.iter().map(|id| node(*id, "Held")));
                GameStart {
                    instance: instance.clone(),
                    world: Arc::new(world),
                }
            })
            .collect();
        self.session.enter_games(games).map(|_| ())
    }

    /// Have the game at `index` publish `value` as `key` in its next step.
    pub(super) fn publish(&self, index: usize, key: &str, value: &str) {
        self.change(index, |game| game.publishes = vec![PlayLaunchValue::new(key, value)]);
    }

    pub(super) fn step(&mut self) -> Result<(), crate::session::SessionPlayError> {
        self.session.step_play_mode(1).map(|_| ())
    }

    /// Have the game at `index` end in the step this makes, and return what
    /// the step answers.
    pub(super) fn end(&mut self, index: usize, end: End) -> Result<(), crate::session::SessionPlayError> {
        self.change(index, |game| game.ends = Some(end));
        self.step()
    }

    fn stage(&self) -> MutexGuard<'_, Stage> {
        self.stage.lock().unwrap()
    }

    /// Want something else of the game at `index` from now on.
    pub(super) fn change(&self, index: usize, change: impl FnOnce(&mut Game)) {
        change(&mut self.stage().games[index]);
    }

    /// Read something of the game at `index`.
    pub(super) fn read<T>(&self, index: usize, read: impl FnOnce(&Game) -> T) -> T {
        read(&self.stage().games[index])
    }

    /// The session the game at `index` runs, or ran last.
    pub(super) fn inspection_session(&self, index: usize) -> Option<PlaySessionId> {
        self.read(index, |game| game.session)
    }

    /// Have `game` behind the next backend the editor makes.
    pub(super) fn add(&self, game: Game) {
        self.stage().games.push(game);
    }

    pub(super) fn run_one_game_only(&self) {
        self.stage().one_game_only = true;
    }

    /// What the editor asked of the games since the last time this was read.
    pub(super) fn calls(&self) -> Vec<String> {
        std::mem::take(&mut self.stage().calls)
    }

    /// The calls to `method` among [`calls`](Self::calls).
    pub(super) fn calls_to(&self, method: &str) -> Vec<String> {
        let mut calls = self.calls();
        calls.retain(|call| call.split(' ').nth(1) == Some(method));
        calls
    }

    /// The state of every game, in their order.
    pub(super) fn states(&self) -> Vec<PlaySessionState> {
        self.session
            .play_instances()
            .into_iter()
            .map(|instance| instance.state)
            .collect()
    }
}

/// What a plan says of the game at `index`.
fn spec(index: usize, game: &Game, essential: bool) -> InstanceSpec {
    let launch: BTreeMap<String, String> = game
        .launch_values
        .iter()
        .map(|given| (given.key.clone(), given.value.clone()))
        .collect();
    InstanceSpec {
        name: NAMES[index].to_owned(),
        count: 1,
        role: game.role,
        target: InstanceTarget::Native,
        world: None,
        view: game.headless.then_some(InstanceView::Headless),
        essential,
        launch,
    }
}

/// The call that starts the game at `index` in a window, with `values` beside
/// those every game is given.
pub(super) fn entered(index: usize, values: &str) -> String {
    format!(
        "{index} enter instance.name={} instance.view=window{values}",
        NAMES[index]
    )
}

/// The one node of the open world.
pub(super) fn authored_node() -> Uuid {
    Uuid::from_u128(100)
}

/// The one node of the world the game at `index` starts in.
pub(super) fn running_node(index: usize) -> Uuid {
    Uuid::from_u128(200 + index as u128)
}

/// The world the game at `index` starts in, when the test names none.
pub(super) fn world(index: usize) -> NodeFile {
    NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(300 + index as u128),
            name: NAMES[index].to_owned(),
            format_version: NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![node(running_node(index), NAMES[index])],
    }
}

fn node(id: Uuid, name: &str) -> NodeData {
    Node::new_with_dimension(id.to_string(), name, NodeDimension::D3)
        .to_node_data()
        .unwrap()
}

/// An imported asset the game at `index` does not decode.
pub(super) fn failed_load(index: usize) -> PlayFailedLoad {
    PlayFailedLoad {
        asset_id: acacia_core::AssetId::from_stable_name(NAMES[index]),
        object_sha256: "ab".repeat(32),
        message: format!("the {} does not decode it", NAMES[index]),
    }
}
