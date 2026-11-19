use acacia_graph::{
    DescriptorRef, DynamicPortPolicy, GraphListValue, GraphValue, NodeCapabilities,
    NodeKindDescriptor, PortCapacity, PortDescriptor, PortDirection, PortFlags, PortOrientation,
    PropertyChoice, PropertyDescriptor,
};

use super::super::keys::{BehaviorGraphDescriptorKeys as Keys, key_ref};

const CATEGORY_REGIONS: &str = "Regions";
const CATEGORY_STATES: &str = "States";
const CATEGORY_COMPOSITES: &str = "Composites";
const CATEGORY_DECORATORS: &str = "Decorators";
const CATEGORY_LEAVES: &str = "Leaves";

/// Where a behavior tree's nodes stand: directly in a tree, or under a
/// composite or decorator.
pub(super) fn tree_parents() -> Vec<DescriptorRef> {
    [
        Keys::NODE_BT,
        Keys::NODE_SEQUENCE,
        Keys::NODE_SELECTOR,
        Keys::NODE_PARALLEL,
        Keys::NODE_INVERT,
        Keys::NODE_REPEAT,
        Keys::NODE_COOLDOWN,
        Keys::NODE_TIMEOUT,
        Keys::NODE_GUARD,
    ]
    .into_iter()
    .map(key_ref)
    .collect()
}

/// Where a region stands: as the graph's root, a state's body, or a Run's target.
fn region_parents() -> Vec<DescriptorRef> {
    [Keys::NODE_ROOT, Keys::NODE_STATE, Keys::NODE_RUN]
        .into_iter()
        .map(key_ref)
        .collect()
}

pub(super) fn node_kind(
    key: &str,
    title: &str,
    category: &str,
    parents: Vec<DescriptorRef>,
    properties: Vec<PropertyDescriptor>,
) -> NodeKindDescriptor {
    NodeKindDescriptor {
        reference: key_ref(key),
        version: 1,
        title: title.to_string(),
        category: category.to_string(),
        icon: None,
        search_terms: Vec::new(),
        documentation: None,
        ports: Vec::new(),
        properties,
        capabilities: NodeCapabilities::SELECTABLE
            | NodeCapabilities::MOVABLE
            | NodeCapabilities::DELETABLE
            | NodeCapabilities::COPYABLE
            | NodeCapabilities::DUPLICABLE,
        dynamic_ports: DynamicPortPolicy::None,
        semantic_parents: parents,
        view_key: None,
        instance_kind: None,
        ordered_children: false,
    }
}

pub(super) fn property(key: &str, name: &str, value_type: &str) -> PropertyDescriptor {
    PropertyDescriptor {
        reference: key_ref(key),
        display_name: name.to_string(),
        value_type: key_ref(value_type),
        default_value: None,
        required: false,
        choices: Vec::new(),
        blank: None,
        element: None,
        choice_source: None,
    }
}

fn name_property(default: &str) -> PropertyDescriptor {
    PropertyDescriptor {
        default_value: Some(GraphValue::String(default.to_string())),
        required: true,
        ..property(Keys::PROPERTY_NAME, "Name", Keys::TYPE_STRING)
    }
}

/// A leaf's name, which an author may type before the scripts declare it.
pub(super) fn leaf_property(display_name: &str, default: Option<&str>) -> PropertyDescriptor {
    PropertyDescriptor {
        default_value: default.map(|leaf| GraphValue::String(leaf.to_string())),
        required: true,
        blank: Some(GraphValue::String(String::new())),
        ..property(Keys::PROPERTY_LEAF, display_name, Keys::TYPE_STRING)
    }
}

fn optional_text(key: &str, name: &str) -> PropertyDescriptor {
    PropertyDescriptor {
        blank: Some(GraphValue::String(String::new())),
        ..property(key, name, Keys::TYPE_STRING)
    }
}

fn seconds_property(default: f64) -> PropertyDescriptor {
    PropertyDescriptor {
        default_value: Some(GraphValue::F64(default)),
        ..property(Keys::PROPERTY_SECONDS, "Seconds", Keys::TYPE_FLOAT)
    }
}

