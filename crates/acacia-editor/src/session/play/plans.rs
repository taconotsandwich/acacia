//! The plans Play can start - the editor's own, the project's and those
//! packages offer - with the choice among them and the games of the one
//! that is started.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use acacia_asset::RuntimeRole;
use acacia_node::NodeFile;
use acacia_paths::project_relative::normalize_project_relative_path;
use acacia_project::manifest::{ManifestError, ProjectManifest};
use acacia_project::play_plan::{
    InstanceSpec, InstanceTarget, PlayPlan, ReferenceSource, ResolvedInstance, ResolvedPlan,
};

use crate::package::{PlayPreset, PresetCounts};
use crate::play::PlayError;
use crate::project::load_project_world_file;
use crate::session::{EditorCommandResult, EditorSession};
use crate::state::ConsoleEntry;

use super::GameStart;
use super::commands::project_command;
use super::error::SessionPlanError;
use super::plan_choice::PlanChoice;
use super::waiting::read_launch_values;

/// The plan of the editor: one client in the open document.
pub const CLIENT_PLAN: &str = "Client";

/// The launch value that names the world a built player starts in.
const WORLD_STARTUP: &str = "world.startup";

/// Who a plan comes from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlayPlanSource {
    /// The editor itself, for every project.
    Editor,
    /// `[plans]` of the project.
    Project,
    /// A preset of the package of this name.
    Package(&'static str),
}

/// One plan Play can start.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlayPlanOption {
    pub name: String,
    pub source: PlayPlanSource,
    /// Whether Play starts this one.
    pub chosen: bool,
    /// The numbers of a preset, which no other plan takes.
    pub counts: Option<PresetCounts<PlayPlanCount>>,
}

/// A number of a preset, as Play starts it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlayPlanCount {
    pub value: u16,
    /// What `value` is until the user sets it.
    pub default: u16,
    /// The largest `value` can be.
    pub limit: u16,
}

/// What the editor shows of the plans while it runs, with the project's as its
/// `<name>.acaprj` was last read.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PlayPlans {
    /// The name of the plan Play starts.
    pub chosen: String,
    /// The plans on offer, in the order of [`EditorSession::play_plans`]. The
    /// editor's own is alone here while `problem` holds.
    pub options: Vec<PlayPlanOption>,
    /// Why the project's plans cannot be read.
    pub problem: Option<String>,
}

impl PlayPlans {
    /// What these plans say of the project's.
    pub(in crate::session) fn of_project(&self) -> ProjectPlanNames {
        match &self.problem {
            Some(problem) => Err(problem.clone()),
            None => Ok(self
                .options
                .iter()
                .filter(|plan| plan.source != PlayPlanSource::Editor)
                .map(|plan| (plan.name.clone(), plan.source))
                .collect()),
        }
    }
}

/// The plans a project has beside the editor's own, in their order: those it
/// wrote and those of the packages it enables. An error says why they cannot
/// be read.
pub(in crate::session) type ProjectPlanNames = Result<Vec<(String, PlayPlanSource)>, String>;

/// A plan with what its games come from.
enum OfferedPlan {
    Client,
    Project { name: String, plan: PlayPlan },
    Preset(&'static PlayPreset),
}

impl OfferedPlan {
    fn name(&self) -> &str {
        match self {
            Self::Client => CLIENT_PLAN,
            Self::Project { name, .. } => name,
            Self::Preset(preset) => preset.name,
        }
    }

    fn source(&self) -> PlayPlanSource {
        match self {
            Self::Client => PlayPlanSource::Editor,
            Self::Project { .. } => PlayPlanSource::Project,
            Self::Preset(preset) => PlayPlanSource::Package(preset.package),
        }
    }

    /// The preset the plan is, when it takes numbers.
    fn preset(&self) -> Option<&'static PlayPreset> {
        match self {
            Self::Preset(preset) => Some(preset),
            Self::Client | Self::Project { .. } => None,
        }
    }
}

impl EditorSession {
    /// The plans Play can start: the editor's own, the project's by name, and
    /// those of the packages the project enables. A name two of them use
    /// belongs to the first.
    pub fn play_plans(&self) -> Result<Vec<PlayPlanOption>, SessionPlanError> {
        let plans = named(&offered_plans(Path::new(self.project_path()))?);
        let chosen = self.chosen_among(&plans);
        Ok(self.plan_options(plans, chosen))
    }

    /// The plans the editor shows, given the project's.
    pub(in crate::session) fn shown_play_plans(&self, project: ProjectPlanNames) -> PlayPlans {
        let (project, problem) = match project {
            Ok(plans) => (plans, None),
            Err(problem) => (Vec::new(), Some(problem)),
        };
        let mut plans = named(&[OfferedPlan::Client]);
        plans.extend(project);
        // Play starts the stored choice alone while nobody can tell whether the
        // project still has it.
        let chosen = match &problem {
            Some(_) => self.play.plan_choice.plan(),
            None => self.chosen_among(&plans),
        };
        PlayPlans {
            chosen: chosen.to_owned(),
            options: self.plan_options(plans, chosen),
            problem,
        }
    }

