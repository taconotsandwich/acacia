//! Authored graphs against the runtime: each compiled document must be what
//! the unchanged programmatic API builds, sample for sample.

use std::collections::BTreeMap;

use acacia_core::AssetId;
use acacia_graph::{
    DescriptorRef, EdgeId, GraphAssetResolveError, GraphAssetResolver, GraphAssetValue,
    GraphCompileContext, GraphCompileFailure, GraphCompileOutput, GraphCompiler, GraphDiagnostics,
    GraphDocument, GraphEdge, GraphElementId, GraphEndpoint, GraphId, GraphMapValue, GraphPort,
    GraphSchema, GraphSchemaProvider, GraphTargetProfile, GraphValue as Authored,
    NodeKindDescriptor, PortCapacity, PortDirection, PortId, descriptor,
};

use acacia_audio_device::{
    source_graph::SourceGraphDefinition, source_graph::SourceGraphNodeKind as Kind,
};
use acacia_audio_mixer::source_graph::authoring::keys::{
    AudioGraphDescriptorKeys as Keys, audio_graph_domain,
};
use acacia_audio_mixer::source_graph::authoring::lower::edge_kind_for;
use acacia_audio_mixer::{
    source_graph::GraphMath, source_graph::GraphPin, source_graph::GraphSignal,
    source_graph::GraphValue,
};
use acacia_audio_mixer::{
    source_graph::authoring::AudioGraphCompiler, source_graph::authoring::AudioGraphSchema,
};

mod playback;
mod rejected;
mod schema;

/// A document under construction through the domain's own node descriptors.
struct Document {
    schema: GraphSchema,
    graph: GraphDocument,
}

impl Document {
    fn new() -> Self {
        Self {
            schema: AudioGraphSchema.schema(),
            graph: GraphDocument::new(GraphId::new(), audio_graph_domain(), 1),
        }
    }

    fn kind(&self, kind: &str) -> &NodeKindDescriptor {
        let key = Keys::node(kind);
        self.schema
            .nodes
            .iter()
            .find(|node| node.reference.key.as_str() == key)
            .unwrap_or_else(|| panic!("the schema has no {kind} node"))
    }

    /// Adds a node holding `properties` over its defaults. A node's runtime id
    /// is its document index plus one.
    fn node(&mut self, kind: &str, properties: &[(&str, Authored)]) -> usize {
        let mut node = self
            .kind(kind)
            .instantiate([0.0, 0.0], None)
            .expect("Audio Graph node kinds sit at the top level");
        for (field, value) in properties {
            node.properties.insert(
                descriptor(&Keys::property(field)).unwrap().key,
                value.clone(),
            );
        }
        self.graph.nodes.push(node);
        self.graph.nodes.len() - 1
    }

    /// Adds an input node of `signal`, with its port following the signal.
    fn input(
        &mut self,
        name: &str,
        signal: &str,
        data_type: &str,
        default: Option<Authored>,
    ) -> usize {
        let mut properties = vec![
            ("name", Authored::String(name.to_string())),
            ("signal", signal_value(signal)),
        ];
        if let Some(default) = default {
            properties.push(("default", default));
        }
        let node = self.node("input", &properties);
        self.retype(node, "out", data_type);
        node
    }

    fn output(&mut self, name: &str) -> usize {
        self.node(
            Keys::OUTPUT_KIND,
            &[("name", Authored::String(name.to_string()))],
        )
    }

    fn kind_name(&self, node: usize) -> String {
        self.graph.nodes[node]
            .kind
            .key
            .as_str()
            .strip_prefix(Keys::NODE_PREFIX)
            .unwrap()
            .to_string()
    }

    fn port_mut(
        &mut self,
        node: usize,
        direction: PortDirection,
        pin: &str,
    ) -> Option<&mut GraphPort> {
        let definition = Keys::port(&self.kind_name(node), direction, pin);
        self.graph.nodes[node]
            .ports
            .iter_mut()
            .find(|port| port.definition.key.as_str() == definition)
    }

