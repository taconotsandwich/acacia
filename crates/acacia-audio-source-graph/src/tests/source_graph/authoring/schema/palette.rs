//! The palette against the runtime: what an entry creates, the runtime takes,
//! with the pins it declares.

use acacia_core::AssetId;
use acacia_core::PortDirection;
use acacia_graph::{
    DescriptorRef, EdgeId, GraphAssetResolveError, GraphAssetResolver, GraphCompileContext, GraphDiagnostics,
    GraphDocument, GraphEdge, GraphEndpoint, GraphId, GraphNode, GraphSchemaProvider, GraphSourceDocument,
    GraphTargetProfile, GraphValue, descriptor,
};

use super::{AudioGraphSchema, Keys};
use crate::AudioSourceGraphOptions;
use crate::authoring::AudioGraphCompiler;
use crate::authoring::keys::{AUDIO_GRAPH_DOMAIN_VERSION, audio_graph_domain};
use crate::authoring::lower::{edge_kind_for, lower_node, signal_type};
use crate::{AudioGraphPin, AudioSourceGraphDefinition, ModalOptions, SourceGraphNodeKind};
use acacia_audio_core::AudioMemory;

struct Accept;

impl GraphAssetResolver for Accept {
    fn resolve(
        &mut self,
        asset: AssetId,
        _expected: Option<&DescriptorRef>,
    ) -> Result<AssetId, GraphAssetResolveError> {
        Ok(asset)
    }
}

fn entry(title: &str) -> GraphNode {
    AudioGraphSchema
        .palette()
        .nodes
        .iter()
        .find(|entry| entry.title == title)
        .unwrap_or_else(|| panic!("the palette has no {title}"))
        .instantiate([0.0, 0.0], None)
        .unwrap()
}

fn kind_of(node: &GraphNode) -> String {
    node.kind
        .key
        .as_str()
        .strip_prefix(Keys::NODE_PREFIX)
        .unwrap()
        .to_string()
}

fn lowered(node: &GraphNode) -> Result<SourceGraphNodeKind, Box<acacia_graph::GraphDiagnostic>> {
    let target = GraphTargetProfile::default();
    let mut resolver = Accept;
    let mut context = GraphCompileContext::new(&target, &mut resolver);
    lower_node(node, &kind_of(node), &mut context)
}

fn set(node: &mut GraphNode, field: &str, value: GraphValue) {
    node.properties
        .insert(descriptor(&Keys::property(field)).unwrap().key, value);
}

fn graph_of(nodes: Vec<GraphNode>) -> GraphDocument {
    let mut graph = GraphDocument::new(GraphId::new(), audio_graph_domain(), AUDIO_GRAPH_DOMAIN_VERSION);
    graph.nodes = nodes;
    graph
}

/// An edge from the only output of `from` to the only input of `to`.
fn connect(from: &GraphNode, to: &GraphNode) -> GraphEdge {
    let port = |node: &GraphNode, direction: PortDirection| {
        let mut ports = node.ports.iter().filter(|port| port.direction == direction);
        let port = ports.next().unwrap().clone();
        assert!(ports.next().is_none(), "{} has more ports", node.kind.key);
        port
    };
    let source = port(from, PortDirection::Output);
    let target = port(to, PortDirection::Input);
    GraphEdge {
        id: EdgeId::new(),
        kind: descriptor(edge_kind_for(source.data_type.key.as_str()).unwrap()).unwrap(),
        from: GraphEndpoint {
            node: from.id,
            port: Some(source.id),
        },
        to: GraphEndpoint {
            node: to.id,
            port: Some(target.id),
        },
        order: None,
        properties: Default::default(),
        extensions: Default::default(),
    }
}

#[test]
fn the_palette_holds_every_domain_kind_and_each_entry_makes_one() {
    let domain = AudioGraphSchema.schema();
    let palette = AudioGraphSchema.palette();
    palette.validate().unwrap();
    for kind in &domain.nodes {
        assert!(
            palette.nodes.iter().any(|entry| entry.reference == kind.reference),
            "the palette lost {}",
            kind.reference.key
        );
    }
    let mut presets = 0;
    for entry in &palette.nodes {
        let made = entry.instantiate([0.0, 0.0], None).unwrap();
        assert!(
            domain.nodes.iter().any(|kind| kind.reference == made.kind),
            "{} makes a node no kind describes",
            entry.title
        );
        presets += usize::from(entry.instance_kind.is_some());
    }
    assert_eq!(presets, 4 * 4 + 2 * 2);

    // The two newest sources are there, with their options to edit.
    let wind = entry("Wind");
    assert!(
        wind.properties
            .contains_key(&descriptor(&Keys::property("options.turbulence")).unwrap().key)
    );
    let modal = entry("Modal Impact");
    assert!(
        modal
            .properties
            .contains_key(&descriptor(&Keys::property("options.modes")).unwrap().key)
    );
}

