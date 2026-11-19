use crate::{BtNodeKind, LeafKind};

use super::binary::{self, RawBtNode, RawFsmRegion, RawGraph, RawRegionBody};
use super::source::RegionSource;
use super::{
    BehaviorGraph, BtNode, FsmRegion, FsmState, FsmTransition, GraphSource, LeafId,
    LeafRequirement, Region, RegionBody, RegionId, StateId,
};

const MAX_REFERENCE_DEPTH: usize = 1024;

#[derive(Debug, Eq, PartialEq, thiserror::Error)]
pub enum GraphError {
    #[error("behavior graph blob has an unexpected magic header")]
    InvalidMagic,
    #[error("unsupported behavior graph blob version {0}; expected v2")]
    UnsupportedVersion(u16),
    #[error("behavior graph blob ended unexpectedly")]
    UnexpectedEnd,
    #[error("behavior graph blob contains trailing bytes")]
    TrailingBytes,
    #[error("behavior graph blob contains invalid UTF-8")]
    InvalidUtf8,
    #[error("behavior graph blob contains invalid presence marker {0}")]
    InvalidPresence(u8),
    #[error("behavior graph blob contains unknown {0} value {1}")]
    UnknownEnum(&'static str, u8),
    #[error("behavior graph blob exceeds the {0} limit")]
    LimitExceeded(&'static str),
    #[error("invalid behavior graph: {0}")]
    InvalidDescriptor(String),
}

impl BehaviorGraph {
    pub fn from_runtime_bytes(bytes: &[u8]) -> Result<Self, GraphError> {
        compile(binary::read(bytes)?)
    }
}

fn compile(raw: RawGraph) -> Result<BehaviorGraph, GraphError> {
    require_name(&raw.root_region, "root region")?;
    if let Some(target) = raw.target_brain.as_deref() {
        require_name(target, "target brain")?;
    }
    validate_region_names(&raw)?;
    let source = compile_source(&raw)?;
    let root_region = raw_region_id(&raw, &raw.root_region)
        .ok_or_else(|| invalid(format!("root region '{}' is not declared", raw.root_region)))?;

    let mut required_leaves = Vec::new();
    let mut regions = Vec::with_capacity(raw.regions.len());
    for raw_region in &raw.regions {
        let body = match &raw_region.body {
            RawRegionBody::Fsm(fsm) => RegionBody::Fsm(compile_fsm(
                &raw,
                &raw_region.name,
                fsm,
                &mut required_leaves,
            )?),
            RawRegionBody::BehaviorTree(root) => RegionBody::BehaviorTree(compile_bt(
                &raw,
                &raw_region.name,
                root,
                &mut required_leaves,
            )?),
        };
        regions.push(Region {
            name: raw_region.name.clone(),
            body,
        });
    }

    let graph = BehaviorGraph {
        root_completion: raw.root_completion,
        target_brain: raw.target_brain,
        root_region,
        regions,
        required_leaves,
        source,
    };
    validate_reference_cycles(&graph)?;
    Ok(graph)
}

/// The table is indexed by region, state and preorder position, so it has to match the shape.
fn compile_source(raw: &RawGraph) -> Result<Option<GraphSource>, GraphError> {
    let Some(source) = &raw.source else {
        return Ok(None);
    };
    if source.regions.len() != raw.regions.len() {
        return Err(invalid(format!(
            "the source table lists {} regions for {}",
            source.regions.len(),
            raw.regions.len()
        )));
    }
    let mut regions = Vec::with_capacity(source.regions.len());
    for (region, table) in raw.regions.iter().zip(&source.regions) {
        let members = match &region.body {
            RawRegionBody::Fsm(fsm) => fsm.states.len(),
            RawRegionBody::BehaviorTree(root) => tree_size(root),
        };
        if table.members.len() != members {
            return Err(invalid(format!(
                "the source table lists {} members of region '{}', which has {members}",
                table.members.len(),
                region.name
            )));
        }
        regions.push(RegionSource {
            region: table.region,
            members: table.members.clone(),
        });
    }
    Ok(Some(GraphSource {
        graph: source.graph,
        revision: source.revision,
        regions,
    }))
}

fn tree_size(node: &RawBtNode) -> usize {
    1 + node.children.iter().map(tree_size).sum::<usize>()
}

fn validate_region_names(raw: &RawGraph) -> Result<(), GraphError> {
    for (index, region) in raw.regions.iter().enumerate() {
        require_name(&region.name, "region")?;
        if raw.regions[..index]
            .iter()
            .any(|candidate| candidate.name == region.name)
        {
            return Err(invalid(format!(
                "region '{}' is declared more than once",
                region.name
            )));
        }
    }
    Ok(())
}

fn compile_fsm(
    graph: &RawGraph,
    region_name: &str,
    raw: &RawFsmRegion,
    leaves: &mut Vec<LeafRequirement>,
) -> Result<FsmRegion, GraphError> {
    if raw.states.is_empty() {
        return Err(invalid(format!("FSM region '{region_name}' has no states")));
    }
    for (index, state) in raw.states.iter().enumerate() {
        require_name(&state.name, "state")?;
        if raw.states[..index]
            .iter()
            .any(|candidate| candidate.name == state.name)
        {
            return Err(invalid(format!(
                "state '{}' is declared more than once in region '{region_name}'",
                state.name
            )));
        }
    }
    let initial_name = raw
        .initial_state
        .as_deref()
        .ok_or_else(|| invalid(format!("FSM region '{region_name}' has no initial state")))?;
    let initial_state = raw_state_id(raw, initial_name).ok_or_else(|| {
        invalid(format!(
            "FSM region '{region_name}' has unknown initial state '{initial_name}'"
        ))
    })?;

    let mut states = Vec::with_capacity(raw.states.len());
    for state in &raw.states {
        let on_enter = compile_actions(&state.on_enter, leaves)?;
        let on_update = compile_actions(&state.on_update, leaves)?;
        let on_exit = compile_actions(&state.on_exit, leaves)?;
        let body = match state.body.as_deref() {
            Some(name) => {
                require_name(name, "state body region")?;
                Some(raw_region_id(graph, name).ok_or_else(|| {
                    invalid(format!(
                        "state '{}' in region '{region_name}' references unknown body region '{name}'",
                        state.name
                    ))
                })?)
            }
            None => None,
        };
        states.push(FsmState {
            name: state.name.clone(),
            on_enter,
            on_update,
            on_exit,
            body,
            terminal: state.terminal,
        });
    }

    let mut transitions = Vec::with_capacity(raw.transitions.len());
    for transition in &raw.transitions {
        require_name(&transition.from, "transition source")?;
        require_name(&transition.to, "transition destination")?;
        require_duration(transition.delay, "transition delay")?;
        let from = if transition.from == "*" {
            None
        } else {
            Some(raw_state_id(raw, &transition.from).ok_or_else(|| {
                invalid(format!(
                    "transition in region '{region_name}' has unknown source state '{}'",
                    transition.from
                ))
            })?)
        };
        let to = raw_state_id(raw, &transition.to).ok_or_else(|| {
            invalid(format!(
                "transition in region '{region_name}' has unknown destination state '{}'",
                transition.to
            ))
        })?;
        let condition =
            compile_optional_leaf(transition.condition.as_deref(), LeafKind::Condition, leaves)?;
        let guard =
            compile_optional_leaf(transition.guard.as_deref(), LeafKind::Condition, leaves)?;
        if transition.on_status.is_some()
            && (condition.is_some() || guard.is_some() || transition.delay != 0.0)
        {
            return Err(invalid(format!(
                "transition '{}' -> '{}' in region '{region_name}' mixes body-status and condition/delay fields",
                transition.from, transition.to
            )));
        }
        transitions.push(FsmTransition {
            from,
            to,
            priority: transition.priority,
            delay: transition.delay,
            condition,
            guard,
            on_status: transition.on_status,
        });
    }

    Ok(FsmRegion {
        initial_state,
        states,
        transitions,
    })
}

fn compile_actions(
    names: &[String],
    leaves: &mut Vec<LeafRequirement>,
) -> Result<Vec<LeafId>, GraphError> {
    names
        .iter()
        .map(|name| compile_leaf(name, LeafKind::Action, None, leaves))
        .collect()
}

fn compile_bt(
    graph: &RawGraph,
    region_name: &str,
    raw: &RawBtNode,
    leaves: &mut Vec<LeafRequirement>,
) -> Result<BtNode, GraphError> {
    require_duration(raw.seconds, "behavior-tree duration")?;
    validate_bt_shape(region_name, raw)?;
    if raw.config.is_some() && raw.kind != BtNodeKind::Task {
        return Err(invalid(format!(
            "{:?} node in region '{region_name}' carries task configuration",
            raw.kind
        )));
    }

    let (leaf, region) = match raw.kind {
        BtNodeKind::Task => (
            Some(compile_leaf(
                required_leaf_name(raw, region_name)?,
                LeafKind::Task,
                raw.config.as_deref(),
                leaves,
            )?),
            None,
        ),
        BtNodeKind::Condition | BtNodeKind::Guard => (
            Some(compile_leaf(
                required_leaf_name(raw, region_name)?,
                LeafKind::Condition,
                None,
                leaves,
            )?),
            None,
        ),
        BtNodeKind::Run => {
            let name = required_leaf_name(raw, region_name)?;
            let id = raw_region_id(graph, name).ok_or_else(|| {
                invalid(format!(
                    "BT region '{region_name}' Run references unknown region '{name}'"
                ))
            })?;
            (None, Some(id))
        }
        _ => (None, None),
    };

    let mut children = Vec::with_capacity(raw.children.len());
    for child in &raw.children {
        children.push(compile_bt(graph, region_name, child, leaves)?);
    }
    Ok(BtNode {
        kind: raw.kind,
        children,
        leaf,
        region,
        parallel_policy: raw.parallel_policy,
        abort_policy: raw.abort_policy,
        repeat_count: raw.repeat_count,
        seconds: raw.seconds,
    })
}

fn validate_bt_shape(region_name: &str, node: &RawBtNode) -> Result<(), GraphError> {
    let child_count = node.children.len();
    match node.kind {
        BtNodeKind::Sequence | BtNodeKind::Selector | BtNodeKind::Parallel => {
            require_min_children(region_name, node.kind, child_count, 1)?;
            require_no_leaf(region_name, node)?;
        }
        BtNodeKind::Invert | BtNodeKind::Cooldown | BtNodeKind::Timeout => {
            require_children(region_name, node.kind, child_count, 1)?;
            require_no_leaf(region_name, node)?;
        }
        BtNodeKind::Repeat => {
            require_children(region_name, node.kind, child_count, 1)?;
            require_no_leaf(region_name, node)?;
            if node.repeat_count < -1 || node.repeat_count == 0 {
                return Err(invalid(format!(
                    "BT region '{region_name}' Repeat count must be -1 or greater than zero"
                )));
            }
        }
        BtNodeKind::Guard => {
            require_children(region_name, node.kind, child_count, 1)?;
            let _ = required_leaf_name(node, region_name)?;
        }
        BtNodeKind::Wait => {
            require_children(region_name, node.kind, child_count, 0)?;
            require_no_leaf(region_name, node)?;
        }
        BtNodeKind::Task | BtNodeKind::Condition | BtNodeKind::Run => {
            require_children(region_name, node.kind, child_count, 0)?;
            let _ = required_leaf_name(node, region_name)?;
        }
    }
    Ok(())
}

fn required_leaf_name<'a>(node: &'a RawBtNode, region: &str) -> Result<&'a str, GraphError> {
    let name = node.leaf_name.as_deref().ok_or_else(|| {
        invalid(format!(
            "BT region '{region}' {:?} has no target",
            node.kind
        ))
    })?;
    require_name(name, "behavior-tree target")?;
    Ok(name)
}