    /// Retypes the port of a pin name only one direction of the node uses.
    fn retype(&mut self, node: usize, pin: &str, data_type: &str) {
        let data_type = descriptor(data_type).unwrap();
        for direction in [PortDirection::Input, PortDirection::Output] {
            if let Some(port) = self.port_mut(node, direction, pin) {
                port.data_type = data_type;
                return;
            }
        }
        panic!("node {node} has no pin '{pin}'");
    }

    /// Adds the port a dynamic node's run grows by.
    fn dynamic_port(&mut self, node: usize, pin: &str, data_type: &str) {
        let definition = descriptor(&Keys::port(
            &self.kind_name(node),
            PortDirection::Input,
            pin,
        ))
        .unwrap();
        let ports = &mut self.graph.nodes[node].ports;
        let order = ports.len() as i32;
        ports.push(GraphPort {
            id: PortId::new(),
            definition,
            direction: PortDirection::Input,
            data_type: descriptor(data_type).unwrap(),
            capacity: PortCapacity::Single,
            default_value: None,
            order,
            extensions: Default::default(),
        });
    }

    /// Joins two pins by the edge kind of the source's type. An output node's
    /// port follows the signal it publishes.
    fn connect(&mut self, from: (usize, &str), to: (usize, &str)) -> EdgeId {
        let source = self
            .port_mut(from.0, PortDirection::Output, from.1)
            .unwrap();
        let data_type = source.data_type.clone();
        let from_port = source.id;
        if self.kind_name(to.0) == Keys::OUTPUT_KIND {
            self.port_mut(to.0, PortDirection::Input, to.1)
                .unwrap()
                .data_type = data_type.clone();
        }
        let to_port = self.port_mut(to.0, PortDirection::Input, to.1).unwrap().id;
        let edge = GraphEdge {
            id: EdgeId::new(),
            kind: descriptor(edge_kind_for(data_type.key.as_str()).unwrap()).unwrap(),
            from: GraphEndpoint {
                node: self.graph.nodes[from.0].id,
                port: Some(from_port),
            },
            to: GraphEndpoint {
                node: self.graph.nodes[to.0].id,
                port: Some(to_port),
            },
            order: None,
            properties: Default::default(),
            extensions: Default::default(),
        };
        let id = edge.id;
        self.graph.edges.push(edge);
        id
    }
}

fn signal_value(signal: &str) -> Authored {
    Authored::Enum(descriptor(signal).unwrap().key)
}

fn enum_value(key: &str) -> Authored {
    Authored::Enum(descriptor(key).unwrap().key)
}

fn count(value: u64) -> Authored {
    Authored::U64(value)
}

fn float(value: f64) -> Authored {
    Authored::F64(value)
}

fn asset(id: AssetId) -> Authored {
    Authored::Asset(GraphAssetValue {
        asset: id,
        expected: None,
    })
}

fn table(values: &[(&str, Authored)]) -> Authored {
    Authored::Map(GraphMapValue {
        value_type: descriptor(Keys::TYPE_EFFECT).unwrap(),
        values: values
            .iter()
            .map(|(key, value)| ((*key).to_string(), value.clone()))
            .collect::<BTreeMap<_, _>>(),
    })
}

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

fn compile(graph: &GraphDocument) -> Result<GraphCompileOutput, GraphCompileFailure> {
    let target = GraphTargetProfile::default();
    let mut resolver = Accept;
    let mut context = GraphCompileContext::new(&target, &mut resolver);
    AudioGraphCompiler::new().compile(graph, &mut context)
}

/// What the compiled asset holds, read back the way the loader reads it.
fn compiled(graph: &GraphDocument) -> SourceGraphDefinition {
    let output = compile(graph).unwrap_or_else(|failure| {
        panic!(
            "{}: {:?}",
            failure.message,
            failure
                .diagnostics
                .iter()
                .map(|diagnostic| (diagnostic.code.clone(), diagnostic.message.clone()))
                .collect::<Vec<_>>()
        )
    });
    assert_eq!(output.type_name, "acacia.audio.sourcegraph");
    SourceGraphDefinition::from_runtime_bytes(&output.bytes).unwrap()
}

fn pin(node: u32, name: &str) -> GraphPin {
    GraphPin::new(node, name)
}