#[test]
fn every_entry_has_the_runtime_pins_of_its_kind() {
    let mut checked = 0;
    for entry in AudioGraphSchema.palette().nodes {
        let mut node = entry.instantiate([0.0, 0.0], None).unwrap();
        let kind = kind_of(&node);
        if kind == Keys::OUTPUT_KIND {
            continue;
        }
        for value in node.properties.values_mut() {
            if let GraphValue::Asset(reference) = value {
                reference.asset = AssetId::new();
            }
        }
        let runtime = lowered(&node).unwrap_or_else(|error| panic!("{}: {error:?}", entry.title));
        let inputs = runtime.input_pins(None).unwrap();
        let outputs = runtime.output_pins();
        for port in &node.ports {
            let name = port
                .definition
                .key
                .as_str()
                .strip_prefix(Keys::port_prefix(&kind, port.direction).as_str())
                .unwrap();
            let pins = match port.direction {
                PortDirection::Input => &inputs,
                PortDirection::Output => &outputs,
            };
            let pin = pins
                .iter()
                .find(|pin| pin.name == name)
                .unwrap_or_else(|| panic!("{} has no pin '{name}'", entry.title));
            assert_eq!(
                port.data_type.key.as_str(),
                signal_type(pin.signal),
                "{} pin '{name}'",
                entry.title
            );
            checked += 1;
        }
    }
    assert!(checked > 80, "only {checked} ports were compared");
}

#[test]
fn an_output_of_each_signal_compiles_from_an_input_of_it() {
    for signal in ["Float", "Integer", "Boolean", "Trigger", "Audio"] {
        let input = entry(&format!("Input ({signal})"));
        let output = entry(&format!("Output ({signal})"));
        let edge = connect(&input, &output);
        let mut graph = graph_of(vec![input, output]);
        graph.edges.push(edge);
        AudioGraphCompiler::new()
            .compile_any_asset(&graph)
            .unwrap_or_else(|failure| panic!("{signal}: {:?}", failure.diagnostics));
    }
}

/// A runtime node's id is its document index plus one, and the outputs name
/// their sources by that id.
#[test]
fn runtime_node_ids_count_document_nodes_from_one() {
    let input = entry("Input (Float)");
    let output = entry("Output (Float)");
    let edge = connect(&input, &output);
    let mut graph = graph_of(vec![input, output]);
    graph.edges.push(edge);
    let compiled = AudioGraphCompiler::new().compile_any_asset(&graph).unwrap();
    let definition = AudioSourceGraphDefinition::from_runtime_bytes(&compiled.bytes).unwrap();
    let ids: Vec<u32> = definition.nodes.iter().map(|node| node.id).collect();
    assert_eq!(ids, [1]);
    assert_eq!(definition.outputs.len(), 1);
    assert_eq!(definition.outputs[0].source, AudioGraphPin::new(1, "out"));
}

#[test]
fn an_empty_graph_warns_and_prepares_as_silence() {
    let schema = AudioGraphSchema.schema();
    let graph = schema
        .templates
        .iter()
        .find(|template| template.reference.key.as_str() == Keys::TEMPLATE_EMPTY)
        .unwrap()
        .instantiate("Blank");
    assert!(graph.nodes.is_empty());
    assert_eq!(schema.templates[0].reference.key.as_str(), Keys::TEMPLATE_TONE);

    let mut diagnostics = GraphDiagnostics::new();
    AudioGraphSchema.validate(&graph, &mut diagnostics);
    assert!(!diagnostics.has_errors());
    assert!(diagnostics.iter().any(|found| found.code == "audio.empty"));

    let output = AudioGraphCompiler::new().compile_any_asset(&graph).unwrap();
    assert!(output.dependencies.is_empty());
    AudioSourceGraphDefinition::from_runtime_bytes(&output.bytes)
        .unwrap()
        .prepare(
            &AudioMemory::default(),
            None,
            48_000,
            AudioSourceGraphOptions::default(),
            |_| None,
        )
        .unwrap();
}

#[test]
fn a_node_with_no_asset_chosen_says_so_on_the_node() {
    for title in ["Clip", "Granular"] {
        let node = entry(title);
        let error = lowered(&node).unwrap_err();
        assert_eq!(error.code, "audio.asset_unset");
        assert_eq!(error.element, Some(acacia_graph::GraphElementId::Node(node.id)));
    }
}