fn choice_property(key: &str, name: &str, choices: &[(&str, &str)]) -> PropertyDescriptor {
    PropertyDescriptor {
        default_value: choices
            .first()
            .map(|(value, _)| GraphValue::Enum(key_ref(value).key)),
        choices: choices
            .iter()
            .map(|(value, display_name)| PropertyChoice {
                value: key_ref(value),
                display_name: display_name.to_string(),
            })
            .collect(),
        ..property(key, name, Keys::TYPE_ENUM)
    }
}

fn leaf_list(key: &str, name: &str) -> PropertyDescriptor {
    PropertyDescriptor {
        default_value: Some(GraphValue::List(GraphListValue {
            element_type: key_ref(Keys::TYPE_STRING),
            values: Vec::new(),
        })),
        element: Some(GraphValue::String(String::new())),
        ..property(key, name, Keys::TYPE_LIST)
    }
}

fn status_property(key: &str, name: &str) -> PropertyDescriptor {
    choice_property(
        key,
        name,
        &[
            (Keys::STATUS_NONE, "None"),
            (Keys::STATUS_SUCCESS, "Success"),
            (Keys::STATUS_FAILURE, "Failure"),
            (Keys::STATUS_RUNNING, "Running"),
        ],
    )
}

pub(super) fn transition_properties() -> Vec<PropertyDescriptor> {
    vec![
        optional_text(Keys::PROPERTY_CONDITION, "Condition"),
        optional_text(Keys::PROPERTY_GUARD, "Guard"),
        PropertyDescriptor {
            default_value: Some(GraphValue::I64(0)),
            ..property(Keys::PROPERTY_PRIORITY, "Priority", Keys::TYPE_INT)
        },
        PropertyDescriptor {
            default_value: Some(GraphValue::F64(0.0)),
            ..property(Keys::PROPERTY_DELAY, "Delay", Keys::TYPE_FLOAT)
        },
        status_property(Keys::PROPERTY_ON_STATUS, "On Status"),
    ]
}

fn transition_port(key: &str, name: &str, direction: PortDirection, order: i32) -> PortDescriptor {
    PortDescriptor {
        reference: key_ref(key),
        display_name: name.to_string(),
        direction,
        data_type: key_ref(Keys::TYPE_TRANSITION),
        capacity: PortCapacity::Multi,
        order,
        orientation: PortOrientation::Horizontal,
        default_value: None,
        flags: PortFlags::empty(),
    }
}

fn ordered(kind: NodeKindDescriptor) -> NodeKindDescriptor {
    NodeKindDescriptor {
        ordered_children: true,
        ..kind
    }
}

