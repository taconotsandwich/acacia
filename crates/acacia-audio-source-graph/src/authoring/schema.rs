//! What the Audio Graph domain offers its authors. Defaults come from the
//! runtime option types, so a new node starts as the runtime would.

use acacia_graph::{
    DescriptorRef, DynamicPortPolicy, EdgeId, EdgeKindDescriptor, GraphCapabilities,
    GraphCompileContext, GraphCompiler, GraphDiagnostic, GraphDiagnostics, GraphDocument,
    GraphEdge, GraphEndpoint, GraphId, GraphSchema, GraphSchemaProvider, GraphTargetProfile,
    GraphTemplate, GraphTypeDescriptor, GraphValue, NodeCapabilities, NodeKindDescriptor,
    PortCapacity, PortDescriptor, PortDirection, PortFlags, PortOrientation, PropertyChoice,
    PropertyDescriptor, descriptor,
};

use super::compiler::{AnyAsset, AudioGraphCompiler};
use super::keys::{
    AUDIO_GRAPH_DOMAIN_VERSION, AudioGraphDescriptorKeys as Keys, audio_graph_domain,
};

#[cfg(feature = "test-support")]
pub mod nodes;
#[cfg(not(feature = "test-support"))]
mod nodes;
#[cfg(feature = "test-support")]
pub mod palette;
#[cfg(not(feature = "test-support"))]
mod palette;

use nodes::node_kinds;

/// The Audio Graph domain as an editor sees it. Diagnostics are the compiler's.
#[derive(Debug, Clone, Copy, Default)]
pub struct AudioGraphSchema;

impl GraphSchemaProvider for AudioGraphSchema {
    fn schema(&self) -> GraphSchema {
        GraphSchema {
            domain: audio_graph_domain(),
            version: AUDIO_GRAPH_DOMAIN_VERSION,
            capabilities: GraphCapabilities::GROUPS
                | GraphCapabilities::NOTES
                | GraphCapabilities::DYNAMIC_PORTS,
            types: [
                (Keys::TYPE_AUDIO, "Audio"),
                (Keys::TYPE_FLOAT, "Float"),
                (Keys::TYPE_INTEGER, "Integer"),
                (Keys::TYPE_BOOLEAN, "Boolean"),
                (Keys::TYPE_TRIGGER, "Trigger"),
            ]
            .into_iter()
            .map(|(key, name)| GraphTypeDescriptor {
                reference: key_ref(key),
                display_name: name.to_string(),
                color: None,
                variable_type: None,
            })
            .collect(),
            edges: vec![
                edge_kind(Keys::EDGE_AUDIO, "Audio", &[Keys::TYPE_AUDIO]),
                edge_kind(
                    Keys::EDGE_VALUE,
                    "Value",
                    &[Keys::TYPE_FLOAT, Keys::TYPE_INTEGER, Keys::TYPE_BOOLEAN],
                ),
                edge_kind(Keys::EDGE_TRIGGER, "Trigger", &[Keys::TYPE_TRIGGER]),
            ],
            nodes: node_kinds(),
            templates: vec![tone_template(), empty_template()],
            settings: Vec::new(),
            variable_types: Vec::new(),
            point_surfaces: Vec::new(),
        }
    }

    /// What the compiler would report, before the asset imports. Validation
    /// never loads assets.
    fn validate(&self, graph: &GraphDocument, out: &mut GraphDiagnostics) {
        let target = GraphTargetProfile::default();
        let mut resolver = AnyAsset;
        let mut context = GraphCompileContext::new(&target, &mut resolver);
        match AudioGraphCompiler::new().compile(graph, &mut context) {
            Ok(_) => out.extend(context.finish().1),
            Err(failure) if failure.diagnostics.is_empty() => {
                out.push(GraphDiagnostic::error("audio.compile", failure.message));
            }
            Err(failure) => out.extend(failure.diagnostics),
        }
    }
}
test_access! {

fn key_ref(key: &str) -> DescriptorRef {
    descriptor(key).expect("static Audio Graph descriptor key is valid")
}
}

fn edge_kind(key: &str, name: &str, port_types: &[&str]) -> EdgeKindDescriptor {
    EdgeKindDescriptor {
        reference: key_ref(key),
        display_name: name.to_string(),
        properties: Vec::new(),
        port_types: port_types.iter().copied().map(key_ref).collect(),
    }
}
test_access! {

/// A node's ports, built knowing its kind.
struct Ports<'a> {
    kind: &'a str,
    ports: Vec<PortDescriptor>,
}
}

impl Ports<'_> {
    fn add(
        mut self,
        pin: &str,
        name: &str,
        direction: PortDirection,
        data_type: &str,
        flags: PortFlags,
    ) -> Self {
        self.ports.push(PortDescriptor {
            reference: key_ref(&Keys::port(self.kind, direction, pin)),
            display_name: name.to_string(),
            direction,
            data_type: key_ref(data_type),
            capacity: match direction {
                PortDirection::Input => PortCapacity::Single,
                PortDirection::Output => PortCapacity::Multi,
            },
            order: self.ports.len() as i32,
            orientation: PortOrientation::Horizontal,
            default_value: None,
            flags,
        });
        self
    }
    test_access! {

        /// An input the node needs connected.
        fn required(self, pin: &str, name: &str, data_type: &str) -> Self {
            self.add(
                pin,
                name,
                PortDirection::Input,
                data_type,
                PortFlags::empty(),
            )
        }
    }
    test_access! {


        /// An input the node works without.
        fn optional(self, pin: &str, name: &str, data_type: &str) -> Self {
            self.add(
                pin,
                name,
                PortDirection::Input,
                data_type,
                PortFlags::OPTIONAL,
            )
        }
    }

    /// An input of a run the author can extend.
    fn dynamic(self, pin: &str, name: &str, data_type: &str) -> Self {
        self.add(
            pin,
            name,
            PortDirection::Input,
            data_type,
            PortFlags::DYNAMIC,
        )
    }

    fn output(self, pin: &str, name: &str, data_type: &str) -> Self {
        self.add(
            pin,
            name,
            PortDirection::Output,
            data_type,
            PortFlags::empty(),
        )
    }
}
test_access! {

fn ports(kind: &str) -> Ports<'_> {
    Ports {
        kind,
        ports: Vec::new(),
    }
}
}

