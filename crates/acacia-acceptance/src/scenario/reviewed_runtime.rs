use std::collections::BTreeSet;

use acacia_node::{NodeFile, parse_node_file, read_node_file};

use crate::{
    AcceptanceWorld, FixtureIdentity, FixtureWorkspace, ObservationId, ObservedObservation,
    RuntimeNode3dProjection, RuntimeNodeFileProjection, RuntimeWorldRootsProjection,
    project_complete_node_file, project_named_3d_node, project_world_roots,
};

mod observations;
mod partition;

use partition::PartitionResult;

const WORLD_PATH: &str = "assets/worlds/main.acacia";
const FALLING_BODY: &str = "FallingBody";
const ZERO_GRAVITY_BODY: &str = "ZeroGravityBody";
const EXPECTED_RUNTIME_WORLD: &str = r#"
[node_file]
id = "3eab85aa-baf0-48e5-95ad-65d7f8816ed7"
name = "main"
format_version = 1

[[node]]
id = "0c1ce500-786f-49e8-b572-728ac98b2c3f"
name = "Root"
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RuntimeScenario {
    Smoke,
    Reset,
    Lifecycle,
    FramePartition,
    ZeroGravity,
}

impl RuntimeScenario {
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "runtime-play-smoke-001" => Ok(Self::Smoke),
            "runtime-play-reset-001" => Ok(Self::Reset),
            "runtime-play-lifecycle-001" => Ok(Self::Lifecycle),
            "runtime-physics-frame-partition-001" => Ok(Self::FramePartition),
            "runtime-physics-zero-gravity-001" => Ok(Self::ZeroGravity),
            other => Err(format!(
                "reviewed runtime-play binding does not own scenario `{other}`"
            )),
        }
    }

    const fn expected_given_count(self) -> u8 {
        match self {
            Self::Lifecycle | Self::FramePartition => 1,
            Self::Smoke | Self::Reset | Self::ZeroGravity => 2,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum LifecycleState {
    Inactive,
    Active(u64),
}

#[derive(Clone, Debug)]
enum RuntimeResult {
    Smoke(RuntimeWorldRootsProjection),
    Reset {
        fresh_frame: u64,
        authored: RuntimeNode3dProjection,
        prior: RuntimeNode3dProjection,
        fresh: RuntimeNode3dProjection,
    },
    Lifecycle {
        sequence: Vec<LifecycleState>,
        frame_three: RuntimeNodeFileProjection,
    },
    FramePartition(PartitionResult),
    ZeroGravity {
        authored: RuntimeNode3dProjection,
        runtime: RuntimeNode3dProjection,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReviewedRuntimeAssertion {
    SmokeProjection,
    FixtureUnchanged,
    ResetFrame,
    ResetProjection,
    ResetPriorAbsent,
    LifecycleSequence,
    LifecycleFrameThree,
    FramePartitionProjection,
    FramePartitionNonVacuous,
    ZeroGravityTransform,
}

#[derive(Debug, Default)]
pub(crate) struct ReviewedRuntimeDriver {
    scenario: Option<RuntimeScenario>,
    source_identity: Option<FixtureIdentity>,
    given_count: u8,
    reset_precondition: Option<(RuntimeNode3dProjection, RuntimeNode3dProjection)>,
    result: Option<RuntimeResult>,
    recorded: BTreeSet<String>,
}

impl AcceptanceWorld {
    pub fn prepare_reviewed_runtime_given(&mut self) -> Result<(), String> {
        if self.reviewed_runtime.scenario.is_none() {
            self.install_reviewed_runtime_fixture()?;
        }
        let scenario = self
            .reviewed_runtime
            .scenario
            .ok_or_else(|| "reviewed runtime scenario was not installed".to_owned())?;
        self.reviewed_runtime.given_count = self
            .reviewed_runtime
            .given_count
            .checked_add(1)
            .ok_or_else(|| "reviewed runtime Given count overflowed".to_owned())?;
        if self.reviewed_runtime.given_count > scenario.expected_given_count() {
            return Err(format!(
                "scenario `{}` received more reviewed Given steps than its closed contract",
                self.scope.plan().scenario_id()
            ));
        }

        match (scenario, self.reviewed_runtime.given_count) {
            (RuntimeScenario::Smoke, 2) => validate_core_projection(self.authored_world()?)?,
            (RuntimeScenario::Reset, 1) => {
                project_named_3d_node(self.authored_world()?, FALLING_BODY)?;
            }
            (RuntimeScenario::Reset, 2) => self.advance_reset_precondition()?,
            (RuntimeScenario::Lifecycle, 1) => {
                validate_core_projection(self.authored_world()?)?;
                reviewed_runtime_projection()?;
            }
            (RuntimeScenario::FramePartition, 1) => {
                project_named_3d_node(self.authored_world()?, FALLING_BODY)?;
            }
            (RuntimeScenario::ZeroGravity, 1) => {
                validate_zero_gravity_fixture(self.authored_world()?)?;
            }
            (RuntimeScenario::ZeroGravity, 2) => {
                project_named_3d_node(self.authored_world()?, ZERO_GRAVITY_BODY)?;
            }
            _ => {}
        }
        Ok(())
    }

    pub fn execute_reviewed_runtime_when(&mut self) -> Result<(), String> {
        let scenario = self
            .reviewed_runtime
            .scenario
            .ok_or_else(|| "reviewed runtime When ran before Given".to_owned())?;
        if self.reviewed_runtime.given_count != scenario.expected_given_count() {
            return Err(format!(
                "scenario `{}` executed after {} Given steps; expected {}",
                self.scope.plan().scenario_id(),
                self.reviewed_runtime.given_count,
                scenario.expected_given_count()
            ));
        }
        if self.reviewed_runtime.result.is_some() {
            return Err("reviewed runtime When executed more than once".to_owned());
        }

        let authored = self.authored_world()?.clone();
        let result = match scenario {
            RuntimeScenario::Smoke => {
                require_frame(
                    self.scope
                        .runtime_play_mut()?
                        .enter(&authored)
                        .map_err(|error| error.to_string())?
                        .frame,
                    0,
                )?;
                require_frame(
                    self.scope
                        .runtime_play_mut()?
                        .step(5)
                        .map_err(|error| error.to_string())?
                        .frame,
                    5,
                )?;
                let snapshot = self
                    .scope
                    .runtime_play()?
                    .snapshot()
                    .map_err(|error| error.to_string())?;
                self.frame = 5;
                self.snapshot = Some(snapshot.clone());
                RuntimeResult::Smoke(project_world_roots(&snapshot))
            }
            RuntimeScenario::Reset => {
                let (authored_projection, prior) = self
                    .reviewed_runtime
                    .reset_precondition
                    .take()
                    .ok_or_else(|| "reviewed reset precondition was not captured".to_owned())?;
                self.scope
                    .runtime_play_mut()?
                    .exit()
                    .map_err(|error| error.to_string())?;
                let entered = self
                    .scope
                    .runtime_play_mut()?
                    .enter(&authored)
                    .map_err(|error| error.to_string())?;
                require_frame(entered.frame, 0)?;
                let snapshot = self
                    .scope
                    .runtime_play()?
                    .snapshot()
                    .map_err(|error| error.to_string())?;
                let fresh = project_named_3d_node(&snapshot, FALLING_BODY)?;
                self.frame = 0;
                self.snapshot = Some(snapshot);
                RuntimeResult::Reset {
                    fresh_frame: entered.frame,
                    authored: authored_projection,
                    prior,
                    fresh,
                }
            }
            RuntimeScenario::Lifecycle => {
                let mut sequence = vec![LifecycleState::Inactive];
                let entered = self
                    .scope
                    .runtime_play_mut()?
                    .enter(&authored)
                    .map_err(|error| error.to_string())?;
                sequence.push(LifecycleState::Active(entered.frame));
                require_frame(entered.frame, 0)?;
                let frame_zero = self
                    .scope
                    .runtime_play()?
                    .snapshot()
                    .map_err(|error| error.to_string())?;
                require_projection(&frame_zero, &reviewed_runtime_projection()?)?;
                let stepped = self
                    .scope
                    .runtime_play_mut()?
                    .step(3)
                    .map_err(|error| error.to_string())?;
                sequence.push(LifecycleState::Active(stepped.frame));
                require_frame(stepped.frame, 3)?;
                let frame_three_world = self
                    .scope
                    .runtime_play()?
                    .snapshot()
                    .map_err(|error| error.to_string())?;
                let frame_three = project_complete_node_file(&frame_three_world)?;
                self.scope
                    .runtime_play_mut()?
                    .exit()
                    .map_err(|error| error.to_string())?;
                sequence.push(LifecycleState::Inactive);
                self.frame = 3;
                self.snapshot = Some(frame_three_world);
                RuntimeResult::Lifecycle {
                    sequence,
                    frame_three,
                }
            }
            RuntimeScenario::FramePartition => {
                RuntimeResult::FramePartition(partition::observe(self, &authored)?)
            }
            RuntimeScenario::ZeroGravity => {
                let authored_projection = project_named_3d_node(&authored, ZERO_GRAVITY_BODY)?;
                require_frame(
                    self.scope
                        .runtime_play_mut()?
                        .enter(&authored)
                        .map_err(|error| error.to_string())?
                        .frame,
                    0,
                )?;
                require_frame(
                    self.scope
                        .runtime_play_mut()?
                        .step(60)
                        .map_err(|error| error.to_string())?
                        .frame,
                    60,
                )?;
                let snapshot = self
                    .scope
                    .runtime_play()?
                    .snapshot()
                    .map_err(|error| error.to_string())?;
                let runtime = project_named_3d_node(&snapshot, ZERO_GRAVITY_BODY)?;
                self.frame = 60;
                self.snapshot = Some(snapshot);
                RuntimeResult::ZeroGravity {
                    authored: authored_projection,
                    runtime,
                }
            }
        };
        self.reviewed_runtime.result = Some(result);
        Ok(())
    }

    pub fn record_reviewed_runtime_then(
        &mut self,
        assertion: ReviewedRuntimeAssertion,
    ) -> Result<(), String> {
        let observations = self.reviewed_runtime_observations(assertion)?;
        for (id, unit, value) in observations {
            if !self.reviewed_runtime.recorded.insert(id.to_owned()) {
                return Err(format!(
                    "reviewed runtime observation `{id}` was recorded more than once"
                ));
            }
            self.scope.record_observation(ObservedObservation::new(
                ObservationId::parse(id).map_err(|error| error.to_string())?,
                unit,
                value,
            ))?;
        }
        Ok(())
    }

    fn install_reviewed_runtime_fixture(&mut self) -> Result<(), String> {
        let scenario = RuntimeScenario::parse(self.scope.plan().scenario_id().as_str())?;
        let identity = self
            .scope
            .plan()
            .optional_fixture()
            .cloned()
            .ok_or_else(|| {
                format!(
                    "scenario `{}` has no reviewed fixture input authority",
                    self.scope.plan().scenario_id()
                )
            })?;
        let workspace =
            FixtureWorkspace::copy_from_identity(&identity).map_err(|error| error.to_string())?;
        self.scope.install_fixture(workspace)?;
        let world_path = self
            .scope
            .fixture()
            .ok_or_else(|| "reviewed runtime fixture was not installed".to_owned())?
            .working_root()
            .join(WORLD_PATH);
        let world = parse_node_file(
            &read_node_file(&world_path)
                .map_err(|error| format!("read reviewed runtime world: {error}"))?,
        )
        .map_err(|error| format!("parse reviewed runtime world: {error}"))?;
        self.world = Some(world);
        self.reviewed_runtime.scenario = Some(scenario);
        self.reviewed_runtime.source_identity = Some(identity);
        Ok(())
    }

    fn advance_reset_precondition(&mut self) -> Result<(), String> {
        let authored = self.authored_world()?.clone();
        let authored_projection = project_named_3d_node(&authored, FALLING_BODY)?;
        require_frame(
            self.scope
                .runtime_play_mut()?
                .enter(&authored)
                .map_err(|error| error.to_string())?
                .frame,
            0,
        )?;
        require_frame(
            self.scope
                .runtime_play_mut()?
                .step(60)
                .map_err(|error| error.to_string())?
                .frame,
            60,
        )?;
        let snapshot = self
            .scope
            .runtime_play()?
            .snapshot()
            .map_err(|error| error.to_string())?;
        let prior = project_named_3d_node(&snapshot, FALLING_BODY)?;
        if prior.transform().position_bits() == authored_projection.transform().position_bits() {
            return Err(
                "frame-60 FallingBody position equals authored position; reset would be vacuous"
                    .to_owned(),
            );
        }
        self.reviewed_runtime.reset_precondition = Some((authored_projection, prior));
        self.frame = 60;
        self.snapshot = Some(snapshot);
        Ok(())
    }

    fn authored_world(&self) -> Result<&NodeFile, String> {
        self.world
            .as_ref()
            .ok_or_else(|| "reviewed runtime authored world is not prepared".to_owned())
    }
}

fn require_frame(actual: u64, expected: u64) -> Result<(), String> {
    if actual == expected {
        Ok(())
    } else {
        Err(format!(
            "runtime-play adapter reported frame {actual}; expected {expected}"
        ))
    }
}

fn reviewed_runtime_projection() -> Result<RuntimeNodeFileProjection, String> {
    let world = parse_node_file(EXPECTED_RUNTIME_WORLD)
        .map_err(|error| format!("parse reviewed runtime projection: {error}"))?;
    project_complete_node_file(&world)
}

fn require_projection(
    world: &NodeFile,
    expected: &RuntimeNodeFileProjection,
) -> Result<(), String> {
    let actual = project_complete_node_file(world)?;
    if &actual == expected {
        Ok(())
    } else {
        Err("runtime public projection differs from reviewed projection".to_owned())
    }
}

fn validate_core_projection(world: &NodeFile) -> Result<(), String> {
    validate_core_root_projection(&project_world_roots(world))
}

fn validate_core_root_projection(projection: &RuntimeWorldRootsProjection) -> Result<(), String> {
    let [root] = projection.roots() else {
        return Err(format!(
            "reviewed core projection has {} roots rather than one",
            projection.roots().len()
        ));
    };
    if projection.world_name() != "main"
        || root.source_index() != 0
        || root.name() != "Root"
        || root.dimension() != "3d"
    {
        return Err(format!(
            "reviewed core projection differs: world={}, root={root:?}",
            projection.world_name()
        ));
    }
    Ok(())
}

fn validate_zero_gravity_fixture(world: &NodeFile) -> Result<(), String> {
    let projection = project_named_3d_node(world, ZERO_GRAVITY_BODY)?;
    if projection.transform().position_bits()
        != [2.0_f32.to_bits(), 10.0_f32.to_bits(), (-3.0_f32).to_bits()]
        || projection.transform().rotation_bits()
            != [
                0.0_f32.to_bits(),
                1.0_f32.to_bits(),
                0.0_f32.to_bits(),
                0.0_f32.to_bits(),
            ]
        || projection.transform().scale_bits()
            != [1.25_f32.to_bits(), 0.75_f32.to_bits(), 2.0_f32.to_bits()]
    {
        return Err("zero-gravity authored transform differs from review".to_owned());
    }
    let node = world
        .nodes
        .iter()
        .find(|node| node.name == ZERO_GRAVITY_BODY.into())
        .ok_or_else(|| "zero-gravity fixture has no reviewed body".to_owned())?;
    if !node.scripts.is_empty()
        || node
            .components
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>()
            != ["Collider3D", "Rigidbody3D"]
    {
        return Err(
            "zero-gravity body has an unreviewed script or component motion source".to_owned(),
        );
    }
    Ok(())
}
