//! What the node palette offers. A kind's entry in the domain schema describes
//! the runtime node, with `signal` a property; a port's type never changes once
//! the node exists, so a kind that passes a signal through has one entry per
//! signal it can carry, each creating that same kind. Every property a control
//! edits starts authored, because the graph panel shows only what a node holds.

use acacia_binary::{Table, Value};
use acacia_core::AssetId;
use acacia_graph::{GraphAssetValue, GraphSchema, GraphSchemaProvider, GraphValue, NodeKindDescriptor};

use super::{AudioGraphSchema, Keys, count, key_ref};

impl AudioGraphSchema {
    /// The schema an editor builds graphs with: the domain's own, whose node
    /// kinds are all here, with the palette's entries added.
    pub fn palette(&self) -> GraphSchema {
        let mut schema = self.schema();
        schema.nodes = palette_entries(schema.nodes);
        schema
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Carried {
    Float,
    Integer,
    Boolean,
    Trigger,
    Audio,
}

const SCALARS: &[Carried] = &[Carried::Float, Carried::Integer, Carried::Boolean];
const SIGNALS: &[Carried] = &[
    Carried::Float,
    Carried::Integer,
    Carried::Boolean,
    Carried::Trigger,
    Carried::Audio,
];

/// A kind that passes a signal through.
struct Carrier {
    kind: &'static str,
    /// The pins whose type is the signal the node carries.
    pins: &'static [&'static str],
    /// What the domain schema's own entry carries.
    declared: Carried,
    carries: &'static [Carried],
}

const CARRIERS: [Carrier; 6] = [
    Carrier {
        kind: "input",
        pins: &["out"],
        declared: Carried::Float,
        carries: SIGNALS,
    },
    Carrier {
        kind: Keys::OUTPUT_KIND,
        pins: &[Keys::OUTPUT_PIN],
        declared: Carried::Audio,
        carries: SIGNALS,
    },
    Carrier {
        kind: "constant",
        pins: &["out"],
        declared: Carried::Float,
        carries: SCALARS,
    },
    Carrier {
        kind: "select",
        pins: &["a", "b", "out"],
        declared: Carried::Float,
        carries: SIGNALS,
    },
    Carrier {
        kind: "delay",
        pins: &["in", "out"],
        declared: Carried::Float,
        carries: SIGNALS,
    },
    Carrier {
        kind: "sample_hold",
        pins: &["value", "out"],
        declared: Carried::Float,
        carries: SCALARS,
    },
];

impl Carried {
    fn tag(self) -> &'static str {
        match self {
            Self::Float => "float",
            Self::Integer => "integer",
            Self::Boolean => "boolean",
            Self::Trigger => "trigger",
            Self::Audio => "audio",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Float => "Float",
            Self::Integer => "Integer",
            Self::Boolean => "Boolean",
            Self::Trigger => "Trigger",
            Self::Audio => "Audio",
        }
    }

    fn data_type(self) -> &'static str {
        match self {
            Self::Float => Keys::TYPE_FLOAT,
            Self::Integer => Keys::TYPE_INTEGER,
            Self::Boolean => Keys::TYPE_BOOLEAN,
            Self::Trigger => Keys::TYPE_TRIGGER,
            Self::Audio => Keys::TYPE_AUDIO,
        }
    }

    fn signal(self) -> &'static str {
        match self {
            Self::Float => Keys::SIGNAL_FLOAT,
            Self::Integer => Keys::SIGNAL_INTEGER,
            Self::Boolean => Keys::SIGNAL_BOOLEAN,
            Self::Trigger => Keys::SIGNAL_TRIGGER,
            Self::Audio => Keys::SIGNAL_AUDIO,
        }
    }

    /// What a value of this signal starts at, for the signals that hold one.
    fn zero(self) -> Option<GraphValue> {
        match self {
            Self::Float => Some(GraphValue::F64(0.0)),
            Self::Integer => Some(GraphValue::I64(0)),
            Self::Boolean => Some(GraphValue::Bool(false)),
            Self::Trigger | Self::Audio => None,
        }
    }

    /// What an output of this signal is called in a new node. `audio` and
    /// `finished` are the names playback looks for.
    fn output_name(self) -> &'static str {
        match self {
            Self::Audio => "audio",
            Self::Trigger => "finished",
            Self::Float | Self::Integer | Self::Boolean => "value",
        }
    }
}

