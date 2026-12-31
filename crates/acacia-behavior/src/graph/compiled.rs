use super::GraphSource;
use crate::{AbortPolicy, BtNodeKind, LayerStatus, LeafKind, ParallelPolicy, RootCompletion};

macro_rules! index_id {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
        pub struct $name(u32);

        impl $name {
            pub(crate) fn from_index(index: usize) -> Self {
                Self(u32::try_from(index).expect("behavior graph index exceeds u32"))
            }

            pub const fn value(self) -> usize {
                self.0 as usize
            }
        }
    };
}

index_id!(RegionId);
index_id!(StateId);
index_id!(LeafId);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LeafRequirement {
    pub(crate) name: String,
    pub(crate) kind: LeafKind,
    pub(crate) config: Option<Box<[u8]>>,
}

impl LeafRequirement {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn kind(&self) -> LeafKind {
        self.kind
    }

    /// The node's typed configuration. The runtime carries these bytes without reading them: only
    /// the managed binding that owns the task type can validate them.
    pub fn config(&self) -> Option<&[u8]> {
        self.config.as_deref()
    }
}

#[derive(Clone, Debug)]
pub struct BehaviorGraph {
    pub(crate) root_completion: RootCompletion,
    pub(crate) target_brain: Option<String>,
    pub(crate) root_region: RegionId,
    pub(crate) regions: Vec<Region>,
    pub(crate) required_leaves: Vec<LeafRequirement>,
    pub(crate) source: Option<GraphSource>,
}

impl acacia_core::Resource for BehaviorGraph {}

/// A compiled graph is the data asset the managed `BehaviorGraphAsset` loads.
impl acacia_core::Asset for BehaviorGraph {
    const TYPE_NAME: &'static str = "acacia.behavior.behaviorgraph";
}

impl BehaviorGraph {
    pub(crate) fn source(&self) -> Option<&GraphSource> {
        self.source.as_ref()
    }

    pub(crate) fn root_completion(&self) -> RootCompletion {
        self.root_completion
    }

    pub fn target_brain(&self) -> Option<&str> {
        self.target_brain.as_deref()
    }

    pub(crate) fn root_region(&self) -> RegionId {
        self.root_region
    }

    pub(crate) fn regions(&self) -> &[Region] {
        &self.regions
    }

    pub(crate) fn region(&self, id: RegionId) -> &Region {
        &self.regions[id.value()]
    }

    pub(crate) fn region_id(&self, name: &str) -> Option<RegionId> {
        self.regions
            .iter()
            .position(|region| region.name == name)
            .map(RegionId::from_index)
    }

    pub(crate) fn required_leaves(&self) -> &[LeafRequirement] {
        &self.required_leaves
    }
}

#[derive(Clone, Debug)]
pub struct Region {
    pub(crate) name: String,
    pub(crate) body: RegionBody,
}

impl Region {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn body(&self) -> &RegionBody {
        &self.body
    }
}

#[derive(Clone, Debug)]
pub enum RegionBody {
    Fsm(FsmRegion),
    BehaviorTree(BtNode),
}

#[derive(Clone, Debug)]
pub struct FsmRegion {
    pub(crate) initial_state: StateId,
    pub(crate) states: Vec<FsmState>,
    pub(crate) transitions: Vec<FsmTransition>,
}

impl FsmRegion {
    pub fn initial_state(&self) -> StateId {
        self.initial_state
    }

    pub fn states(&self) -> &[FsmState] {
        &self.states
    }

    pub fn state(&self, id: StateId) -> &FsmState {
        &self.states[id.value()]
    }

    pub fn state_id(&self, name: &str) -> Option<StateId> {
        self.states
            .iter()
            .position(|state| state.name == name)
            .map(StateId::from_index)
    }

    pub fn transitions(&self) -> &[FsmTransition] {
        &self.transitions
    }
}

#[derive(Clone, Debug)]
pub struct FsmState {
    pub(crate) name: String,
    pub(crate) on_enter: Vec<LeafId>,
    pub(crate) on_update: Vec<LeafId>,
    pub(crate) on_exit: Vec<LeafId>,
    pub(crate) body: Option<RegionId>,
    pub(crate) terminal: Option<LayerStatus>,
}

impl FsmState {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn on_enter(&self) -> &[LeafId] {
        &self.on_enter
    }

    pub fn on_update(&self) -> &[LeafId] {
        &self.on_update
    }

    pub fn on_exit(&self) -> &[LeafId] {
        &self.on_exit
    }

    pub fn body(&self) -> Option<RegionId> {
        self.body
    }

    pub fn terminal(&self) -> Option<LayerStatus> {
        self.terminal
    }
}

#[derive(Clone, Debug)]
pub struct FsmTransition {
    pub(crate) from: Option<StateId>,
    pub(crate) to: StateId,
    pub(crate) priority: i32,
    pub(crate) delay: f32,
    pub(crate) condition: Option<LeafId>,
    pub(crate) guard: Option<LeafId>,
    pub(crate) on_status: Option<LayerStatus>,
}

impl FsmTransition {
    pub fn from(&self) -> Option<StateId> {
        self.from
    }

    pub fn to(&self) -> StateId {
        self.to
    }

    pub fn priority(&self) -> i32 {
        self.priority
    }

    pub fn delay(&self) -> f32 {
        self.delay
    }

    pub fn condition(&self) -> Option<LeafId> {
        self.condition
    }

    pub fn guard(&self) -> Option<LeafId> {
        self.guard
    }

    pub fn on_status(&self) -> Option<LayerStatus> {
        self.on_status
    }
}

#[derive(Clone, Debug)]
pub struct BtNode {
    pub(crate) kind: BtNodeKind,
    pub(crate) children: Vec<BtNode>,
    pub(crate) leaf: Option<LeafId>,
    pub(crate) region: Option<RegionId>,
    pub(crate) parallel_policy: ParallelPolicy,
    pub(crate) abort_policy: AbortPolicy,
    pub(crate) repeat_count: i32,
    pub(crate) seconds: f32,
}

impl BtNode {
    pub fn kind(&self) -> BtNodeKind {
        self.kind
    }

    pub fn children(&self) -> &[BtNode] {
        &self.children
    }

    pub(crate) fn leaf_name(&self) -> Option<LeafId> {
        self.leaf
    }

    pub(crate) fn region(&self) -> Option<RegionId> {
        self.region
    }

    pub fn parallel_policy(&self) -> ParallelPolicy {
        self.parallel_policy
    }

    pub fn abort_policy(&self) -> AbortPolicy {
        self.abort_policy
    }

    pub fn repeat_count(&self) -> i32 {
        self.repeat_count
    }

    pub fn seconds(&self) -> f32 {
        self.seconds
    }
}
