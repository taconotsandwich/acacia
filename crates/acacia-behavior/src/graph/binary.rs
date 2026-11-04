use crate::{AbortPolicy, BtNodeKind, LayerStatus, ParallelPolicy, RegionKind, RootCompletion};

use super::GraphError;

pub(super) const MAGIC: &[u8; 4] = b"ACBG";
pub(super) const BEHAVIOR_GRAPH_V2: u16 = 2;
pub(super) const MAX_BT_DEPTH: usize = 1024;

pub(super) struct RawGraph {
    pub root_completion: RootCompletion,
    pub target_brain: Option<String>,
    pub root_region: String,
    pub regions: Vec<RawRegion>,
    pub source: Option<RawSource>,
}

/// Which authored elements a graph came from, region by region. A graph built in code has none.
pub(super) struct RawSource {
    pub graph: u128,
    pub revision: u64,
    pub regions: Vec<RawRegionSource>,
}

pub(super) struct RawRegionSource {
    pub region: u128,
    /// The states of a state machine in order, or the nodes of a tree in preorder.
    pub members: Vec<u128>,
}

pub(super) struct RawRegion {
    pub name: String,
    pub body: RawRegionBody,
}

pub(super) enum RawRegionBody {
    Fsm(RawFsmRegion),
    BehaviorTree(RawBtNode),
}

pub(super) struct RawFsmRegion {
    pub initial_state: Option<String>,
    pub states: Vec<RawFsmState>,
    pub transitions: Vec<RawFsmTransition>,
}

pub(super) struct RawFsmState {
    pub name: String,
    pub on_enter: Vec<String>,
    pub on_update: Vec<String>,
    pub on_exit: Vec<String>,
    pub body: Option<String>,
    pub terminal: Option<LayerStatus>,
}

pub(super) struct RawFsmTransition {
    pub from: String,
    pub to: String,
    pub priority: i32,
    pub delay: f32,
    pub condition: Option<String>,
    pub guard: Option<String>,
    pub on_status: Option<LayerStatus>,
}

pub(super) struct RawBtNode {
    pub kind: BtNodeKind,
    pub children: Vec<RawBtNode>,
    pub leaf_name: Option<String>,
    pub parallel_policy: ParallelPolicy,
    pub abort_policy: AbortPolicy,
    pub repeat_count: i32,
    pub seconds: f32,
    pub config: Option<Vec<u8>>,
}

pub(super) fn read(bytes: &[u8]) -> Result<RawGraph, GraphError> {
    let mut reader = Reader::new(bytes);
    if reader.read_exact(MAGIC.len())? != MAGIC {
        return Err(GraphError::InvalidMagic);
    }
    let version = reader.read_u16()?;
    if version != BEHAVIOR_GRAPH_V2 {
        return Err(GraphError::UnsupportedVersion(version));
    }
    let root_completion = root_completion(reader.read_u16()?)?;
    let target_brain = reader.read_nullable_string()?;
    let root_region = reader.read_string()?;
    let region_count = reader.read_count("region")?;
    let mut regions = Vec::with_capacity(region_count);
    for _ in 0..region_count {
        regions.push(read_region(&mut reader)?);
    }
    let source = read_source(&mut reader)?;
    Ok(RawGraph {
        root_completion,
        target_brain,
        root_region,
        regions,
        source,
    })
}

/// The one thing that may follow the regions: a section holding the rest of the bytes exactly.
fn read_source(reader: &mut Reader<'_>) -> Result<Option<RawSource>, GraphError> {
    if reader.is_empty() {
        return Ok(None);
    }
    let length = reader.read_u32().map_err(|_| GraphError::TrailingBytes)? as usize;
    if length != reader.remaining() {
        return Err(GraphError::TrailingBytes);
    }
    let graph = reader.read_id()?;
    let revision = reader.read_u64()?;
    let region_count = reader.read_count("source region")?;
    let mut regions = Vec::with_capacity(region_count);
    for _ in 0..region_count {
        let region = reader.read_id()?;
        let member_count = reader.read_count("source member")?;
        let mut members = Vec::with_capacity(member_count);
        for _ in 0..member_count {
            members.push(reader.read_id()?);
        }
        regions.push(RawRegionSource { region, members });
    }
    Ok(Some(RawSource {
        graph,
        revision,
        regions,
    }))
}