fn require_no_leaf(region: &str, node: &RawBtNode) -> Result<(), GraphError> {
    if node.leaf_name.is_some() {
        return Err(invalid(format!(
            "BT region '{region}' {:?} must not carry a leaf name",
            node.kind
        )));
    }
    Ok(())
}

fn require_children(
    region: &str,
    kind: BtNodeKind,
    actual: usize,
    expected: usize,
) -> Result<(), GraphError> {
    if actual != expected {
        return Err(invalid(format!(
            "BT region '{region}' {kind:?} requires {expected} child node(s)"
        )));
    }
    Ok(())
}

fn require_min_children(
    region: &str,
    kind: BtNodeKind,
    actual: usize,
    minimum: usize,
) -> Result<(), GraphError> {
    if actual < minimum {
        return Err(invalid(format!(
            "BT region '{region}' {kind:?} requires at least {minimum} child node(s)"
        )));
    }
    Ok(())
}

fn compile_optional_leaf(
    name: Option<&str>,
    kind: LeafKind,
    leaves: &mut Vec<LeafRequirement>,
) -> Result<Option<LeafId>, GraphError> {
    name.map(|name| compile_leaf(name, kind, None, leaves))
        .transpose()
}

fn compile_leaf(
    name: &str,
    kind: LeafKind,
    config: Option<&[u8]>,
    leaves: &mut Vec<LeafRequirement>,
) -> Result<LeafId, GraphError> {
    require_name(name, "leaf name")?;
    if let Some(index) = leaves
        .iter()
        .position(|leaf| leaf.name == name && leaf.kind == kind && leaf.config() == config)
    {
        return Ok(LeafId::from_index(index));
    }
    let id = LeafId::from_index(leaves.len());
    leaves.push(LeafRequirement {
        name: name.to_owned(),
        kind,
        config: config.map(Box::from),
    });
    Ok(id)
}

