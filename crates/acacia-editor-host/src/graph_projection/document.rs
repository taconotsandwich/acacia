//! What belongs to a graph rather than to one of its elements: the rows of its
//! settings and variables, and the plane a selected node places its list elements
//! on, all of it declared by the domain's schema.

use acacia_graph::{DescriptorRef, GraphListValue, GraphPointSurface, GraphValue};

use super::properties::{classify_property_row, field_rows, graph_value_text, property_fields};
use super::*;

/// The property a variable's name row commits to.
pub const VARIABLE_NAME: &str = "name";
/// The property a variable's default row commits to.
const VARIABLE_DEFAULT: &str = "default";

const NO_RECT: GraphRect = GraphRect {
    x: 0.0,
    y: 0.0,
    width: 0.0,
    height: 0.0,
};

/// A type a new variable can be, as the button that adds one reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphVariableTypeProjection {
    pub data_type: String,
    pub label: String,
}

/// The types of variable `schema` lets a graph hold.
pub fn graph_variable_types(schema: Option<&GraphSchema>) -> Vec<GraphVariableTypeProjection> {
    schema.map_or_else(Vec::new, |schema| {
        schema
            .variable_types
            .iter()
            .map(|declared| GraphVariableTypeProjection {
                data_type: declared.data_type.key.to_string(),
                label: declared.display_name.clone(),
            })
            .collect()
    })
}

impl GraphProjection {
    /// Add the rows of `graph`'s settings and variables. A variable's rows name
    /// it: its name, under the label of its type, then the default it holds.
    pub(crate) fn add_document_rows(
        &mut self,
        graph: &GraphDocument,
        schema: Option<&GraphSchema>,
    ) {
        let Some(schema) = schema else {
            return;
        };
        let start = self.properties.len();
        self.properties.extend(field_rows(
            graph.id.uuid(),
            property_fields(&graph.settings, &schema.settings),
            &graph.settings,
            NO_RECT,
            0.0,
            &graph.variables,
        ));
        self.settings = start..self.properties.len();
        let start = self.properties.len();
        if !schema.variable_types.is_empty() {
            let mut variables = graph.variables.iter().collect::<Vec<_>>();
            variables.sort_by_key(|variable| variable.order);
            for variable in variables {
                let row = |value: &GraphValue, property: &str, label: String| {
                    let key = &variable.data_type.key;
                    let mut row =
                        classify_property_row(variable.id.uuid(), key, value, 0.0, 0.0, 0.0);
                    row.property = property.to_string();
                    row.label = label;
                    row
                };
                let label = schema
                    .variable_types
                    .iter()
                    .find(|declared| declared.data_type.key == variable.data_type.key)
                    .map_or_else(
                        || descriptor_label(&variable.data_type.key).to_string(),
                        |declared| declared.display_name.clone(),
                    );
                let mut name = row(
                    &GraphValue::String(variable.name.clone()),
                    VARIABLE_NAME,
                    label,
                );
                name.removable = true;
                self.properties.push(name);
                if let Some(default) = &variable.default_value {
                    self.properties
                        .push(row(default, VARIABLE_DEFAULT, "Default".to_string()));
                }
            }
        }
        self.variables = start..self.properties.len();
        // A slider's gesture addresses a position on the graph surface.
        for row in &mut self.properties[self.settings.start..] {
            if row.control_kind == "slider" {
                row.control_kind = "text";
            }
        }
    }
}

/// One element of a list, placed on a plane.
#[derive(Debug, Clone, PartialEq)]
pub struct GraphPlanePoint {
    pub index: usize,
    /// The text of the field the surface labels points by, empty when unset.
    pub label: String,
    /// Whether `label` holds an asset id, which reads as that asset's name.
    pub label_asset: bool,
    pub position: [f64; 2],
    /// Where in the plane it stands, each axis `0..=1` with y upward.
    pub normalized: [f32; 2],
}