fn root_completion(value: u16) -> Result<RootCompletion, GraphError> {
    match value {
        0 => Ok(RootCompletion::Repeat),
        1 => Ok(RootCompletion::Finish),
        _ => Err(GraphError::UnknownEnum(
            "root completion",
            u8::try_from(value).unwrap_or(u8::MAX),
        )),
    }
}

fn read_region(reader: &mut Reader<'_>) -> Result<RawRegion, GraphError> {
    let name = reader.read_string()?;
    let kind = read_region_kind(reader.read_u8()?)?;
    let body = match kind {
        RegionKind::Fsm => {
            let initial_state = reader.read_nullable_string()?;
            let state_count = reader.read_count("state")?;
            let mut states = Vec::with_capacity(state_count);
            for _ in 0..state_count {
                states.push(read_state(reader)?);
            }
            let transition_count = reader.read_count("transition")?;
            let mut transitions = Vec::with_capacity(transition_count);
            for _ in 0..transition_count {
                transitions.push(read_transition(reader)?);
            }
            RawRegionBody::Fsm(RawFsmRegion {
                initial_state,
                states,
                transitions,
            })
        }
        RegionKind::BehaviorTree => RawRegionBody::BehaviorTree(read_bt_node(reader, 0)?),
    };
    Ok(RawRegion { name, body })
}

fn read_state(reader: &mut Reader<'_>) -> Result<RawFsmState, GraphError> {
    Ok(RawFsmState {
        name: reader.read_string()?,
        on_enter: reader.read_string_list()?,
        on_update: reader.read_string_list()?,
        on_exit: reader.read_string_list()?,
        body: reader.read_nullable_string()?,
        terminal: reader.read_nullable_status()?,
    })
}

fn read_transition(reader: &mut Reader<'_>) -> Result<RawFsmTransition, GraphError> {
    Ok(RawFsmTransition {
        from: reader.read_string()?,
        to: reader.read_string()?,
        priority: reader.read_i32()?,
        delay: reader.read_f32()?,
        condition: reader.read_nullable_string()?,
        guard: reader.read_nullable_string()?,
        on_status: reader.read_nullable_status()?,
    })
}

fn read_bt_node(reader: &mut Reader<'_>, depth: usize) -> Result<RawBtNode, GraphError> {
    if depth >= MAX_BT_DEPTH {
        return Err(GraphError::LimitExceeded("behavior-tree depth"));
    }
    let kind = read_bt_kind(reader.read_u8()?)?;
    let leaf_name = reader.read_nullable_string()?;
    let parallel_policy = read_parallel_policy(reader.read_u8()?)?;
    let abort_policy = read_abort_policy(reader.read_u8()?)?;
    let repeat_count = reader.read_i32()?;
    let seconds = reader.read_f32()?;
    let config = reader.read_nullable_bytes()?;
    let child_count = reader.read_count("BT child")?;
    let mut children = Vec::with_capacity(child_count);
    for _ in 0..child_count {
        children.push(read_bt_node(reader, depth + 1)?);
    }
    Ok(RawBtNode {
        kind,
        children,
        leaf_name,
        parallel_policy,
        abort_policy,
        repeat_count,
        seconds,
        config,
    })
}

fn read_region_kind(value: u8) -> Result<RegionKind, GraphError> {
    match value {
        0 => Ok(RegionKind::Fsm),
        1 => Ok(RegionKind::BehaviorTree),
        _ => Err(GraphError::UnknownEnum("region kind", value)),
    }
}

fn read_bt_kind(value: u8) -> Result<BtNodeKind, GraphError> {
    match value {
        0 => Ok(BtNodeKind::Sequence),
        1 => Ok(BtNodeKind::Selector),
        2 => Ok(BtNodeKind::Parallel),
        3 => Ok(BtNodeKind::Invert),
        4 => Ok(BtNodeKind::Repeat),
        5 => Ok(BtNodeKind::Cooldown),
        6 => Ok(BtNodeKind::Timeout),
        7 => Ok(BtNodeKind::Guard),
        8 => Ok(BtNodeKind::Wait),
        9 => Ok(BtNodeKind::Task),
        10 => Ok(BtNodeKind::Condition),
        11 => Ok(BtNodeKind::Run),
        _ => Err(GraphError::UnknownEnum("BT node kind", value)),
    }
}