    /// The name of the plan Play starts when it offers `plans`.
    fn chosen_among(&self, plans: &[(String, PlayPlanSource)]) -> &str {
        let chosen = self.play.plan_choice.plan();
        if plans.iter().any(|(name, _)| name == chosen) {
            chosen
        } else {
            CLIENT_PLAN
        }
    }

    fn plan_options(&self, plans: Vec<(String, PlayPlanSource)>, chosen: &str) -> Vec<PlayPlanOption> {
        plans
            .into_iter()
            .map(|(name, source)| PlayPlanOption {
                chosen: name == chosen,
                counts: crate::package::play_presets()
                    .into_iter()
                    .find(|preset| preset.name == name && source == PlayPlanSource::Package(preset.package))
                    .map(|preset| self.preset_counts(preset)),
                name,
                source,
            })
            .collect()
    }

    /// Have Play start `plan` from now on, for this project alone. A preset
    /// takes the numbers `counts` sets and keeps its others.
    pub fn choose_play_plan(
        &mut self,
        plan: &str,
        counts: PresetCounts<Option<u16>>,
    ) -> Result<EditorCommandResult, SessionPlanError> {
        let offered = self.plan_named(plan)?;
        match offered.preset() {
            Some(preset) => {
                check_limits(preset, counts)?;
                self.play.plan_choice.set_counts(preset.name, counts);
            }
            None if counts != PresetCounts::default() => {
                return Err(SessionPlanError::TakesNoCounts { plan: plan.to_owned() });
            }
            None => {}
        }
        self.play.plan_choice.choose(plan);
        self.save_play_plan_choice();
        self.workspace.reread_play_plans();
        self.publish_snapshot();
        Ok(project_command(&format!("Play starts '{plan}'.")))
    }

    /// Enter Play with the chosen plan, reporting a refusal as the
    /// [`PlayError`] it was raised as. A host that recovers from one kind of
    /// refusal - the editor shell offers to build a native plugin that was
    /// never built - reads the variant, so this path must not flatten it into
    /// a message on the way out.
    pub fn enter_play_mode(&mut self) -> Result<EditorCommandResult, PlayError> {
        self.enter_play_plan(None)
    }

    /// Enter Play with `plan`, or with the chosen one, as
    /// [`enter_play_mode`](Self::enter_play_mode) does. The choice stays.
    pub fn enter_play_plan(&mut self, plan: Option<&str>) -> Result<EditorCommandResult, PlayError> {
        let clear_console = self.play.validate_enter().map_err(PlayError::backend)?;
        let refused = |refusal: SessionPlanError| PlayError::backend(refusal.to_string());
        let (plan, lost_choice) = match plan {
            Some(plan) => (self.plan_named(plan).map_err(refused)?, None),
            None => self.chosen_plan().map_err(refused)?,
        };
        let games = self.games_of(&plan);
        if games.is_ok() && clear_console {
            let _ = self.clear_console();
        }
        if let Some(plan) = lost_choice {
            self.play.plan_choice.choose(CLIENT_PLAN);
            self.save_play_plan_choice();
            self.push_console_entry(ConsoleEntry::warn(
                format!("Play starts '{CLIENT_PLAN}': the chosen plan '{plan}' is gone."),
                "play",
            ));
            self.workspace.reread_play_plans();
            self.publish_snapshot();
        }
        self.enter_games(games.map_err(refused)?)
    }

    /// The role of each game that `plan`, or the chosen one, starts, whose
    /// builds Play needs. It fails when Play cannot start the plan.
    pub fn play_roles(&self, plan: Option<&str>) -> Result<Vec<RuntimeRole>, SessionPlanError> {
        let plan = match plan {
            Some(plan) => self.plan_named(plan)?,
            None => self.chosen_plan()?.0,
        };
        let resolved = self.resolve_plan(&plan)?;
        Ok(resolved.instances().iter().map(ResolvedInstance::role).collect())
    }

    /// Read the choice stored for the open project.
    pub(in crate::session) fn load_play_plan_choice(&mut self) {
        self.play.plan_choice = PlanChoice::default();
        let Some(path) = self.play_plan_choice_path() else {
            return;
        };
        match PlanChoice::load(&path) {
            Ok(choice) => self.play.plan_choice = choice,
            Err(error) => self.push_console_entry(ConsoleEntry::error(
                format!("Rejected the saved choice of a Play plan: {error}"),
                "play",
            )),
        }
    }

