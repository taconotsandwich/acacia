//! Lowers a graph's Input variables to the material properties its shader
//! declares.

use std::collections::HashMap;

use acacia_core::VariableScope;
use acacia_graph::{GraphCompileContext, GraphDiagnostic, GraphDiagnostics, GraphDocument, GraphElementId, VariableId};

use crate::graph_compiler::{PortType, PropertyIR};

use super::defaults::property_default;
use super::ports::port_type;
use super::textures;

/// A graph's material properties in declaration order, and the type each
/// Input variable lowered to.
pub(super) struct LoweredParameters {
    pub(super) properties: Vec<PropertyIR>,
    pub(super) variable_types: HashMap<VariableId, PortType>,
}

/// Lowers every Input variable, in `(order, id)` order, pushing a diagnostic
/// for each one that cannot be a material property and leaving it out.
pub(super) fn lower_parameters(
    graph: &GraphDocument,
    context: &mut GraphCompileContext<'_>,
    diagnostics: &mut GraphDiagnostics,
) -> LoweredParameters {
    let mut properties = Vec::new();
    let mut variable_types = HashMap::new();
    let mut variables = graph
        .variables
        .iter()
        .filter(|variable| variable.scope == VariableScope::Input)
        .collect::<Vec<_>>();
    variables.sort_by_key(|variable| (variable.order, variable.id));

    let mut property_names = HashMap::<&str, VariableId>::new();
    for variable in variables {
        let Some(ty) = port_type(&variable.data_type) else {
            diagnostics.push(
                GraphDiagnostic::error(
                    "shader.parameter_type",
                    format!(
                        "parameter '{}' has unsupported type '{}'",
                        variable.name, variable.data_type.key
                    ),
                )
                .with_element(GraphElementId::Variable(variable.id)),
            );
            continue;
        };
        if !parameter_type_supported(ty) {
            diagnostics.push(
                GraphDiagnostic::error(
                    "shader.parameter_type",
                    format!(
                        "parameter '{}' has unsupported Shader Graph type '{}'",
                        variable.name, variable.data_type.key
                    ),
                )
                .with_element(GraphElementId::Variable(variable.id)),
            );
            continue;
        }
        if let Some(first) = property_names.insert(variable.name.as_str(), variable.id) {
            diagnostics.push(
                GraphDiagnostic::error(
                    "shader.duplicate_parameter",
                    format!(
                        "parameter name '{}' is already used by variable {}",
                        variable.name, first
                    ),
                )
                .with_element(GraphElementId::Variable(variable.id)),
            );
            continue;
        }

        let default_value = match property_default(variable, ty, context) {
            Ok(default_value) => default_value,
            Err(diagnostic) => {
                diagnostics.push(*diagnostic);
                None
            }
        };
        let texture_color_space = match textures::color_space(variable, ty) {
            Ok(color_space) => Some(color_space),
            Err(diagnostic) => {
                diagnostics.push(*diagnostic);
                None
            }
        };
        let texture_wrap_mode = match textures::wrap_mode(variable, ty) {
            Ok(wrap_mode) => Some(wrap_mode),
            Err(diagnostic) => {
                diagnostics.push(*diagnostic);
                None
            }
        };
        let (Some(texture_color_space), Some(texture_wrap_mode)) = (texture_color_space, texture_wrap_mode) else {
            continue;
        };
        variable_types.insert(variable.id, ty);
        properties.push(PropertyIR {
            name: variable.name.clone(),
            port_type: ty,
            default_value,
            texture_color_space,
            texture_wrap_mode,
        });
    }
    LoweredParameters {
        properties,
        variable_types,
    }
}

fn parameter_type_supported(ty: PortType) -> bool {
    matches!(
        ty,
        PortType::Float
            | PortType::Vec2
            | PortType::Vec3
            | PortType::Vec4
            | PortType::Color
            | PortType::Int
            | PortType::UInt
            | PortType::Bool
            | PortType::Texture2D
    )
}