fn read_parallel_policy(value: u8) -> Result<ParallelPolicy, GraphError> {
    match value {
        0 => Ok(ParallelPolicy::RequireOne),
        1 => Ok(ParallelPolicy::RequireAll),
        _ => Err(GraphError::UnknownEnum("parallel policy", value)),
    }
}

fn read_abort_policy(value: u8) -> Result<AbortPolicy, GraphError> {
    match value {
        0 => Ok(AbortPolicy::None),
        1 => Ok(AbortPolicy::SelfOnly),
        2 => Ok(AbortPolicy::LowerPriority),
        3 => Ok(AbortPolicy::Both),
        _ => Err(GraphError::UnknownEnum("abort policy", value)),
    }
}

fn read_status(value: u8) -> Result<LayerStatus, GraphError> {
    match value {
        0 => Ok(LayerStatus::Running),
        1 => Ok(LayerStatus::Success),
        2 => Ok(LayerStatus::Failure),
        _ => Err(GraphError::UnknownEnum("layer status", value)),
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }

    fn remaining(&self) -> usize {
        self.bytes.len() - self.position
    }

    fn is_empty(&self) -> bool {
        self.position == self.bytes.len()
    }

    fn read_exact(&mut self, length: usize) -> Result<&'a [u8], GraphError> {
        let end = self
            .position
            .checked_add(length)
            .filter(|end| *end <= self.bytes.len())
            .ok_or(GraphError::UnexpectedEnd)?;
        let value = &self.bytes[self.position..end];
        self.position = end;
        Ok(value)
    }

    fn read_u8(&mut self) -> Result<u8, GraphError> {
        Ok(self.read_exact(1)?[0])
    }

    fn read_u16(&mut self) -> Result<u16, GraphError> {
        Ok(u16::from_le_bytes(self.read_exact(2)?.try_into().unwrap()))
    }

    fn read_u32(&mut self) -> Result<u32, GraphError> {
        Ok(u32::from_le_bytes(self.read_exact(4)?.try_into().unwrap()))
    }

    fn read_i32(&mut self) -> Result<i32, GraphError> {
        Ok(i32::from_le_bytes(self.read_exact(4)?.try_into().unwrap()))
    }

    fn read_f32(&mut self) -> Result<f32, GraphError> {
        Ok(f32::from_le_bytes(self.read_exact(4)?.try_into().unwrap()))
    }

    fn read_u64(&mut self) -> Result<u64, GraphError> {
        Ok(u64::from_le_bytes(self.read_exact(8)?.try_into().unwrap()))
    }

    fn read_id(&mut self) -> Result<u128, GraphError> {
        Ok(u128::from_be_bytes(
            self.read_exact(16)?.try_into().unwrap(),
        ))
    }

    fn read_count(&mut self, label: &'static str) -> Result<usize, GraphError> {
        let count = self.read_u32()? as usize;
        if count > self.remaining() {
            return Err(GraphError::LimitExceeded(label));
        }
        Ok(count)
    }

    fn read_string(&mut self) -> Result<String, GraphError> {
        let length = self.read_u32()? as usize;
        let bytes = self.read_exact(length)?;
        std::str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|_| GraphError::InvalidUtf8)
    }

    fn read_nullable_string(&mut self) -> Result<Option<String>, GraphError> {
        match self.read_u8()? {
            0 => Ok(None),
            1 => self.read_string().map(Some),
            value => Err(GraphError::InvalidPresence(value)),
        }
    }

    fn read_nullable_bytes(&mut self) -> Result<Option<Vec<u8>>, GraphError> {
        match self.read_u8()? {
            0 => Ok(None),
            1 => {
                let length = self.read_u32()? as usize;
                self.read_exact(length).map(|bytes| Some(bytes.to_vec()))
            }
            value => Err(GraphError::InvalidPresence(value)),
        }
    }

    fn read_nullable_status(&mut self) -> Result<Option<LayerStatus>, GraphError> {
        match self.read_u8()? {
            0 => Ok(None),
            1 => read_status(self.read_u8()?).map(Some),
            value => Err(GraphError::InvalidPresence(value)),
        }
    }

    fn read_string_list(&mut self) -> Result<Vec<String>, GraphError> {
        let count = self.read_count("string")?;
        let mut values = Vec::with_capacity(count);
        for _ in 0..count {
            values.push(self.read_string()?);
        }
        Ok(values)
    }
}