/// Every connection kind: audio through a mix with delayed feedback, values
/// into frequency, gain and a select, triggers through a gate and a merge.
fn authored_tour(clip: AssetId) -> GraphDocument {
    let mut doc = Document::new();
    let start = doc.node("on_start", &[]);
    let rate = doc.input(
        "rate",
        Keys::SIGNAL_FLOAT,
        Keys::TYPE_FLOAT,
        Some(float(1.0)),
    );
    let boost = doc.input(
        "boost",
        Keys::SIGNAL_FLOAT,
        Keys::TYPE_FLOAT,
        Some(float(2.0)),
    );
    let base = doc.node("constant", &[("value", float(110.0))]);
    let scaled = doc.node(
        "math",
        &[("operation", enum_value("acacia.audio.math.multiply"))],
    );
    let tone = doc.node(
        "oscillator",
        &[(
            "options.waveform",
            enum_value("acacia.audio.waveform.square"),
        )],
    );
    let limit = doc.node("constant", &[("value", float(300.0))]);
    let above = doc.node("greater", &[]);
    let tick = doc.node("interval", &[("seconds", float(0.001))]);
    let gate = doc.node("trigger_gate", &[]);
    let merge = doc.node("trigger_merge", &[("inputs", count(2))]);
    let hold = doc.node("sample_hold", &[("initial", float(1.0))]);
    let source = doc.node(
        "clip",
        &[
            ("clip", asset(clip)),
            ("channels", count(1)),
            ("looping", Authored::Bool(true)),
            ("autoplay", Authored::Bool(false)),
        ],
    );
    let picked = doc.node("select", &[("signal", signal_value(Keys::SIGNAL_FLOAT))]);
    let quiet = doc.node("gain", &[("channels", count(1)), ("gain", float(0.5))]);
    let echo = doc.node(
        "delay",
        &[
            ("signal", signal_value(Keys::SIGNAL_AUDIO)),
            ("channels", count(1)),
            ("frames", count(32)),
        ],
    );
    doc.retype(echo, "in", Keys::TYPE_AUDIO);
    doc.retype(echo, "out", Keys::TYPE_AUDIO);
    let decay = doc.node("gain", &[("channels", count(1)), ("gain", float(0.25))]);
    let mix = doc.node("mix", &[("channels", count(1)), ("inputs", count(3))]);
    doc.dynamic_port(mix, "in_2", Keys::TYPE_AUDIO);
    let trim = doc.node(
        "effect",
        &[
            ("channels", count(1)),
            (
                "effect",
                table(&[(
                    "effect",
                    table(&[
                        ("type", Authored::String("Gain".to_string())),
                        ("gain_db", float(-6.0)),
                    ]),
                )]),
            ),
        ],
    );
    let count_in = doc.input(
        "count",
        Keys::SIGNAL_INTEGER,
        Keys::TYPE_INTEGER,
        Some(Authored::I64(3)),
    );
    let audio = doc.output("audio");
    let finished = doc.output("finished");
    let counted = doc.output("count");

    doc.connect((base, "out"), (scaled, "a"));
    doc.connect((boost, "out"), (scaled, "b"));
    doc.connect((scaled, "out"), (tone, "frequency"));
    doc.connect((scaled, "out"), (above, "a"));
    doc.connect((limit, "out"), (above, "b"));
    doc.connect((above, "out"), (tick, "enabled"));
    doc.connect((tick, "out"), (gate, "trigger"));
    doc.connect((above, "out"), (gate, "enabled"));
    doc.connect((start, "out"), (merge, "in_0"));
    doc.connect((gate, "out"), (merge, "in_1"));
    doc.connect((rate, "out"), (hold, "value"));
    doc.connect((merge, "out"), (hold, "trigger"));
    doc.connect((merge, "out"), (source, "play"));
    doc.connect((hold, "out"), (source, "rate"));
    doc.connect((above, "out"), (picked, "condition"));
    doc.connect((boost, "out"), (picked, "a"));
    doc.connect((rate, "out"), (picked, "b"));
    doc.connect((tone, "audio"), (quiet, "audio"));
    doc.connect((picked, "out"), (quiet, "gain"));
    doc.connect((mix, "audio"), (echo, "in"));
    doc.connect((echo, "out"), (decay, "audio"));
    doc.connect((source, "audio"), (mix, "in_0"));
    doc.connect((quiet, "audio"), (mix, "in_1"));
    doc.connect((decay, "audio"), (mix, "in_2"));
    doc.connect((mix, "audio"), (trim, "audio"));
    doc.connect((trim, "audio"), (audio, Keys::OUTPUT_PIN));
    doc.connect((source, "finished"), (finished, Keys::OUTPUT_PIN));
    doc.connect((count_in, "out"), (counted, Keys::OUTPUT_PIN));
    doc.graph
}

