use acacia_graph::{DescriptorRef, descriptor};

pub const BEHAVIOR_GRAPH_DOMAIN_KEY: &str = "acacia.behavior";
pub const BEHAVIOR_GRAPH_DOMAIN_VERSION: u32 = 1;
pub const BEHAVIOR_GRAPH_COMPILER_VERSION: &str = "behavior-graph-v2";

pub fn behavior_graph_domain() -> DescriptorRef {
    key_ref(BEHAVIOR_GRAPH_DOMAIN_KEY)
}

pub struct BehaviorGraphDescriptorKeys;

impl BehaviorGraphDescriptorKeys {
    pub const TYPE_TRANSITION: &'static str = "acacia.behavior.type.transition";
    pub const TYPE_BOOL: &'static str = "acacia.behavior.type.bool";
    pub const TYPE_INT: &'static str = "acacia.behavior.type.int";
    pub const TYPE_FLOAT: &'static str = "acacia.behavior.type.float";
    pub const TYPE_STRING: &'static str = "acacia.behavior.type.string";
    pub const TYPE_ENUM: &'static str = "acacia.behavior.type.enum";
    pub const TYPE_ASSET: &'static str = "acacia.behavior.type.asset";
    pub const TYPE_IDENTIFIER: &'static str = "acacia.behavior.type.identifier";
    pub const TYPE_LIST: &'static str = "acacia.behavior.type.list";

    pub const EDGE_TRANSITION: &'static str = "acacia.behavior.edge.transition";

    pub const PORT_STATE_IN: &'static str = "acacia.behavior.port.state.in";
    pub const PORT_STATE_OUT: &'static str = "acacia.behavior.port.state.out";

    pub const NODE_ROOT: &'static str = "acacia.behavior.node.root";
    pub const NODE_FSM: &'static str = "acacia.behavior.node.fsm";
    pub const NODE_BT: &'static str = "acacia.behavior.node.bt";
    pub const NODE_STATE: &'static str = "acacia.behavior.node.state";
    pub const NODE_ANY_STATE: &'static str = "acacia.behavior.node.any_state";
    pub const NODE_SEQUENCE: &'static str = "acacia.behavior.node.sequence";
    pub const NODE_SELECTOR: &'static str = "acacia.behavior.node.selector";
    pub const NODE_PARALLEL: &'static str = "acacia.behavior.node.parallel";
    pub const NODE_INVERT: &'static str = "acacia.behavior.node.invert";
    pub const NODE_REPEAT: &'static str = "acacia.behavior.node.repeat";
    pub const NODE_COOLDOWN: &'static str = "acacia.behavior.node.cooldown";
    pub const NODE_TIMEOUT: &'static str = "acacia.behavior.node.timeout";
    pub const NODE_GUARD: &'static str = "acacia.behavior.node.guard";
    pub const NODE_WAIT: &'static str = "acacia.behavior.node.wait";
    pub const NODE_TASK: &'static str = "acacia.behavior.node.task";
    pub const NODE_CONDITION: &'static str = "acacia.behavior.node.condition";
    pub const NODE_RUN: &'static str = "acacia.behavior.node.run";

    /// A typed task's node kind: this, then the id the task type declares.
    pub const TASK_KIND_PREFIX: &'static str = "acacia.behavior.task.";
    /// A typed task's property: this, then the name of its config field.
    pub const TASK_FIELD_PREFIX: &'static str = "acacia.behavior.task_field.";
    /// A palette entry for a declared method leaf: this, then owner and name.
    pub const LEAF_PRESET_PREFIX: &'static str = "acacia.behavior.leaf.";
    /// An enum choice of a typed task field: this, then enum type and member.
    pub const TASK_ENUM_PREFIX: &'static str = "acacia.behavior.task_enum.";

    pub const PROPERTY_NAME: &'static str = "acacia.behavior.property.name";
    pub const PROPERTY_COMPLETION: &'static str = "acacia.behavior.property.completion";
    pub const PROPERTY_TARGET_BRAIN: &'static str = "acacia.behavior.property.target_brain";
    pub const PROPERTY_INITIAL: &'static str = "acacia.behavior.property.initial";
    pub const PROPERTY_TERMINAL: &'static str = "acacia.behavior.property.terminal";
    pub const PROPERTY_ON_ENTER: &'static str = "acacia.behavior.property.on_enter";
    pub const PROPERTY_ON_UPDATE: &'static str = "acacia.behavior.property.on_update";
    pub const PROPERTY_ON_EXIT: &'static str = "acacia.behavior.property.on_exit";
    pub const PROPERTY_POLICY: &'static str = "acacia.behavior.property.policy";
    pub const PROPERTY_COUNT: &'static str = "acacia.behavior.property.count";
    pub const PROPERTY_SECONDS: &'static str = "acacia.behavior.property.seconds";
    pub const PROPERTY_ABORT: &'static str = "acacia.behavior.property.abort";
    pub const PROPERTY_LEAF: &'static str = "acacia.behavior.property.leaf";
    pub const PROPERTY_CONDITION: &'static str = "acacia.behavior.property.condition";
    pub const PROPERTY_GUARD: &'static str = "acacia.behavior.property.guard";
    pub const PROPERTY_PRIORITY: &'static str = "acacia.behavior.property.priority";
    pub const PROPERTY_DELAY: &'static str = "acacia.behavior.property.delay";
    pub const PROPERTY_ON_STATUS: &'static str = "acacia.behavior.property.on_status";

    pub const COMPLETION_REPEAT: &'static str = "acacia.behavior.completion.repeat";
    pub const COMPLETION_FINISH: &'static str = "acacia.behavior.completion.finish";
    pub const POLICY_REQUIRE_ONE: &'static str = "acacia.behavior.policy.require_one";
    pub const POLICY_REQUIRE_ALL: &'static str = "acacia.behavior.policy.require_all";
    pub const ABORT_NONE: &'static str = "acacia.behavior.abort.none";
    pub const ABORT_SELF: &'static str = "acacia.behavior.abort.self";
    pub const ABORT_LOWER_PRIORITY: &'static str = "acacia.behavior.abort.lower_priority";
    pub const ABORT_BOTH: &'static str = "acacia.behavior.abort.both";
    pub const STATUS_NONE: &'static str = "acacia.behavior.status.none";
    pub const STATUS_RUNNING: &'static str = "acacia.behavior.status.running";
    pub const STATUS_SUCCESS: &'static str = "acacia.behavior.status.success";
    pub const STATUS_FAILURE: &'static str = "acacia.behavior.status.failure";

    pub const TEMPLATE_STATE_MACHINE: &'static str = "acacia.behavior.template.state_machine";
    pub const TEMPLATE_PARALLEL_REGIONS: &'static str = "acacia.behavior.template.parallel_regions";
}

pub(super) fn key_ref(key: &str) -> DescriptorRef {
    descriptor(key).expect("Behavior Graph descriptor keys are valid")
}
