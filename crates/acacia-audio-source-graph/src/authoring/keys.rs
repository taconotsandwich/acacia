use acacia_core::PortDirection;
use acacia_graph::{DescriptorRef, descriptor};

pub const AUDIO_GRAPH_DOMAIN_KEY: &str = "acacia.audio";
pub const AUDIO_GRAPH_DOMAIN_VERSION: u32 = 1;
pub const AUDIO_GRAPH_COMPILER_VERSION: &str = "audio-source-graph-v1";

pub fn audio_graph_domain() -> DescriptorRef {
    descriptor(AUDIO_GRAPH_DOMAIN_KEY).expect("static Audio Graph domain key is valid")
}

/// A node kind is `NODE_PREFIX` and the runtime node's serde tag; a port
/// definition is `PORT_PREFIX`, that tag, the direction, and the runtime pin
/// name, since a node's input and output can share a pin name; a property
/// is `PROPERTY_PREFIX` and the runtime field's path. The runtime definition
/// stays the one schema of what each of those means.
pub struct AudioGraphDescriptorKeys;

impl AudioGraphDescriptorKeys {
    pub const EDGE_AUDIO: &'static str = "acacia.audio.edge.audio";
    pub const EDGE_VALUE: &'static str = "acacia.audio.edge.value";
    pub const EDGE_TRIGGER: &'static str = "acacia.audio.edge.trigger";

    pub const TYPE_AUDIO: &'static str = "acacia.audio.type.audio";
    pub const TYPE_FLOAT: &'static str = "acacia.audio.type.float";
    pub const TYPE_INTEGER: &'static str = "acacia.audio.type.integer";
    pub const TYPE_BOOLEAN: &'static str = "acacia.audio.type.boolean";
    pub const TYPE_TRIGGER: &'static str = "acacia.audio.type.trigger";
    pub const TYPE_STRING: &'static str = "acacia.audio.type.string";
    pub const TYPE_ASSET: &'static str = "acacia.audio.type.asset";
    pub const TYPE_CHOICE: &'static str = "acacia.audio.type.choice";
    pub const TYPE_EFFECT: &'static str = "acacia.audio.type.effect";
    pub const TYPE_MODES: &'static str = "acacia.audio.type.modes";

    pub const NODE_PREFIX: &'static str = "acacia.audio.node.";
    pub const PORT_PREFIX: &'static str = "acacia.audio.port.";
    pub const PROPERTY_PREFIX: &'static str = "acacia.audio.property.";

    /// The node that names one output of the graph's interface. It has no
    /// runtime node of its own; it becomes a `GraphOutput`.
    pub const NODE_OUTPUT: &'static str = "acacia.audio.node.output";
    pub const OUTPUT_KIND: &'static str = "output";
    pub const OUTPUT_PIN: &'static str = "in";

    pub const SIGNAL_AUDIO: &'static str = "acacia.audio.signal.audio";
    pub const SIGNAL_FLOAT: &'static str = "acacia.audio.signal.float";
    pub const SIGNAL_INTEGER: &'static str = "acacia.audio.signal.integer";
    pub const SIGNAL_BOOLEAN: &'static str = "acacia.audio.signal.boolean";
    pub const SIGNAL_TRIGGER: &'static str = "acacia.audio.signal.trigger";

    pub const TEMPLATE_TONE: &'static str = "acacia.audio.template.tone";
    pub const TEMPLATE_EMPTY: &'static str = "acacia.audio.template.empty";

    pub fn node(kind: &str) -> String {
        format!("{}{kind}", Self::NODE_PREFIX)
    }

    pub fn port(kind: &str, direction: PortDirection, pin: &str) -> String {
        format!("{}{pin}", Self::port_prefix(kind, direction))
    }

    /// What every `direction` port definition of a `kind` node starts with.
    pub fn port_prefix(kind: &str, direction: PortDirection) -> String {
        let direction = match direction {
            PortDirection::Input => "in",
            PortDirection::Output => "out",
        };
        format!("{}{kind}.{direction}.", Self::PORT_PREFIX)
    }

    pub fn property(field: &str) -> String {
        format!("{}{field}", Self::PROPERTY_PREFIX)
    }
}