#[test]
fn table_properties_lower_from_what_their_rows_edit() {
    let SourceGraphNodeKind::Modal { options } = lowered(&entry("Modal Impact")).unwrap() else {
        panic!("a modal entry makes a modal node");
    };
    assert_eq!(options, ModalOptions::default());

    let mut modal = entry("Modal Impact");
    let typed = "value = [{ frequency = 220.0, decay = 0.5, gain = 0.25 }]";
    let typed: toml::Table = toml::from_str(typed).unwrap();
    set(&mut modal, "options.modes", GraphValue::Opaque(typed["value"].clone()));
    let SourceGraphNodeKind::Modal { options } = lowered(&modal).unwrap() else {
        panic!("a modal entry makes a modal node");
    };
    assert_eq!(options.modes.len(), 1);
    assert_eq!(options.modes[0].frequency, 220.0);

    // The palette's effect is the domain's, in a form a row can edit as text.
    let domain = AudioGraphSchema
        .schema()
        .nodes
        .into_iter()
        .find(|kind| kind.title == "Effect")
        .unwrap()
        .instantiate([0.0, 0.0], None)
        .unwrap();
    let palette = entry("Effect");
    assert!(matches!(
        palette
            .properties
            .get(&descriptor(&Keys::property("effect")).unwrap().key),
        Some(GraphValue::Opaque(_))
    ));
    assert_eq!(
        format!("{:?}", lowered(&palette).unwrap()),
        format!("{:?}", lowered(&domain).unwrap())
    );
}

#[test]
fn table_properties_survive_the_source_file() {
    let effect = entry("Effect");
    let modal = entry("Modal Impact");
    let graph = graph_of(vec![effect, modal]);
    let source = GraphSourceDocument::from_graph(graph.clone()).unwrap();
    let read = GraphSourceDocument::parse(source.source_bytes()).unwrap().into_graph();
    assert_eq!(read.nodes, graph.nodes);
}

#[cfg(feature = "convolution")]
#[test]
fn an_impulse_response_typed_into_an_effect_is_a_dependency() {
    let impulse = AssetId::new();
    let oscillator = entry("Oscillator");
    let mut effect = entry("Effect");
    let typed = format!("value = {{ effect = {{ type = \"ConvolutionReverb\", ir = \"{impulse}\" }} }}");
    let typed: toml::Table = toml::from_str(&typed).unwrap();
    set(&mut effect, "effect", GraphValue::Opaque(typed["value"].clone()));
    let output = entry("Output (Audio)");
    let wet = connect_pins(&oscillator, "audio", &effect, "audio");
    let out = connect_pins(&effect, "audio", &output, Keys::OUTPUT_PIN);
    let mut graph = graph_of(vec![oscillator, effect, output]);
    graph.edges = vec![wet, out];

    let compiled = AudioGraphCompiler::new().compile_any_asset(&graph).unwrap();
    assert_eq!(compiled.dependencies, vec![impulse]);

    let mut named = graph;
    let typed = "value = { effect = { type = \"ConvolutionReverb\", ir = \"not an id\" } }";
    let typed: toml::Table = toml::from_str(typed).unwrap();
    set(
        &mut named.nodes[1],
        "effect",
        GraphValue::Opaque(typed["value"].clone()),
    );
    let failure = AudioGraphCompiler::new().compile_any_asset(&named).unwrap_err();
    assert!(failure.diagnostics.iter().any(|found| found.code == "audio.asset"));
}

#[cfg(feature = "convolution")]
fn connect_pins(from: &GraphNode, pin: &str, to: &GraphNode, input: &str) -> GraphEdge {
    let find = |node: &GraphNode, direction: PortDirection, name: &str| {
        let key = Keys::port(&kind_of(node), direction, name);
        node.ports
            .iter()
            .find(|port| port.definition.key.as_str() == key)
            .unwrap()
            .clone()
    };
    let source = find(from, PortDirection::Output, pin);
    let target = find(to, PortDirection::Input, input);
    GraphEdge {
        id: EdgeId::new(),
        kind: descriptor(edge_kind_for(source.data_type.key.as_str()).unwrap()).unwrap(),
        from: GraphEndpoint {
            node: from.id,
            port: Some(source.id),
        },
        to: GraphEndpoint {
            node: to.id,
            port: Some(target.id),
        },
        order: None,
        properties: Default::default(),
        extensions: Default::default(),
    }
}
