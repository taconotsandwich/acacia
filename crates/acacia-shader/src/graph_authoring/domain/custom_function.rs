use acacia_graph::{DynamicPortPolicy, GraphValue, NodeKindDescriptor, PortFlags};

use super::Keys;
use super::builders::{input_default, kind, output, property};

pub(super) fn node_kind() -> NodeKindDescriptor {
    let mut definition = kind(
        Keys::NODE_CUSTOM_FUNCTION,
        "Custom Function",
        "Custom",
        vec![
            input_default(Keys::PORT_CUSTOM_INPUT_A, "A", Keys::TYPE_FLOAT, GraphValue::F64(0.0)),
            output(Keys::PORT_CUSTOM_OUTPUT_RESULT, "Result", Keys::TYPE_FLOAT),
        ],
        vec![property(
            Keys::PROPERTY_FUNCTION_BODY,
            "Function Body",
            "acacia.shader.type.wgsl",
            GraphValue::String("return a;".to_string()),
        )],
    );
    definition.dynamic_ports = DynamicPortPolicy::InputsAndOutputs;
    for port in &mut definition.ports {
        port.flags |= PortFlags::DYNAMIC;
    }
    definition
}
