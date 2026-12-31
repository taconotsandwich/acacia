use std::collections::HashSet;

use acacia_core::PortDirection;
use acacia_graph::{GraphDiagnostic, GraphElementId, GraphNode, GraphPort, GraphValue, descriptor};

use super::nodes::{NodeCategory, NodePlan};
use super::ports::{PortExpectation, port_type};
use crate::graph_authoring::ShaderGraphDescriptorKeys as Keys;
use crate::graph_compiler::{CustomFn, NodeKind, PortType};

pub(super) fn plan_node(node: &GraphNode) -> Result<NodePlan, Box<GraphDiagnostic>> {
    let inputs = ordered_inputs(node);
    let outputs: Vec<_> = node
        .ports
        .iter()
        .filter(|port| port.direction == PortDirection::Output)
        .collect();
    let [output] = outputs.as_slice() else {
        return Err(node_error(node, "custom functions require exactly one typed output"));
    };
    if output_name(output).is_none() {
        return Err(port_error(
            output,
            "custom output definition must end in a WGSL output name",
        ));
    }
    let output_type = numeric_type(output)?;
    let mut orders = HashSet::new();
    let mut names = HashSet::new();
    let mut arguments = Vec::new();
    let mut input_types = Vec::new();
    for port in inputs {
        let name = input_name(port)
            .ok_or_else(|| port_error(port, "custom input definition must end in a WGSL parameter name"))?;
        if !orders.insert(port.order) {
            return Err(port_error(port, "custom inputs must have distinct orders"));
        }
        if !names.insert(name) {
            return Err(port_error(port, "custom inputs must have distinct parameter names"));
        }
        let ty = numeric_type(port)?;
        arguments.push(format!("{name}: {}", wgsl_type(ty)));
        input_types.push(ty);
    }
    let body = node
        .properties
        .get(&descriptor(Keys::PROPERTY_FUNCTION_BODY).expect("static property").key)
        .and_then(|value| match value {
            GraphValue::String(body) => Some(body),
            _ => None,
        })
        .ok_or_else(|| body_error(node, "expected a WGSL function body"))?;
    let fn_name = format!("sg_custom_{}", node.id.value().simple());
    let wgsl = format!(
        "fn {fn_name}({}) -> {} {{\n{body}\n}}\n",
        arguments.join(", "),
        wgsl_type(output_type)
    );
    validate_body(node, &wgsl)?;
    Ok(NodePlan {
        kind: NodeKind::CustomFunction(CustomFn {
            fn_name,
            wgsl,
            inputs: input_types,
            output: output_type,
        }),
        category: NodeCategory::Custom,
        master: None,
    })
}

pub(super) fn port_semantic(node: &GraphNode, port: &GraphPort) -> Option<(PortDirection, u32, PortExpectation)> {
    let ty = port_type(&port.data_type)?;
    let index = match port.direction {
        PortDirection::Input => {
            u32::try_from(ordered_inputs(node).iter().position(|input| input.id == port.id)?).ok()?
        }
        PortDirection::Output if output_name(port).is_some() => 0,
        _ => return None,
    };
    Some((port.direction, index, PortExpectation::Exact(ty)))
}

fn ordered_inputs(node: &GraphNode) -> Vec<&GraphPort> {
    let mut inputs: Vec<_> = node
        .ports
        .iter()
        .filter(|port| port.direction == PortDirection::Input)
        .collect();
    inputs.sort_by_key(|port| port.order);
    inputs
}

fn input_name(port: &GraphPort) -> Option<&str> {
    wgsl_port_name(port, Keys::PORT_CUSTOM_INPUT_PREFIX)
}

fn output_name(port: &GraphPort) -> Option<&str> {
    wgsl_port_name(port, Keys::PORT_CUSTOM_OUTPUT_PREFIX)
}

fn wgsl_port_name<'a>(port: &'a GraphPort, prefix: &str) -> Option<&'a str> {
    let name = port.definition.key.as_str().strip_prefix(prefix)?.strip_prefix('.')?;
    let mut chars = name.chars();
    let first = chars.next()?;
    (matches!(first, 'a'..='z' | 'A'..='Z' | '_') && chars.all(|c| c.is_ascii_alphanumeric() || c == '_'))
        .then_some(name)
}

fn numeric_type(port: &GraphPort) -> Result<PortType, Box<GraphDiagnostic>> {
    match port_type(&port.data_type) {
        Some(ty @ (PortType::Float | PortType::Vec2 | PortType::Vec3 | PortType::Vec4 | PortType::Color)) => Ok(ty),
        _ => Err(port_error(
            port,
            "custom functions support Float, Vec2, Vec3, Vec4 and Color ports",
        )),
    }
}

fn wgsl_type(ty: PortType) -> &'static str {
    match ty {
        PortType::Float => "f32",
        PortType::Vec2 => "vec2<f32>",
        PortType::Vec3 => "vec3<f32>",
        PortType::Vec4 | PortType::Color => "vec4<f32>",
        _ => unreachable!("custom port type is validated"),
    }
}

fn validate_body(node: &GraphNode, wgsl: &str) -> Result<(), Box<GraphDiagnostic>> {
    let module = naga::front::wgsl::parse_str(wgsl).map_err(|error| body_error(node, error.emit_to_string(wgsl)))?;
    if module.functions.len() != 1
        || !module.entry_points.is_empty()
        || !module.global_variables.is_empty()
        || !module.constants.is_empty()
        || !module.overrides.is_empty()
        || module.types.iter().any(|(_, ty)| ty.name.is_some())
    {
        return Err(body_error(
            node,
            "expected only a function body, without module declarations",
        ));
    }
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .map_err(|error| body_error(node, format!("invalid custom function: {error:?}")))?;
    Ok(())
}

fn port_error(port: &GraphPort, message: &str) -> Box<GraphDiagnostic> {
    Box::new(GraphDiagnostic::error("shader.custom_port", message).with_element(GraphElementId::Port(port.id)))
}

fn node_error(node: &GraphNode, message: &str) -> Box<GraphDiagnostic> {
    Box::new(GraphDiagnostic::error("shader.custom_signature", message).with_element(GraphElementId::Node(node.id)))
}

fn body_error(node: &GraphNode, message: impl Into<String>) -> Box<GraphDiagnostic> {
    let mut diagnostic =
        GraphDiagnostic::error("shader.custom_body", message).with_element(GraphElementId::Node(node.id));
    diagnostic.property = Some(descriptor(Keys::PROPERTY_FUNCTION_BODY).expect("static property"));
    Box::new(diagnostic)
}