fn raw_region_id(graph: &RawGraph, name: &str) -> Option<RegionId> {
    graph
        .regions
        .iter()
        .position(|region| region.name == name)
        .map(RegionId::from_index)
}

fn raw_state_id(region: &RawFsmRegion, name: &str) -> Option<StateId> {
    region
        .states
        .iter()
        .position(|state| state.name == name)
        .map(StateId::from_index)
}

fn validate_reference_cycles(graph: &BehaviorGraph) -> Result<(), GraphError> {
    let mut marks = vec![0_u8; graph.regions.len()];
    for index in 0..graph.regions.len() {
        visit_region(graph, RegionId::from_index(index), &mut marks, 0)?;
    }
    Ok(())
}

fn visit_region(
    graph: &BehaviorGraph,
    id: RegionId,
    marks: &mut [u8],
    depth: usize,
) -> Result<(), GraphError> {
    if depth >= MAX_REFERENCE_DEPTH {
        return Err(GraphError::LimitExceeded("region reference depth"));
    }
    match marks[id.index()] {
        2 => return Ok(()),
        1 => {
            return Err(invalid(format!(
                "region reference cycle involving '{}'",
                graph.region(id).name
            )));
        }
        _ => {}
    }
    marks[id.index()] = 1;
    let mut references = Vec::new();
    collect_region_references(graph.region(id), &mut references);
    for reference in references {
        visit_region(graph, reference, marks, depth + 1)?;
    }
    marks[id.index()] = 2;
    Ok(())
}

fn collect_region_references(region: &Region, output: &mut Vec<RegionId>) {
    match &region.body {
        RegionBody::Fsm(fsm) => {
            output.extend(fsm.states.iter().filter_map(|state| state.body));
        }
        RegionBody::BehaviorTree(root) => collect_bt_references(root, output),
    }
}

fn collect_bt_references(node: &BtNode, output: &mut Vec<RegionId>) {
    if let Some(region) = node.region {
        output.push(region);
    }
    for child in &node.children {
        collect_bt_references(child, output);
    }
}

fn require_name(value: &str, context: &str) -> Result<(), GraphError> {
    if value.trim().is_empty() {
        return Err(invalid(format!("{context} must not be empty")));
    }
    Ok(())
}

fn require_duration(value: f32, context: &str) -> Result<(), GraphError> {
    if !value.is_finite() || value < 0.0 {
        return Err(invalid(format!("{context} has invalid duration {value}")));
    }
    Ok(())
}

fn invalid(message: impl Into<String>) -> GraphError {
    GraphError::InvalidDescriptor(message.into())
}