    fn save_play_plan_choice(&mut self) {
        let Some(path) = self.play_plan_choice_path() else {
            return;
        };
        if let Err(error) = self.play.plan_choice.save(&path) {
            self.push_console_entry(ConsoleEntry::error(
                format!("Could not save the choice of a Play plan: {error}"),
                "play",
            ));
        }
    }

    fn play_plan_choice_path(&self) -> Option<PathBuf> {
        self.project_state_file("play-plan.toml")
    }

    /// The plan Play starts, with the name of the chosen one when that one is
    /// gone and the editor's own takes its place.
    fn chosen_plan(&self) -> Result<(OfferedPlan, Option<String>), SessionPlanError> {
        match self.plan_named(self.play.plan_choice.plan()) {
            Ok(plan) => Ok((plan, None)),
            Err(SessionPlanError::UnknownPlan { plan, .. }) => Ok((OfferedPlan::Client, Some(plan))),
            Err(error) => Err(error),
        }
    }

    /// The plan `name`. The editor's own needs nothing of the project.
    fn plan_named(&self, name: &str) -> Result<OfferedPlan, SessionPlanError> {
        if name == CLIENT_PLAN {
            return Ok(OfferedPlan::Client);
        }
        find_plan(offered_plans(Path::new(self.project_path()))?, name)
    }

    /// The numbers `preset` starts with, none above its limit.
    fn preset_counts(&self, preset: &PlayPreset) -> PresetCounts<PlayPlanCount> {
        self.play
            .plan_choice
            .counts(preset.name)
            .zip_with(preset.counts, |set, count| PlayPlanCount {
                value: set.unwrap_or(count.default).min(count.limit),
                default: count.default,
                limit: count.limit,
            })
    }

    /// `plan` with its instances counted out. It fails when one of them
    /// cannot run in Play.
    fn resolve_plan(&self, plan: &OfferedPlan) -> Result<ResolvedPlan, SessionPlanError> {
        let project_root = Path::new(self.project_path());
        let name = plan.name();
        let games = match plan {
            OfferedPlan::Client => Cow::Owned(client_plan()),
            OfferedPlan::Project { plan, .. } => Cow::Borrowed(plan),
            OfferedPlan::Preset(preset) => {
                let counts = self.preset_counts(preset).map(|count| count.value);
                let made = (preset.plan)(project_root, counts).map_err(|source| SessionPlanError::Preset {
                    plan: name.to_owned(),
                    source,
                })?;
                Cow::Owned(made)
            }
        };
        let resolved = games.resolve().map_err(|source| SessionPlanError::Unresolved {
            plan: name.to_owned(),
            source,
        })?;
        for game in resolved.instances() {
            check_game(name, game)?;
        }
        Ok(resolved)
    }

    /// The games of `plan`, each with its world. It fails before any game is
    /// started.
    fn games_of(&self, plan: &OfferedPlan) -> Result<Vec<GameStart>, SessionPlanError> {
        let resolved = self.resolve_plan(plan)?;
        let mut worlds = BTreeMap::new();
        resolved
            .instances()
            .iter()
            .map(|game| {
                let chosen = self.world_file_of(game)?;
                let world = match worlds.get(&chosen) {
                    Some(world) => Arc::clone(world),
                    None => {
                        let world = Arc::new(self.read_world(plan.name(), game, chosen.as_deref())?);
                        worlds.insert(chosen, Arc::clone(&world));
                        world
                    }
                };
                Ok(GameStart {
                    instance: game.clone(),
                    world,
                })
            })
            .collect()
    }

    /// The world file `game` starts in, or `None` for the open document: the
    /// one its plan names, and for a server that names none the one the
    /// project builds servers with. The file of the open document is that
    /// document, so a game starts with its unsaved changes.
    fn world_file_of(&self, game: &ResolvedInstance) -> Result<Option<String>, SessionPlanError> {
        let world = match game.world() {
            Some(world) => Some(world.to_owned()),
            None if game.role().is_server() => {
                let manifest = project_manifest(Path::new(self.project_path()))?;
                manifest.and_then(|manifest| manifest.build.server_startup_world)
            }
            None => None,
        };
        let open = self.world_document_path();
        let is_open = |world: &String| normalize_project_relative_path(world).is_ok_and(|world| open == Some(&world));
        Ok(world.filter(|world| !is_open(world)))
    }

    /// The world in the file `world`, or in the open document.
    fn read_world(
        &self,
        plan: &str,
        game: &ResolvedInstance,
        world: Option<&str>,
    ) -> Result<NodeFile, SessionPlanError> {
        let Some(world) = world else {
            if !self.has_world() {
                return Err(SessionPlanError::NoOpenWorld);
            }
            return self
                .to_node_file()
                .map_err(|source| SessionPlanError::SerializeOpenWorld(Box::new(source)));
        };
        load_project_world_file(Path::new(self.project_path()), world)
            .map(|(_, world)| world)
            .map_err(|source| SessionPlanError::World {
                plan: plan.to_owned(),
                instance: game.name().to_owned(),
                world: world.to_owned(),
                source: Box::new(source),
            })
    }
}

