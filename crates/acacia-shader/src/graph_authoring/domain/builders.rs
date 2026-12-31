//! The descriptor builders the palette's node kinds are made from.

use acacia_core::{AssetId, PortCapacity, PortDirection};
use acacia_graph::{
    DescriptorRef, DynamicPortPolicy, GraphAssetValue, GraphValue, NodeCapabilities, NodeKindDescriptor,
    PortDescriptor, PortFlags, PortOrientation, PropertyChoice, PropertyDescriptor, VariableId, descriptor,
};

use super::Keys;
use super::inputs::Input;

pub(super) fn key_ref(key: &str) -> DescriptorRef {
    descriptor(key).expect("static Shader Graph descriptor is valid")
}

fn port(key: &str, name: &str, direction: PortDirection, data_type: &str) -> PortDescriptor {
    PortDescriptor {
        reference: key_ref(key),
        display_name: name.to_string(),
        direction,
        data_type: key_ref(data_type),
        capacity: match direction {
            PortDirection::Input => PortCapacity::Single,
            PortDirection::Output => PortCapacity::Multi,
        },
        order: 0,
        orientation: PortOrientation::Horizontal,
        default_value: None,
        flags: PortFlags::empty(),
    }
}

pub(super) fn input(key: &str, name: &str, data_type: &str) -> PortDescriptor {
    port(key, name, PortDirection::Input, data_type)
}

pub(super) fn output(key: &str, name: &str, data_type: &str) -> PortDescriptor {
    port(key, name, PortDirection::Output, data_type)
}

pub(super) fn property(key: &str, name: &str, value_type: &str, default: GraphValue) -> PropertyDescriptor {
    PropertyDescriptor {
        reference: key_ref(key),
        display_name: name.to_string(),
        value_type: key_ref(value_type),
        default_value: Some(default),
        required: true,
        choices: Vec::new(),
        blank: None,
        element: None,
        choice_source: None,
    }
}

pub(super) fn choice(key: &str, name: &str) -> PropertyChoice {
    PropertyChoice {
        value: key_ref(key),
        display_name: name.to_string(),
    }
}

pub(super) fn variable_property(key: &str, name: &str) -> PropertyDescriptor {
    PropertyDescriptor {
        reference: key_ref(key),
        display_name: name.to_string(),
        value_type: key_ref(Keys::TYPE_VARIABLE),
        default_value: None,
        required: true,
        choices: Vec::new(),
        blank: Some(GraphValue::Variable(VariableId::NIL)),
        element: None,
        choice_source: None,
    }
}

pub(super) fn asset_property(key: &str, name: &str, value_type: &str) -> PropertyDescriptor {
    PropertyDescriptor {
        reference: key_ref(key),
        display_name: name.to_string(),
        value_type: key_ref(value_type),
        default_value: None,
        required: true,
        choices: Vec::new(),
        blank: Some(GraphValue::Asset(GraphAssetValue {
            asset: AssetId::NIL,
            expected: Some(key_ref(value_type)),
        })),
        element: None,
        choice_source: None,
    }
}

pub(super) fn kind(
    key: &str,
    title: &str,
    category: &str,
    ports: Vec<PortDescriptor>,
    properties: Vec<PropertyDescriptor>,
) -> NodeKindDescriptor {
    NodeKindDescriptor {
        reference: key_ref(key),
        version: acacia_graph::BUILTIN_NODE_KIND_VERSION,
        title: title.to_string(),
        category: category.to_string(),
        icon: None,
        search_terms: Vec::new(),
        documentation: None,
        ports: ports
            .into_iter()
            .zip(0..)
            .map(|(port, order)| PortDescriptor { order, ..port })
            .collect(),
        properties,
        capabilities: NodeCapabilities::SELECTABLE
            | NodeCapabilities::MOVABLE
            | NodeCapabilities::DELETABLE
            | NodeCapabilities::COPYABLE
            | NodeCapabilities::DUPLICABLE,
        dynamic_ports: DynamicPortPolicy::None,
        semantic_parents: Vec::new(),
        view_key: None,
        instance_kind: None,
        ordered_children: false,
    }
}

pub(super) fn geometry_input(key: &str, title: &str, name: &str, data_type: &str) -> NodeKindDescriptor {
    kind(
        key,
        title,
        "Input",
        vec![output(Keys::PORT_OUTPUT, name, data_type)],
        Vec::new(),
    )
}

pub(super) fn math(key: &str, title: &str, inputs: &[(&str, f64)]) -> NodeKindDescriptor {
    let inputs: Vec<_> = inputs.iter().map(|(name, value)| Input::scalar(name, *value)).collect();
    fixed(key, title, "Math", &inputs, "Result", Keys::TYPE_FLOAT)
}

/// A node with named positional inputs and one output.
pub(super) fn fixed(
    key: &str,
    title: &str,
    category: &str,
    inputs: &[Input<'_>],
    output_name: &str,
    output_type: &str,
) -> NodeKindDescriptor {
    const INPUT_KEYS: [&str; 5] = [
        Keys::PORT_INPUT_0,
        Keys::PORT_INPUT_1,
        Keys::PORT_INPUT_2,
        Keys::PORT_INPUT_3,
        Keys::PORT_INPUT_4,
    ];
    let mut ports: Vec<_> = inputs
        .iter()
        .enumerate()
        .map(|(index, input)| input.port(INPUT_KEYS[index]))
        .collect();
    ports.push(output(Keys::PORT_OUTPUT, output_name, output_type));
    kind(key, title, category, ports, Vec::new())
}

pub(super) fn input_default(key: &str, name: &str, ty: &str, value: GraphValue) -> PortDescriptor {
    PortDescriptor {
        default_value: Some(value),
        ..input(key, name, ty)
    }
}
