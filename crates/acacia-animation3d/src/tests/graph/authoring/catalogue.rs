//! Graphs built from the schema catalogue the way an editor builds them, so
//! tests see exactly the nodes, ports and defaults an author starts from.

use acacia_graph::{
    GraphAssetValue, GraphListValue, GraphSchemaProvider, GraphValue, NodeId, NodeKindDescriptor,
    PortDirection, PropertyDescriptor, VariableId,
};

use crate::graph::authoring::{AnimationGraphDescriptorKeys as Keys, AnimationGraphSchema};

use super::builders::*;
use super::nodes_basic::asset;

pub(super) fn catalogue() -> Vec<NodeKindDescriptor> {
    AnimationGraphSchema::new().schema().nodes
}

pub(super) fn kind(key: &str) -> NodeKindDescriptor {
    catalogue()
        .into_iter()
        .find(|kind| kind.reference.key.as_str() == key)
        .unwrap_or_else(|| panic!("node kind '{key}' is catalogued"))
}

/// One instantiated node of a kind, each input fed by a rest pose and its pose
/// routed to the graph output, plus a variable of every parameter type.
pub(super) struct KindGraph {
    pub(super) builder: GraphBuilder,
    pub(super) node: NodeId,
    float: VariableId,
    int: VariableId,
    vec3: VariableId,
    trigger: VariableId,
}

impl KindGraph {
    pub(super) fn new(kind: &NodeKindDescriptor) -> Self {
        let mut builder = GraphBuilder::new(asset("catalogue-skeleton"));
        let float = builder.variable("float", Keys::TYPE_FLOAT, Some(GraphValue::F64(0.5)));
        let int = builder.variable("int", Keys::TYPE_INT, Some(GraphValue::I64(0)));
        let vec3 = builder.variable(
            "vec3",
            Keys::TYPE_VEC3,
            Some(GraphValue::Vec3([0.0, 1.0, 0.0])),
        );
        let trigger = builder.variable("trigger", Keys::TYPE_TRIGGER, None);
        let node = builder.instantiate(kind);
        let rest_pose = self::kind(Keys::NODE_REST_POSE);
        for input in kind
            .ports
            .iter()
            .filter(|port| port.direction == PortDirection::Input)
        {
            let source = builder.instantiate(&rest_pose);
            builder.connect(&source, &node, input.reference.key.as_str(), None);
        }
        if kind.reference.key.as_str() != Keys::NODE_OUTPUT {
            let output = builder.instantiate(&self::kind(Keys::NODE_OUTPUT));
            builder.connect(&node, &output, Keys::PORT_OUTPUT_INPUT, None);
        }
        Self {
            builder,
            node: node.id,
            float,
            int,
            vec3,
            trigger,
        }
    }

    /// The kind with a sample value for every property it declares.
    pub(super) fn complete(kind: &NodeKindDescriptor) -> Self {
        let mut graph = Self::new(kind);
        for property in &kind.properties {
            graph.set(property, graph.sample(property));
        }
        graph
    }

    pub(super) fn set(&mut self, property: &PropertyDescriptor, value: GraphValue) {
        self.builder
            .node_mut(self.node)
            .properties
            .insert(property.reference.key.clone(), value);
    }

    pub(super) fn remove(&mut self, property: &PropertyDescriptor) {
        self.builder
            .node_mut(self.node)
            .properties
            .remove(&property.reference.key);
    }