fn palette_entries(kinds: Vec<NodeKindDescriptor>) -> Vec<NodeKindDescriptor> {
    let mut entries = Vec::with_capacity(kinds.len());
    for kind in kinds {
        let Some(carrier) = CARRIERS
            .iter()
            .find(|carrier| kind.reference.key.as_str() == Keys::node(carrier.kind))
        else {
            entries.push(authored(kind));
            continue;
        };
        for carried in carrier.carries {
            entries.push(authored(carrying(&kind, carrier, *carried)));
        }
    }
    entries
}

/// `kind` carrying `carried`. The entry for what `kind` already declares keeps
/// its key, so a node of that kind still finds its descriptor.
fn carrying(kind: &NodeKindDescriptor, carrier: &Carrier, carried: Carried) -> NodeKindDescriptor {
    let mut entry = kind.clone();
    entry.title = format!("{} ({})", kind.title, carried.title());
    if carried != carrier.declared {
        entry.reference = key_ref(&format!("{}.{}", kind.reference.key, carried.tag()));
        entry.instance_kind = Some(kind.reference.clone());
    }
    for port in &mut entry.ports {
        let is_carried = carrier
            .pins
            .iter()
            .any(|pin| port.reference.key.as_str() == Keys::port(carrier.kind, port.direction, pin));
        if is_carried {
            port.data_type = key_ref(carried.data_type());
        }
    }
    for property in &mut entry.properties {
        let field = property.reference.key.as_str();
        if field == Keys::property("signal") {
            property.default_value = Some(GraphValue::Enum(key_ref(carried.signal()).key));
        } else if field == Keys::property("channels") {
            property.default_value = match carried {
                Carried::Audio => count(1),
                _ => None,
            };
        } else if field == Keys::property("default")
            || field == Keys::property("value")
            || field == Keys::property("initial")
        {
            property.default_value = carried.zero();
            property.value_type = key_ref(carried.data_type());
        } else if carrier.kind == Keys::OUTPUT_KIND && field == Keys::property("name") {
            property.default_value = Some(GraphValue::String(carried.output_name().to_string()));
        }
    }
    entry
}

/// `kind` with the properties it can only hold as a table or an asset authored,
/// so each has a row to edit.
fn authored(mut kind: NodeKindDescriptor) -> NodeKindDescriptor {
    for property in &mut kind.properties {
        match property.value_type.key.as_str() {
            Keys::TYPE_ASSET => {
                property.default_value = Some(GraphValue::Asset(GraphAssetValue {
                    asset: AssetId::NIL,
                    expected: None,
                }));
            }
            Keys::TYPE_MODES => property.default_value = Some(typed(Value::Array(Vec::new()))),
            Keys::TYPE_EFFECT => property.default_value = Some(typed(unity_effect())),
            _ => {}
        }
    }
    kind
}

/// The effect a new node holds, as text an author can edit in its row.
fn unity_effect() -> Value {
    let table = |key: &str, value| Value::Table(Table::from([(key.to_string(), value)]));
    table("effect", table("type", Value::String("Gain".to_string())))
}

/// A value the graph panel edits as text, in the runtime's serde form.
fn typed(value: Value) -> GraphValue {
    GraphValue::Opaque(acacia_binary::from_value(value).expect("a static table is valid"))
}

#[cfg(test)]
#[path = "../../tests/source_graph/authoring/schema/palette.rs"]
mod tests;
