use std::collections::BTreeMap;

use acacia_core::AssetId;
use acacia_graph::{
    DescriptorKey, GraphAssetResolveError, GraphAssetResolver, GraphAssetValue,
    GraphCompileContext, GraphCompileFailure, GraphCompileOutput, GraphCompiler, GraphDocument,
    GraphEdge, GraphEndpoint, GraphId, GraphListValue, GraphMapValue, GraphNode, GraphPort,
    GraphTargetProfile, GraphValue, GraphVariable, NodeId, NodeKindDescriptor, OpaqueTable,
    PortCapacity, PortDirection, PortId, PropertyMap, VariableId, VariableScope, descriptor,
};

use crate::graph::authoring::{
    ANIMATION_GRAPH_DOMAIN_VERSION, AnimationGraphCompiler, AnimationGraphDescriptorKeys as Keys,
    animation_graph_domain,
};
use crate::graph::descriptor::{AnimationGraphDescriptor, decode_animation_graph_descriptor};

pub(super) struct NodeHandle {
    pub(super) id: NodeId,
    output: Option<PortId>,
    inputs: BTreeMap<String, PortId>,
}

pub(super) struct GraphBuilder {
    pub(super) graph: GraphDocument,
}

impl GraphBuilder {
    pub(super) fn new(skeleton: AssetId) -> Self {
        let mut graph = GraphDocument::new(
            GraphId::new(),
            animation_graph_domain(),
            ANIMATION_GRAPH_DOMAIN_VERSION,
        );
        graph
            .settings
            .insert(key(Keys::PROPERTY_SKELETON), asset_value(skeleton));
        Self { graph }
    }

    pub(super) fn variable(
        &mut self,
        name: &str,
        data_type: &str,
        default_value: Option<GraphValue>,
    ) -> VariableId {
        let id = VariableId::new();
        self.graph.variables.push(GraphVariable {
            id,
            name: name.to_string(),
            data_type: reference(data_type),
            scope: VariableScope::Input,
            default_value,
            order: self.graph.variables.len() as i32,
            extensions: OpaqueTable::new(),
        });
        id
    }

    pub(super) fn node(
        &mut self,
        kind: &str,
        output: Option<&str>,
        inputs: &[(&str, PortCapacity)],
        properties: PropertyMap,
    ) -> NodeHandle {
        let id = NodeId::new();
        let mut ports = Vec::new();
        let mut input_ids = BTreeMap::new();
        for (order, (definition, capacity)) in inputs.iter().enumerate() {
            let port = PortId::new();
            ports.push(GraphPort {
                id: port,
                definition: reference(definition),
                direction: PortDirection::Input,
                data_type: reference(Keys::TYPE_POSE),
                capacity: *capacity,
                default_value: None,
                order: order as i32,
                extensions: OpaqueTable::new(),
            });
            input_ids.insert((*definition).to_string(), port);
        }
        let output_id = output.map(|definition| {
            let port = PortId::new();
            ports.push(GraphPort {
                id: port,
                definition: reference(definition),
                direction: PortDirection::Output,
                data_type: reference(Keys::TYPE_POSE),
                capacity: PortCapacity::Multi,
                default_value: None,
                order: inputs.len() as i32,
                extensions: OpaqueTable::new(),
            });
            port
        });
        self.graph.nodes.push(GraphNode {
            id,
            kind: reference(kind),
            kind_version: 1,
            position: [0.0, 0.0],
            authored_size: None,
            parent: None,
            order: None,
            properties,
            ports,
            extensions: OpaqueTable::new(),
        });
        NodeHandle {
            id,
            output: output_id,
            inputs: input_ids,
        }
    }