/// The same graph through the programmatic API.
fn programmatic_tour(clip: &str) -> SourceGraphDefinition {
    let scalar = |name: &str, default: f32| Kind::Input {
        name: name.to_string(),
        signal: GraphSignal::Float,
        default: Some(GraphValue::Float(default)),
    };
    let mut graph = SourceGraphDefinition::default();
    graph
        .node(1, Kind::OnStart)
        .node(2, scalar("rate", 1.0))
        .node(3, scalar("boost", 2.0))
        .node(
            4,
            Kind::Constant {
                value: GraphValue::Float(110.0),
            },
        )
        .node(
            5,
            Kind::Math {
                operation: GraphMath::Multiply,
            },
        )
        .node(
            6,
            Kind::Oscillator {
                options: acacia_audio_mixer::voice::oscillator::OscillatorOptions {
                    waveform: acacia_audio_core::Waveform::Square,
                    ..Default::default()
                },
            },
        )
        .node(
            7,
            Kind::Constant {
                value: GraphValue::Float(300.0),
            },
        )
        .node(8, Kind::Greater)
        .node(9, Kind::Interval { seconds: 0.001 })
        .node(10, Kind::TriggerGate)
        .node(11, Kind::TriggerMerge { inputs: 2 })
        .node(
            12,
            Kind::SampleHold {
                initial: GraphValue::Float(1.0),
            },
        )
        .node(
            13,
            Kind::Clip {
                clip: clip.to_string(),
                channels: 1,
                looping: true,
                autoplay: false,
            },
        )
        .node(
            14,
            Kind::Select {
                signal: GraphSignal::Float,
            },
        )
        .node(
            15,
            Kind::Gain {
                channels: 1,
                gain: 0.5,
            },
        )
        .node(
            16,
            Kind::Delay {
                signal: GraphSignal::Audio { channels: 1 },
                frames: 32,
            },
        )
        .node(
            17,
            Kind::Gain {
                channels: 1,
                gain: 0.25,
            },
        )
        .node(
            18,
            Kind::Mix {
                channels: 1,
                inputs: 3,
            },
        )
        .node(
            19,
            Kind::Effect {
                effect: acacia_audio_effects::dsp::DspEffectConfig::Gain { gain_db: -6.0 }.into(),
                channels: 1,
            },
        )
        .node(
            20,
            Kind::Input {
                name: "count".to_string(),
                signal: GraphSignal::Integer,
                default: Some(GraphValue::Integer(3)),
            },
        )
        .connect(pin(4, "out"), pin(5, "a"))
        .connect(pin(3, "out"), pin(5, "b"))
        .connect(pin(5, "out"), pin(6, "frequency"))
        .connect(pin(5, "out"), pin(8, "a"))
        .connect(pin(7, "out"), pin(8, "b"))
        .connect(pin(8, "out"), pin(9, "enabled"))
        .connect(pin(9, "out"), pin(10, "trigger"))
        .connect(pin(8, "out"), pin(10, "enabled"))
        .connect(pin(1, "out"), pin(11, "in_0"))
        .connect(pin(10, "out"), pin(11, "in_1"))
        .connect(pin(2, "out"), pin(12, "value"))
        .connect(pin(11, "out"), pin(12, "trigger"))
        .connect(pin(11, "out"), pin(13, "play"))
        .connect(pin(12, "out"), pin(13, "rate"))
        .connect(pin(8, "out"), pin(14, "condition"))
        .connect(pin(3, "out"), pin(14, "a"))
        .connect(pin(2, "out"), pin(14, "b"))
        .connect(pin(6, "audio"), pin(15, "audio"))
        .connect(pin(14, "out"), pin(15, "gain"))
        .connect(pin(18, "audio"), pin(16, "in"))
        .connect(pin(16, "out"), pin(17, "audio"))
        .connect(pin(13, "audio"), pin(18, "in_0"))
        .connect(pin(15, "audio"), pin(18, "in_1"))
        .connect(pin(17, "audio"), pin(18, "in_2"))
        .connect(pin(18, "audio"), pin(19, "audio"))
        .output("audio", pin(19, "audio"))
        .output("finished", pin(13, "finished"))
        .output("count", pin(20, "out"));
    graph
}