    /// A valid value for `property`: its default unless that is an empty
    /// list, otherwise a sample of its declared type.
    pub(super) fn sample(&self, property: &PropertyDescriptor) -> GraphValue {
        if let Some(default) = &property.default_value
            && !matches!(default, GraphValue::List(_))
        {
            return default.clone();
        }
        let value_type = property.value_type.key.as_str();
        match value_type {
            Keys::TYPE_FLOAT => GraphValue::F64(0.5),
            Keys::TYPE_INT => GraphValue::I64(3),
            Keys::TYPE_BOOL => GraphValue::Bool(true),
            Keys::TYPE_STRING => GraphValue::String("Slot".to_string()),
            Keys::TYPE_BONE => GraphValue::U64(1),
            Keys::TYPE_TWO_BONE_CHAIN => typed_list(Keys::TYPE_BONE, bones(&[1, 2, 3])),
            Keys::TYPE_FLOAT_PARAMETER => GraphValue::Variable(self.float),
            Keys::TYPE_INT_PARAMETER => GraphValue::Variable(self.int),
            Keys::TYPE_VEC3_PARAMETER => GraphValue::Variable(self.vec3),
            Keys::TYPE_CLIP
            | Keys::TYPE_RETARGET_MAP
            | Keys::TYPE_MIRROR_MAP
            | Keys::TYPE_MOTION_DATABASE => typed_asset(value_type),
            Keys::TYPE_FLOAT_LIST => typed_list(Keys::TYPE_FLOAT, vec![GraphValue::F64(0.5)]),
            Keys::TYPE_BONE_LIST => typed_list(Keys::TYPE_BONE, bones(&[1])),
            Keys::TYPE_BLEND_ENTRY_1D_LIST => typed_list(
                Keys::TYPE_BLEND_ENTRY_1D,
                vec![map([
                    ("position", GraphValue::F64(0.0)),
                    ("clip", typed_asset(Keys::TYPE_CLIP)),
                ])],
            ),
            Keys::TYPE_BLEND_ENTRY_2D_LIST => typed_list(
                Keys::TYPE_BLEND_ENTRY_2D,
                vec![map([
                    ("position", GraphValue::Vec2([0.0, 1.0])),
                    ("clip", typed_asset(Keys::TYPE_CLIP)),
                ])],
            ),
            Keys::TYPE_STATE_LIST => typed_list(
                Keys::TYPE_STATE,
                vec![map([("name", GraphValue::String("Idle".to_string()))])],
            ),
            Keys::TYPE_TRANSITION_LIST => typed_list(
                Keys::TYPE_TRANSITION,
                vec![map([
                    ("source", GraphValue::String("any".to_string())),
                    ("target", GraphValue::String("Idle".to_string())),
                    (
                        "condition",
                        map([
                            ("kind", GraphValue::String("trigger".to_string())),
                            ("parameter", GraphValue::Variable(self.trigger)),
                        ]),
                    ),
                    ("duration", GraphValue::F64(0.1)),
                    ("priority", GraphValue::I64(0)),
                    ("interruptible", GraphValue::Bool(true)),
                ])],
            ),
            Keys::TYPE_EFFECTOR_LIST => typed_list(
                Keys::TYPE_EFFECTOR,
                vec![map([
                    ("bone_index", GraphValue::U64(2)),
                    ("target_position_param", GraphValue::Variable(self.vec3)),
                    ("target_rotation_param", GraphValue::Variable(self.vec3)),
                    ("position_alpha", GraphValue::F64(1.0)),
                    ("rotation_alpha", GraphValue::F64(0.5)),
                    ("strength", GraphValue::F64(1.0)),
                    ("chain_depth", GraphValue::U64(2)),
                ])],
            ),
            Keys::TYPE_BONE_SETTING_LIST => typed_list(
                Keys::TYPE_BONE_SETTING,
                vec![map([
                    ("bone_index", GraphValue::U64(1)),
                    ("rotation_stiffness", GraphValue::F64(0.5)),
                    ("position_stiffness", GraphValue::F64(0.5)),
                    ("preferred_angles", GraphValue::Vec3([0.0, 0.0, 0.0])),
                    ("use_preferred_angles", GraphValue::Bool(false)),
                ])],
            ),
            other => panic!("no sample value for property type '{other}'"),
        }
    }
}

/// A value of the wrong variant for `property`, whatever its type.
pub(super) fn wrong(property: &PropertyDescriptor) -> GraphValue {
    if property.value_type.key.as_str() == Keys::TYPE_BOOL {
        GraphValue::F64(1.0)
    } else {
        GraphValue::Bool(true)
    }
}

fn typed_list(element_type: &str, values: Vec<GraphValue>) -> GraphValue {
    GraphValue::List(GraphListValue {
        element_type: reference(element_type),
        values,
    })
}

fn typed_asset(asset_type: &str) -> GraphValue {
    GraphValue::Asset(GraphAssetValue {
        asset: asset(asset_type),
        expected: Some(reference(asset_type)),
    })
}

fn bones(indices: &[u64]) -> Vec<GraphValue> {
    indices.iter().copied().map(GraphValue::U64).collect()
}