    /// Add a node the way an editor does: instantiated from its catalogued
    /// kind, with the kind's ports and default property values.
    pub(super) fn instantiate(&mut self, kind: &NodeKindDescriptor) -> NodeHandle {
        let node = kind
            .instantiate([0.0, 0.0], None)
            .expect("instantiate catalogued node kind");
        let handle = NodeHandle {
            id: node.id,
            output: node
                .ports
                .iter()
                .find(|port| port.direction == PortDirection::Output)
                .map(|port| port.id),
            inputs: node
                .ports
                .iter()
                .filter(|port| port.direction == PortDirection::Input)
                .map(|port| (port.definition.key.as_str().to_string(), port.id))
                .collect(),
        };
        self.graph.nodes.push(node);
        handle
    }

    pub(super) fn node_mut(&mut self, id: NodeId) -> &mut GraphNode {
        self.graph
            .nodes
            .iter_mut()
            .find(|node| node.id == id)
            .expect("node belongs to the graph")
    }

    pub(super) fn connect(
        &mut self,
        source: &NodeHandle,
        target: &NodeHandle,
        input: &str,
        order: Option<i32>,
    ) {
        self.graph.edges.push(GraphEdge {
            id: acacia_graph::EdgeId::new(),
            kind: reference(Keys::EDGE_POSE),
            from: GraphEndpoint {
                node: source.id,
                port: source.output,
            },
            to: GraphEndpoint {
                node: target.id,
                port: Some(target.inputs[input]),
            },
            order,
            properties: PropertyMap::new(),
            extensions: OpaqueTable::new(),
        });
    }

    pub(super) fn output(&mut self, source: &NodeHandle) -> NodeHandle {
        let output = self.node(
            Keys::NODE_OUTPUT,
            None,
            &[(Keys::PORT_OUTPUT_INPUT, PortCapacity::Single)],
            props([]),
        );
        self.connect(source, &output, Keys::PORT_OUTPUT_INPUT, None);
        output
    }
}

pub(super) fn compile(graph: &GraphDocument) -> Result<GraphCompileOutput, GraphCompileFailure> {
    let mut resolver = IdentityResolver;
    let target = GraphTargetProfile::default();
    let mut context = GraphCompileContext::new(&target, &mut resolver);
    AnimationGraphCompiler::new().compile(graph, &mut context)
}

pub(super) fn compile_decode(graph: &GraphDocument) -> AnimationGraphDescriptor {
    let output = compile(graph).expect("compile authored Animation Graph");
    decode_animation_graph_descriptor(&output.bytes).expect("decode compiled Animation Graph")
}

pub(super) fn props<const N: usize>(values: [(&str, GraphValue); N]) -> PropertyMap {
    values
        .into_iter()
        .map(|(name, value)| (key(name), value))
        .collect()
}

pub(super) fn asset_value(asset: AssetId) -> GraphValue {
    GraphValue::Asset(GraphAssetValue {
        asset,
        expected: None,
    })
}

pub(super) fn variable_value(variable: VariableId) -> GraphValue {
    GraphValue::Variable(variable)
}

pub(super) fn list(values: Vec<GraphValue>) -> GraphValue {
    GraphValue::List(GraphListValue {
        element_type: reference(Keys::TYPE_POSE),
        values,
    })
}

pub(super) fn map<const N: usize>(values: [(&str, GraphValue); N]) -> GraphValue {
    GraphValue::Map(GraphMapValue {
        value_type: reference(Keys::TYPE_POSE),
        values: values
            .into_iter()
            .map(|(name, value)| (name.to_string(), value))
            .collect(),
    })
}

pub(super) fn key(value: &str) -> DescriptorKey {
    DescriptorKey::new(value).expect("valid test descriptor key")
}

pub(super) fn reference(value: &str) -> acacia_graph::DescriptorRef {
    descriptor(value).expect("valid test descriptor reference")
}

struct IdentityResolver;

impl GraphAssetResolver for IdentityResolver {
    fn resolve(
        &mut self,
        asset: AssetId,
        _expected: Option<&acacia_graph::DescriptorRef>,
    ) -> Result<AssetId, GraphAssetResolveError> {
        Ok(asset)
    }
}