fn clip_id() -> AssetId {
    AssetId::from_stable_name("asset://test/tone")
}

fn diagnostics_of(result: Result<GraphCompileOutput, GraphCompileFailure>) -> GraphDiagnostics {
    match result {
        Ok(_) => panic!("the graph compiled"),
        Err(failure) => failure.diagnostics,
    }
}

fn has(diagnostics: &GraphDiagnostics, code: &str, message: &str) -> bool {
    diagnostics
        .iter()
        .any(|diagnostic| diagnostic.code == code && diagnostic.message.contains(message))
}

#[test]
fn an_authored_graph_compiles_to_the_programmatic_definition() {
    let clip = clip_id();

    assert_eq!(
        compiled(&authored_tour(clip)),
        programmatic_tour(&clip.to_string())
    );
}

#[test]
fn named_inputs_and_outputs_keep_their_names_and_types() {
    let layout = compiled(&authored_tour(clip_id()))
        .structure_layout()
        .unwrap();

    let inputs = layout
        .inputs
        .iter()
        .map(|pin| (pin.name.as_str(), pin.signal))
        .collect::<BTreeMap<_, _>>();
    assert_eq!(
        inputs,
        BTreeMap::from([
            ("boost", GraphSignal::Float),
            ("count", GraphSignal::Integer),
            ("rate", GraphSignal::Float),
        ])
    );
    let outputs = layout
        .outputs
        .iter()
        .map(|pin| (pin.name.as_str(), pin.signal))
        .collect::<BTreeMap<_, _>>();
    assert_eq!(
        outputs,
        BTreeMap::from([
            ("audio", GraphSignal::Audio { channels: 1 }),
            ("count", GraphSignal::Integer),
            ("finished", GraphSignal::Trigger),
        ])
    );
}

#[test]
fn asset_references_become_ids_and_dependencies() {
    let clip = clip_id();
    let output = compile(&authored_tour(clip)).unwrap();

    assert_eq!(output.dependencies, vec![clip]);
    let mut definition = SourceGraphDefinition::from_runtime_bytes(&output.bytes).unwrap();
    let id = clip.to_string();
    assert_eq!(
        definition
            .asset_references_mut()
            .into_iter()
            .map(|reference| reference.clone())
            .collect::<Vec<_>>(),
        vec![id]
    );
}

#[test]
fn a_reference_that_resolves_to_no_asset_names_its_node() {
    struct Refuse;
    impl GraphAssetResolver for Refuse {
        fn resolve(
            &mut self,
            asset: AssetId,
            _expected: Option<&DescriptorRef>,
        ) -> Result<AssetId, GraphAssetResolveError> {
            Err(GraphAssetResolveError::Unresolved {
                asset,
                message: "not in the project".to_string(),
            })
        }
    }
    let mut doc = Document::new();
    let source = doc.node(
        "clip",
        &[("clip", asset(clip_id())), ("channels", count(1))],
    );
    let audio = doc.output("audio");
    doc.connect((source, "audio"), (audio, Keys::OUTPUT_PIN));
    let target = GraphTargetProfile::default();
    let mut resolver = Refuse;
    let mut context = GraphCompileContext::new(&target, &mut resolver);

    let diagnostics = diagnostics_of(AudioGraphCompiler::new().compile(&doc.graph, &mut context));

    let found = diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == "audio.asset")
        .expect("an audio.asset diagnostic");
    assert!(found.message.contains("not in the project"));
    assert_eq!(
        found.element,
        Some(GraphElementId::Node(doc.graph.nodes[source].id))
    );
}
