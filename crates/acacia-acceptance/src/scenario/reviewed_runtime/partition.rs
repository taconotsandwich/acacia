use acacia_node::{NodeFile, parse_node_file, read_node_file};

use crate::{
    AcceptanceWorld, ClockControl, FixtureIdentity, FixtureWorkspace, RandomnessControl,
    RuntimeNode3dProjection, RuntimeNodeFileProjection, RuntimePlayAdapter,
    project_complete_node_file, project_named_3d_node,
};

use super::{FALLING_BODY, WORLD_PATH, require_frame};

#[derive(Clone, Debug)]
pub(super) struct PartitionResult {
    authored: RuntimeNode3dProjection,
    contiguous_frame: u64,
    contiguous_node: RuntimeNode3dProjection,
    contiguous_world: RuntimeNodeFileProjection,
    partitioned_frame: u64,
    partitioned_node: RuntimeNode3dProjection,
    partitioned_world: RuntimeNodeFileProjection,
}

impl PartitionResult {
    pub(super) fn validate_equal_frame_sixty_projection(&self) -> Result<(), String> {
        require_frame(self.contiguous_frame, 60)?;
        require_frame(self.partitioned_frame, 60)?;
        if self.contiguous_world != self.partitioned_world {
            return Err(
                "single-60-frame and partitioned-30-plus-30 public projections differ".to_owned(),
            );
        }
        Ok(())
    }

    pub(super) fn non_authored_transform_count(&self) -> u64 {
        [&self.contiguous_node, &self.partitioned_node]
            .into_iter()
            .filter(|projection| projection.transform() != self.authored.transform())
            .count() as u64
    }
}

pub(super) fn observe(
    world: &mut AcceptanceWorld,
    authored: &NodeFile,
) -> Result<PartitionResult, String> {
    let identity = world
        .reviewed_runtime
        .source_identity
        .clone()
        .ok_or_else(|| "frame-partition fixture identity is absent".to_owned())?;
    let authored_node = project_named_3d_node(authored, FALLING_BODY)?;
    let contiguous_root = world
        .scope
        .fixture()
        .ok_or_else(|| "frame-partition primary fixture is absent".to_owned())?
        .scenario_root()
        .to_owned();

    require_frame(
        world
            .scope
            .runtime_play_mut()?
            .enter(authored)
            .map_err(|error| error.to_string())?
            .frame,
        0,
    )?;
    let contiguous_frame = world
        .scope
        .runtime_play_mut()?
        .step(60)
        .map_err(|error| error.to_string())?
        .frame;
    let contiguous_snapshot = world
        .scope
        .runtime_play()?
        .snapshot()
        .map_err(|error| error.to_string())?;
    world
        .scope
        .runtime_play_mut()?
        .exit()
        .map_err(|error| error.to_string())?;

    let clock = world.scope.plan().metadata().clock;
    let randomness = world.scope.plan().metadata().randomness;
    let partitioned = observe_independent_partition(&identity, clock, randomness)?;
    if contiguous_root == partitioned.scenario_root {
        return Err("frame partitions reused one scenario workspace".to_owned());
    }
    identity
        .validate_current_source()
        .map_err(|error| error.to_string())?;

    world.frame = contiguous_frame;
    world.snapshot = Some(contiguous_snapshot.clone());
    Ok(PartitionResult {
        authored: authored_node,
        contiguous_frame,
        contiguous_node: project_named_3d_node(&contiguous_snapshot, FALLING_BODY)?,
        contiguous_world: project_complete_node_file(&contiguous_snapshot)?,
        partitioned_frame: partitioned.frame,
        partitioned_node: project_named_3d_node(&partitioned.snapshot, FALLING_BODY)?,
        partitioned_world: project_complete_node_file(&partitioned.snapshot)?,
    })
}

#[derive(Debug)]
struct IndependentPartition {
    scenario_root: std::path::PathBuf,
    frame: u64,
    snapshot: NodeFile,
}

fn observe_independent_partition(
    identity: &FixtureIdentity,
    clock: ClockControl,
    randomness: RandomnessControl,
) -> Result<IndependentPartition, String> {
    let workspace =
        FixtureWorkspace::copy_from_identity(identity).map_err(|error| error.to_string())?;
    let scenario_root = workspace.scenario_root().to_owned();
    let authored = parse_node_file(
        &read_node_file(&workspace.working_root().join(WORLD_PATH))
            .map_err(|error| format!("read independent partition world: {error}"))?,
    )
    .map_err(|error| format!("parse independent partition world: {error}"))?;
    let mut adapter = RuntimePlayAdapter::install(
        clock,
        randomness,
        workspace.working_root(),
        workspace.scenario_root(),
    )?;
    let mut active = false;
    let execution = (|| {
        let entered = adapter
            .enter(&authored)
            .map_err(|error| error.to_string())?;
        active = true;
        require_frame(entered.frame, 0)?;
        require_frame(
            adapter.step(30).map_err(|error| error.to_string())?.frame,
            30,
        )?;
        let frame = adapter.step(30).map_err(|error| error.to_string())?.frame;
        let snapshot = adapter.snapshot().map_err(|error| error.to_string())?;
        Ok(IndependentPartition {
            scenario_root,
            frame,
            snapshot,
        })
    })();
    let exit = if active {
        adapter.exit().map_err(|error| error.to_string())
    } else {
        Ok(())
    };
    drop(adapter);
    let removal = workspace.remove().map_err(|error| error.to_string());
    match (execution, exit, removal) {
        (Ok(observation), Ok(()), Ok(())) => Ok(observation),
        (Err(error), Ok(()), Ok(())) | (Ok(_), Err(error), Ok(())) => Err(error),
        (Ok(_), Ok(()), Err(error)) => Err(error),
        (execution, exit, removal) => Err(format!(
            "independent frame-partition execution={execution:?}; exit={exit:?}; removal={removal:?}"
        )),
    }
}