/// What Play starts without a plan of the project: one client with a window.
fn client_plan() -> PlayPlan {
    PlayPlan {
        instances: vec![InstanceSpec {
            name: "client".to_owned(),
            count: 1,
            role: RuntimeRole::Client,
            target: InstanceTarget::Native,
            world: None,
            view: None,
            essential: true,
            launch: BTreeMap::new(),
        }],
    }
}

/// The editor's plan, then those of the project at `project_root`, then the
/// presets of the packages it enables. A name two of them use belongs to the
/// first.
fn offered_plans(project_root: &Path) -> Result<Vec<OfferedPlan>, SessionPlanError> {
    let mut plans = vec![OfferedPlan::Client];
    let Some(manifest) = project_manifest(project_root)? else {
        return Ok(plans);
    };
    let packages = manifest.resolve_engine_packages().map_err(unreadable_manifest)?;
    plans.extend(
        manifest
            .plans
            .into_iter()
            .map(|(name, plan)| OfferedPlan::Project { name, plan }),
    );
    for preset in crate::package::play_presets() {
        if packages.contains(preset.package) && !plans.iter().any(|plan| plan.name() == preset.name) {
            plans.push(OfferedPlan::Preset(preset));
        }
    }
    Ok(plans)
}

fn named(plans: &[OfferedPlan]) -> Vec<(String, PlayPlanSource)> {
    plans
        .iter()
        .map(|plan| (plan.name().to_owned(), plan.source()))
        .collect()
}

/// The plans the project at `project_root` has beside the editor's own.
pub(in crate::session) fn project_plan_names(project_root: &Path) -> ProjectPlanNames {
    let mut plans = named(&offered_plans(project_root).map_err(|error| error.to_string())?);
    plans.retain(|(_, source)| *source != PlayPlanSource::Editor);
    Ok(plans)
}

/// The manifest of the project at `project_root`. There is none without an
/// `<name>.acaprj`.
fn project_manifest(project_root: &Path) -> Result<Option<ProjectManifest>, SessionPlanError> {
    if project_root.as_os_str().is_empty() {
        return Ok(None);
    }
    match ProjectManifest::load(project_root) {
        Ok(manifest) => Ok(Some(manifest)),
        Err(ManifestError::NotFound(_)) => Ok(None),
        Err(error) => Err(unreadable_manifest(error)),
    }
}

fn unreadable_manifest(error: ManifestError) -> SessionPlanError {
    SessionPlanError::Manifest(Box::new(error))
}

fn find_plan(plans: Vec<OfferedPlan>, name: &str) -> Result<OfferedPlan, SessionPlanError> {
    let names = plans.iter().map(|plan| plan.name().to_owned()).collect();
    plans
        .into_iter()
        .find(|plan| plan.name() == name)
        .ok_or_else(|| SessionPlanError::UnknownPlan {
            plan: name.to_owned(),
            plans: names,
        })
}

fn check_limits(preset: &PlayPreset, counts: PresetCounts<Option<u16>>) -> Result<(), SessionPlanError> {
    let kinds = [
        ("servers", counts.servers, preset.counts.servers.limit),
        ("clients", counts.clients, preset.counts.clients.limit),
        ("bots", counts.bots, preset.counts.bots.limit),
    ];
    for (kind, count, limit) in kinds {
        if let Some(count) = count.filter(|count| *count > limit) {
            return Err(SessionPlanError::AboveLimit {
                plan: preset.name.to_owned(),
                kind,
                count,
                limit,
            });
        }
    }
    Ok(())
}

/// Refuse a game Play cannot run.
fn check_game(plan: &str, game: &ResolvedInstance) -> Result<(), SessionPlanError> {
    let plan = || plan.to_owned();
    let instance = || game.name().to_owned();
    if game.target() == InstanceTarget::Web {
        return Err(SessionPlanError::WebInstance {
            plan: plan(),
            instance: instance(),
        });
    }
    let (values, references) = read_launch_values(game, &BTreeMap::new());
    if values.contains_key(WORLD_STARTUP) {
        return Err(SessionPlanError::WorldLaunchValue {
            plan: plan(),
            instance: instance(),
        });
    }
    match references
        .into_iter()
        .find(|reference| reference.source == ReferenceSource::Session)
    {
        Some(reference) => Err(SessionPlanError::SessionValue {
            plan: plan(),
            instance: instance(),
            key: reference.key,
        }),
        None => Ok(()),
    }
}