test_access! {

fn node_kind(
    kind: &str,
    title: &str,
    category: &str,
    ports: Ports<'_>,
    properties: Vec<PropertyDescriptor>,
) -> NodeKindDescriptor {
    let dynamic_ports = if ports
        .ports
        .iter()
        .any(|port| port.flags.contains(PortFlags::DYNAMIC))
        || kind == "effect"
    {
        DynamicPortPolicy::Inputs
    } else {
        DynamicPortPolicy::None
    };
    NodeKindDescriptor {
        reference: key_ref(&Keys::node(kind)),
        version: 1,
        title: title.to_string(),
        category: category.to_string(),
        icon: None,
        search_terms: Vec::new(),
        documentation: None,
        ports: ports.ports,
        properties,
        capabilities: NodeCapabilities::SELECTABLE
            | NodeCapabilities::MOVABLE
            | NodeCapabilities::DELETABLE
            | NodeCapabilities::COPYABLE
            | NodeCapabilities::DUPLICABLE,
        dynamic_ports,
        semantic_parents: Vec::new(),
        view_key: None,
        instance_kind: None,
        ordered_children: false,
    }
}
}

test_access! {

/// A property the node needs, with what a new node starts holding, if anything.
fn required(
    field: &str,
    name: &str,
    value_type: &str,
    default: Option<GraphValue>,
) -> PropertyDescriptor {
    PropertyDescriptor {
        reference: key_ref(&Keys::property(field)),
        display_name: name.to_string(),
        value_type: key_ref(value_type),
        default_value: default,
        required: true,
        choices: Vec::new(),
        blank: None,
        element: None,
        choice_source: None,
    }
}
}
test_access! {


/// A property with a runtime default.
fn optional(
    field: &str,
    name: &str,
    value_type: &str,
    default: Option<GraphValue>,
) -> PropertyDescriptor {
    PropertyDescriptor {
        required: false,
        ..required(field, name, value_type, default)
    }
}
}

test_access! {

/// An enum property; `selected` is its `choices` key a new node starts at.
fn choice(field: &str, name: &str, choices: &[(&str, &str)], selected: &str) -> PropertyDescriptor {
    PropertyDescriptor {
        choices: choices
            .iter()
            .map(|(value, name)| PropertyChoice {
                value: key_ref(value),
                display_name: (*name).to_string(),
            })
            .collect(),
        ..required(
            field,
            name,
            Keys::TYPE_CHOICE,
            Some(GraphValue::Enum(key_ref(selected).key)),
        )
    }
}
}

test_access! {

fn float(value: f32) -> Option<GraphValue> {
    Some(GraphValue::F64(f64::from(value)))
}
}

test_access! {

fn count(value: u64) -> Option<GraphValue> {
    Some(GraphValue::U64(value))
}
}

test_access! {

fn flag(value: bool) -> Option<GraphValue> {
    Some(GraphValue::Bool(value))
}
}

/// An oscillator feeding the graph's one audio output.
fn tone_template() -> GraphTemplate {
    let kinds = node_kinds();
    let kind = |key: String| {
        kinds
            .iter()
            .find(|kind| kind.reference.key.as_str() == key)
            .expect("the template's node kinds are in the schema")
    };
    let top_level = |kind: &NodeKindDescriptor, position| {
        kind.instantiate(position, None)
            .expect("Audio Graph node kinds sit at the top level")
    };
    let oscillator = top_level(kind(Keys::node("oscillator")), [64.0, 96.0]);
    let output = top_level(kind(Keys::node(Keys::OUTPUT_KIND)), [408.0, 96.0]);
    let source = oscillator
        .ports
        .iter()
        .find(|port| {
            port.definition.key.as_str() == Keys::port("oscillator", PortDirection::Output, "audio")
        })
        .expect("an oscillator has an audio output");
    let edge = GraphEdge {
        id: EdgeId::new(),
        kind: key_ref(Keys::EDGE_AUDIO),
        from: GraphEndpoint {
            node: oscillator.id,
            port: Some(source.id),
        },
        to: GraphEndpoint {
            node: output.id,
            port: Some(output.ports[0].id),
        },
        order: None,
        properties: Default::default(),
        extensions: Default::default(),
    };
    let mut document = GraphDocument::new(
        GraphId::new(),
        audio_graph_domain(),
        AUDIO_GRAPH_DOMAIN_VERSION,
    );
    document.nodes = vec![oscillator, output];
    document.edges = vec![edge];
    GraphTemplate {
        reference: key_ref(Keys::TEMPLATE_TONE),
        display_name: "Audio Graph".to_string(),
        document,
        name_setting: None,
    }
}

/// A graph with nothing in it, to start from a blank canvas. It compiles to
/// silence until it has nodes.
fn empty_template() -> GraphTemplate {
    GraphTemplate {
        reference: key_ref(Keys::TEMPLATE_EMPTY),
        display_name: "Empty Audio Graph".to_string(),
        document: GraphDocument::new(
            GraphId::new(),
            audio_graph_domain(),
            AUDIO_GRAPH_DOMAIN_VERSION,
        ),
        name_setting: None,
    }
}