/// The kinds every project has. Typed tasks and leaf presets come from the
/// project's catalog on top of these.
pub(super) fn node_kinds() -> Vec<NodeKindDescriptor> {
    vec![
        NodeKindDescriptor {
            capabilities: NodeCapabilities::SELECTABLE | NodeCapabilities::MOVABLE,
            ..node_kind(
                Keys::NODE_ROOT,
                "Root",
                CATEGORY_REGIONS,
                Vec::new(),
                vec![
                    choice_property(
                        Keys::PROPERTY_COMPLETION,
                        "Completion",
                        &[
                            (Keys::COMPLETION_REPEAT, "Repeat"),
                            (Keys::COMPLETION_FINISH, "Finish"),
                        ],
                    ),
                    optional_text(Keys::PROPERTY_TARGET_BRAIN, "Target Brain"),
                ],
            )
        },
        node_kind(
            Keys::NODE_FSM,
            "State Machine",
            CATEGORY_REGIONS,
            region_parents(),
            vec![name_property("State Machine")],
        ),
        node_kind(
            Keys::NODE_BT,
            "Behavior Tree",
            CATEGORY_REGIONS,
            region_parents(),
            vec![name_property("Behavior Tree")],
        ),
        NodeKindDescriptor {
            ports: vec![
                transition_port(Keys::PORT_STATE_IN, "In", PortDirection::Input, 0),
                transition_port(Keys::PORT_STATE_OUT, "Out", PortDirection::Output, 1),
            ],
            ..node_kind(
                Keys::NODE_STATE,
                "State",
                CATEGORY_STATES,
                vec![key_ref(Keys::NODE_FSM)],
                vec![
                    name_property("State"),
                    PropertyDescriptor {
                        default_value: Some(GraphValue::Bool(false)),
                        ..property(Keys::PROPERTY_INITIAL, "Initial", Keys::TYPE_BOOL)
                    },
                    status_property(Keys::PROPERTY_TERMINAL, "Terminal"),
                    leaf_list(Keys::PROPERTY_ON_ENTER, "On Enter"),
                    leaf_list(Keys::PROPERTY_ON_UPDATE, "On Update"),
                    leaf_list(Keys::PROPERTY_ON_EXIT, "On Exit"),
                ],
            )
        },
        NodeKindDescriptor {
            ports: vec![transition_port(
                Keys::PORT_STATE_OUT,
                "Out",
                PortDirection::Output,
                0,
            )],
            ..node_kind(
                Keys::NODE_ANY_STATE,
                "Any State",
                CATEGORY_STATES,
                vec![key_ref(Keys::NODE_FSM)],
                Vec::new(),
            )
        },
        ordered(node_kind(
            Keys::NODE_SEQUENCE,
            "Sequence",
            CATEGORY_COMPOSITES,
            tree_parents(),
            Vec::new(),
        )),
        ordered(node_kind(
            Keys::NODE_SELECTOR,
            "Selector",
            CATEGORY_COMPOSITES,
            tree_parents(),
            Vec::new(),
        )),
        ordered(node_kind(
            Keys::NODE_PARALLEL,
            "Parallel",
            CATEGORY_COMPOSITES,
            tree_parents(),
            vec![choice_property(
                Keys::PROPERTY_POLICY,
                "Policy",
                &[
                    (Keys::POLICY_REQUIRE_ALL, "Require All"),
                    (Keys::POLICY_REQUIRE_ONE, "Require One"),
                ],
            )],
        )),
        node_kind(
            Keys::NODE_INVERT,
            "Invert",
            CATEGORY_DECORATORS,
            tree_parents(),
            Vec::new(),
        ),
        node_kind(
            Keys::NODE_REPEAT,
            "Repeat",
            CATEGORY_DECORATORS,
            tree_parents(),
            vec![PropertyDescriptor {
                default_value: Some(GraphValue::I64(-1)),
                ..property(Keys::PROPERTY_COUNT, "Count", Keys::TYPE_INT)
            }],
        ),
        node_kind(
            Keys::NODE_COOLDOWN,
            "Cooldown",
            CATEGORY_DECORATORS,
            tree_parents(),
            vec![seconds_property(1.0)],
        ),
        node_kind(
            Keys::NODE_TIMEOUT,
            "Timeout",
            CATEGORY_DECORATORS,
            tree_parents(),
            vec![seconds_property(1.0)],
        ),
        node_kind(
            Keys::NODE_GUARD,
            "Guard",
            CATEGORY_DECORATORS,
            tree_parents(),
            vec![
                leaf_property("Condition", None),
                choice_property(
                    Keys::PROPERTY_ABORT,
                    "Abort",
                    &[
                        (Keys::ABORT_NONE, "None"),
                        (Keys::ABORT_SELF, "Self"),
                        (Keys::ABORT_LOWER_PRIORITY, "Lower Priority"),
                        (Keys::ABORT_BOTH, "Both"),
                    ],
                ),
            ],
        ),
        node_kind(
            Keys::NODE_WAIT,
            "Wait",
            CATEGORY_LEAVES,
            tree_parents(),
            vec![seconds_property(1.0)],
        ),
        node_kind(
            Keys::NODE_TASK,
            "Task",
            CATEGORY_LEAVES,
            tree_parents(),
            vec![leaf_property("Leaf", None)],
        ),
        node_kind(
            Keys::NODE_CONDITION,
            "Condition",
            CATEGORY_LEAVES,
            tree_parents(),
            vec![leaf_property("Leaf", None)],
        ),
        node_kind(
            Keys::NODE_RUN,
            "Run",
            CATEGORY_LEAVES,
            tree_parents(),
            Vec::new(),
        ),
    ]
}