/// The surface that places a selected node's list elements as points, spanning
/// the ranges its schema names. A point authored outside a range widens what the
/// plane shows, so it can still be reached.
#[derive(Debug, Clone, PartialEq)]
pub struct GraphPointPlane {
    pub node: NodeId,
    pub list: String,
    pub position: String,
    pub two_axes: bool,
    pub x_range: [f64; 2],
    pub y_range: [f64; 2],
    pub range_rows: Vec<GraphPropertyProjection>,
    pub points: Vec<GraphPlanePoint>,
}

/// The plane of the one node `selected` names, when its kind declares one.
pub fn graph_point_plane(
    graph: &GraphDocument,
    schema: Option<&GraphSchema>,
    selected: &[GraphElementId],
) -> Option<GraphPointPlane> {
    let [GraphElementId::Node(node)] = selected else {
        return None;
    };
    let node = graph.node(*node)?;
    let schema = schema?;
    let surface = schema
        .point_surfaces
        .iter()
        .find(|surface| surface.node_kind.key == node.kind.key)?;
    let declared = &schema.node_kind(&node.kind.key)?.properties;
    let field = |property: &DescriptorRef| {
        node.properties.get(&property.key).cloned().or_else(|| {
            declared
                .iter()
                .find(|declared| declared.reference.key == property.key)?
                .field_value()
        })
    };
    let GraphValue::List(list) = field(&surface.list)? else {
        return None;
    };
    let range = |property: Option<&DescriptorRef>| match property.and_then(field) {
        Some(GraphValue::Vec2(range)) => range,
        _ => [0.0, 1.0],
    };
    let positions = element_positions(&list, surface);
    let x_range = widened(
        range(Some(&surface.x_range)),
        positions.iter().map(|p| p.1[0]),
    );
    let y_range = widened(
        range(surface.y_range.as_ref()),
        positions.iter().map(|p| p.1[1]),
    );
    let points = positions
        .into_iter()
        .map(|(index, position, label, label_asset)| GraphPlanePoint {
            index,
            label,
            label_asset,
            position,
            normalized: [
                normalized(position[0], x_range),
                if surface.y_range.is_some() {
                    normalized(position[1], y_range)
                } else {
                    0.5
                },
            ],
        })
        .collect();
    let mut ranges = property_fields(&node.properties, declared);
    ranges.retain(|field| {
        *field.key == surface.x_range.key
            || surface
                .y_range
                .as_ref()
                .is_some_and(|y_range| *field.key == y_range.key)
    });
    Some(GraphPointPlane {
        node: node.id,
        list: surface.list.key.to_string(),
        position: surface.position.clone(),
        two_axes: surface.y_range.is_some(),
        x_range,
        y_range,
        range_rows: field_rows(
            node.id.uuid(),
            ranges,
            &node.properties,
            NO_RECT,
            0.0,
            &graph.variables,
        ),
        points,
    })
}

/// The index, position and label of each element holding a position, and whether
/// that label is an asset's id.
fn element_positions(
    list: &GraphListValue,
    surface: &GraphPointSurface,
) -> Vec<(usize, [f64; 2], String, bool)> {
    list.values
        .iter()
        .enumerate()
        .filter_map(|(index, element)| {
            let GraphValue::Map(map) = element else {
                return None;
            };
            let position = match map.values.get(&surface.position)? {
                GraphValue::F64(x) => [*x, 0.0],
                GraphValue::Vec2(position) => *position,
                _ => return None,
            };
            let label = surface
                .label
                .as_ref()
                .and_then(|field| map.values.get(field))
                .filter(|value| !value.is_nil_reference());
            let label_asset = matches!(label, Some(GraphValue::Asset(_)));
            let label = label.map_or_else(String::new, graph_value_text);
            Some((index, position, label, label_asset))
        })
        .collect()
}

fn widened(range: [f64; 2], samples: impl Iterator<Item = f64>) -> [f64; 2] {
    samples.fold(range, |[min, max], sample| {
        [min.min(sample), max.max(sample)]
    })
}

fn normalized(value: f64, [min, max]: [f64; 2]) -> f32 {
    if max > min {
        ((value - min) / (max - min)) as f32
    } else {
        0.5
    }
}
