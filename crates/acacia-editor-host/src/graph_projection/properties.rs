//! The property panel of a projected node: which fields it shows, and the native
//! control row each one becomes, a list followed by one row per element.

use std::borrow::Cow;

use acacia_core::AssetId;
use acacia_graph::{
    GraphEdge, GraphListValue, GraphValue, GraphVariable, PropertyDescriptor, PropertyMap,
};
use uuid::Uuid;

use super::*;

/// Parts an element row's property. Descriptor keys take no control characters,
/// so no property of its own reads as an element.
const LIST_ELEMENT_SEPARATOR: char = '\n';

/// The list property, element index and path of fields into a map element that
/// an element row's `property` names.
pub fn list_element(property: &str) -> Option<(&str, usize, Vec<&str>)> {
    let mut parts = property.split(LIST_ELEMENT_SEPARATOR);
    let list = parts.next()?;
    let index = parts.next()?.parse().ok()?;
    Some((list, index, parts.collect()))
}

fn component_layout(value: &GraphValue) -> Option<(&'static [&'static str], bool)> {
    match value {
        GraphValue::Vec2(_) => Some((&["x", "y"], false)),
        GraphValue::Vec3(_) => Some((&["x", "y", "z"], false)),
        GraphValue::Vec4(_) => Some((&["x", "y", "z", "w"], false)),
        GraphValue::Rect(_) => Some((&["x", "y", "w", "h"], false)),
        GraphValue::Color(_) => Some((&["r", "g", "b", "a"], true)),
        _ => None,
    }
}

/// The current components of a multi-component value as a slice, or `None` for
/// value kinds without editable components.
pub(super) fn component_values(value: &GraphValue) -> Option<&[f64]> {
    match value {
        GraphValue::Vec2(value) => Some(&value[..]),
        GraphValue::Vec3(value) => Some(&value[..]),
        GraphValue::Vec4(value) | GraphValue::Color(value) | GraphValue::Rect(value) => {
            Some(&value[..])
        }
        _ => None,
    }
}

/// Quantize a `[f64; 4]` color (0..1 per channel) into straight `[r, g, b, a]`
/// bytes for the property row's display-only swatch. Out-of-range channels clamp.
fn swatch_rgba(color: &[f64; 4]) -> [u8; 4] {
    let channel = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    [
        channel(color[0]),
        channel(color[1]),
        channel(color[2]),
        channel(color[3]),
    ]
}

/// Vertical offset (from the node's top) at which the property panel begins. It
/// clears the taller of the input/output port stacks so property rows never
/// overlap ports.
pub(super) fn property_panel_top(node: &GraphNode) -> f32 {
    let inputs = node
        .ports
        .iter()
        .filter(|port| port.direction == PortDirection::Input)
        .count();
    let outputs = node
        .ports
        .iter()
        .filter(|port| port.direction == PortDirection::Output)
        .count();
    let port_rows = inputs.max(outputs).max(1) as f32;
    NODE_HEADER_HEIGHT + 18.0 + port_rows * PORT_ROW_HEIGHT
}

/// One row of a node's or edge's property panel: a value it holds, or a field its
/// schema declares that it does not hold yet.
pub(super) struct PropertyField<'a> {
    pub(super) key: &'a DescriptorKey,
    value: Cow<'a, GraphValue>,
    declared: Option<&'a PropertyDescriptor>,
    /// The owner holds no value and the schema names no default, so `value` only
    /// gives the field its shape and the row reads empty.
    blank: bool,
}

/// The fields a node shows, ascending by descriptor key.
fn node_fields<'a>(node: &'a GraphNode, schema: Option<&'a GraphSchema>) -> Vec<PropertyField<'a>> {
    let declared = schema
        .and_then(|schema| schema.node_kind(&node.kind.key))
        .map_or(&[][..], |kind| &kind.properties[..]);
    property_fields(&node.properties, declared)
}

/// The fields an edge shows, ascending by descriptor key.
fn edge_fields<'a>(edge: &'a GraphEdge, schema: Option<&'a GraphSchema>) -> Vec<PropertyField<'a>> {
    let declared = schema
        .and_then(|schema| schema.edge_kind(&edge.kind.key))
        .map_or(&[][..], |kind| &kind.properties[..]);
    property_fields(&edge.properties, declared)
}

pub(super) fn property_fields<'a>(
    properties: &'a PropertyMap,
    declared: &'a [PropertyDescriptor],
) -> Vec<PropertyField<'a>> {
    let mut fields: Vec<_> = properties
        .iter()
        .map(|(key, value)| PropertyField {
            key,
            value: Cow::Borrowed(value),
            declared: declared
                .iter()
                .find(|declared| &declared.reference.key == key),
            blank: false,
        })
        .collect();
    fields.extend(
        declared
            .iter()
            .filter(|declared| !properties.contains_key(&declared.reference.key))
            .filter_map(|declared| {
                Some(PropertyField {
                    key: &declared.reference.key,
                    value: Cow::Owned(declared.field_value()?),
                    declared: Some(declared),
                    blank: declared.default_value.is_none(),
                })
            }),
    );
    fields.sort_by_key(|field| field.key);
    fields
}

/// How many rows fields take: one each, plus what each list element takes.
fn row_count(fields: &[PropertyField<'_>]) -> usize {
    fields
        .iter()
        .map(|field| match field.value.as_ref() {
            GraphValue::List(list) => 1 + list.values.iter().map(element_row_count).sum::<usize>(),
            _ => 1,
        })
        .sum()
}

/// One row, plus one per field of a map, its own maps counted the same way.
fn element_row_count(element: &GraphValue) -> usize {
    match element {
        GraphValue::Map(map) => 1 + map.values.values().map(element_row_count).sum::<usize>(),
        _ => 1,
    }
}

pub(super) fn property_row_count(node: &GraphNode, schema: Option<&GraphSchema>) -> usize {
    row_count(&node_fields(node, schema))
}

pub(super) fn edge_property_row_count(edge: &GraphEdge, schema: Option<&GraphSchema>) -> usize {
    row_count(&edge_fields(edge, schema))
}

/// Flat property rows for one node, ascending by descriptor key, each list followed
/// by its elements in order. Geometry is absolute surface space: the row insets the
/// node rect by 8px on each side and steps down by `PROPERTY_ROW_HEIGHT` below
/// `property_panel_top`. Pure and unit-testable; the push side merely copies fields
/// onto `GraphPropertyRow`.
pub(super) fn node_property_rows(
    node: &GraphNode,
    layout: GraphRect,
    schema: Option<&GraphSchema>,
    variables: &[GraphVariable],
) -> Vec<GraphPropertyProjection> {
    field_rows(
        node.id.uuid(),
        node_fields(node, schema),
        &node.properties,
        layout,
        property_panel_top(node),
        variables,
    )
}

/// Flat property rows for one edge's card, below its header.
pub(super) fn edge_property_rows(
    edge: &GraphEdge,
    card: GraphRect,
    schema: Option<&GraphSchema>,
    variables: &[GraphVariable],
) -> Vec<GraphPropertyProjection> {
    field_rows(
        edge.id.uuid(),
        edge_fields(edge, schema),
        &edge.properties,
        card,
        NODE_HEADER_HEIGHT + 4.0,
        variables,
    )
}

/// Where a run of rows lands, and the rows so far.
struct RowStack<'a> {
    owner: Uuid,
    x: f32,
    top: f32,
    width: f32,
    variables: &'a [GraphVariable],
    rows: Vec<GraphPropertyProjection>,
}

impl RowStack<'_> {
    fn row(&self, key: &DescriptorKey, value: &GraphValue) -> GraphPropertyProjection {
        let y = self.top + self.rows.len() as f32 * PROPERTY_ROW_HEIGHT;
        classify_property_row(self.owner, key, value, self.x, y, self.width)
    }

    /// One element's row, then a row per field when it is a map. An enum or
    /// nested list has no element control of its own, since their popups and
    /// buttons address a whole property, so they read as text. A field reads as
    /// text rather than a slider, whose gesture addresses the whole element.
    fn add_element(
        &mut self,
        key: &DescriptorKey,
        property: String,
        label: String,
        list_index: i32,
        element: &GraphValue,
    ) {
        let mut row = self.row(key, element);
        row.property = property.clone();
        row.label = label;
        row.list_index = list_index;
        match element {
            GraphValue::Map(_) => {
                row.control_kind = "header";
                row.value.clear();
            }
            GraphValue::List(list) => {
                row.control_kind = "text";
                row.value = element_list_text(list);
            }
            GraphValue::Enum(_) => {
                row.control_kind = "text";
                row.value = graph_value_text(element);
            }
            GraphValue::F64(_) if list_index < 0 => row.control_kind = "text",
            _ => name_variable(&mut row, element, self.variables),
        }
        self.rows.push(row);
        if let GraphValue::Map(map) = element {
            for (field, value) in &map.values {
                self.add_element(
                    key,
                    format!("{property}{LIST_ELEMENT_SEPARATOR}{field}"),
                    field_label(field),
                    -1,
                    value,
                );
            }
        }
    }
}

/// A list of strings reads as the comma-separated text it edits as. Any other
/// list has no text form, so its row only counts it.
fn element_list_text(list: &GraphListValue) -> String {
    let strings = list
        .values
        .iter()
        .map(|value| match value {
            GraphValue::String(value) => Some(value.as_str()),
            _ => None,
        })
        .collect::<Option<Vec<_>>>();
    match strings {
        Some(strings) => strings.join(", "),
        None => format!("{} values", list.values.len()),
    }
}

pub(super) fn field_rows(
    owner: Uuid,
    fields: Vec<PropertyField<'_>>,
    properties: &PropertyMap,
    layout: GraphRect,
    top: f32,
    variables: &[GraphVariable],
) -> Vec<GraphPropertyProjection> {
    let mut stack = RowStack {
        owner,
        x: layout.x + 8.0,
        top: layout.y + top,
        width: layout.width - 16.0,
        variables,
        rows: Vec::new(),
    };
    for field in fields {
        let mut row = stack.row(field.key, &field.value);
        if let Some(declared) = field.declared {
            apply_declared_names(&mut row, declared, &field.value);
            if row.control_kind == "text" && picks_from_reference(declared, properties) {
                row.control_kind = "enum";
            }
        }
        // A list's row counts its elements, and a blank list has none to hide.
        if field.blank && !matches!(field.value.as_ref(), GraphValue::List(_)) {
            row.value.clear();
        }
        name_variable(&mut row, &field.value, variables);
        stack.rows.push(row);
        if let GraphValue::List(list) = field.value.as_ref() {
            for (index, element) in list.values.iter().enumerate() {
                stack.add_element(
                    field.key,
                    format!("{}{LIST_ELEMENT_SEPARATOR}{index}", field.key),
                    format!("Element {index}"),
                    index as i32,
                    element,
                );
            }
        }
    }
    stack.rows
}

/// Whether a field offers what an asset its owner references declares. With no
/// reference there is nothing to read, so its value stays free text.
fn picks_from_reference(declared: &PropertyDescriptor, properties: &PropertyMap) -> bool {
    declared.choice_source.as_ref().is_some_and(|source| {
        source.from.iter().any(|from| {
            properties.get(from).is_some_and(|held| {
                matches!(held, GraphValue::Asset(_)) && !held.is_nil_reference()
            })
        })
    })
}

/// A field that names a variable picks from the variables, showing the name.
fn name_variable(
    row: &mut GraphPropertyProjection,
    value: &GraphValue,
    variables: &[GraphVariable],
) {
    let GraphValue::Variable(id) = value else {
        return;
    };
    row.control_kind = "enum";
    row.value = if id.is_nil() {
        "None".to_string()
    } else {
        variables
            .iter()
            .find(|variable| variable.id == *id)
            .map_or_else(|| "Missing".to_string(), |variable| variable.name.clone())
    };
}

/// A map field's key as a row reads it: `some_field` as "Some Field".
fn field_label(field: &str) -> String {
    field
        .split('_')
        .map(|word| {
            let mut letters = word.chars();
            letters.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(letters).collect()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A row reads as its schema names it: the property's display name and, for an
/// enum, the display name of the choice it holds.
fn apply_declared_names(
    row: &mut GraphPropertyProjection,
    declared: &PropertyDescriptor,
    value: &GraphValue,
) {
    row.label = declared.display_name.clone();
    if let GraphValue::Enum(current) = value
        && let Some(choice) = declared
            .choices
            .iter()
            .find(|choice| &choice.value.key == current)
    {
        row.value = choice.display_name.clone();
    }
}

/// Classify one property into its native control row:
/// `Bool` -> "bool" (state on `checked`); a `0..=1` `F64` -> "slider" and any other
/// `F64` -> "text" (the `(0.0..=1.0).contains` slider predicate); `Enum` ->
/// "enum" carrying the current option's short label; `Asset` -> "asset" carrying
/// the id a picker commits; `List` -> "list" carrying the element count; the
/// `component_layout` kinds (Vec2/3/4, Rect, Color) -> "vector" or, for Color,
/// "color" with a swatch and four channel texts; every other value -> "text".
/// Value/channel texts come from `graph_value_text`/`f64::to_string` so the
/// by-text setters parse them back.
pub(super) fn classify_property_row(
    owner: Uuid,
    key: &DescriptorKey,
    value: &GraphValue,
    x: f32,
    y: f32,
    width: f32,
) -> GraphPropertyProjection {
    let mut row = GraphPropertyProjection {
        owner,
        property: key.as_str().to_string(),
        label: descriptor_label(key).to_string(),
        x,
        y,
        width,
        control_kind: "text",
        value: String::new(),
        asset_kind: String::new(),
        list_index: -1,
        removable: false,
        checked: false,
        component_count: 0,
        value_x: String::new(),
        value_y: String::new(),
        value_z: String::new(),
        value_w: String::new(),
        swatch: [0, 0, 0, 0],
        is_color: false,
    };
    match value {
        GraphValue::Bool(checked) => {
            row.control_kind = "bool";
            row.checked = *checked;
        }
        GraphValue::F64(scalar) if (0.0..=1.0).contains(scalar) => {
            row.control_kind = "slider";
            row.value = graph_value_text(value);
        }
        GraphValue::Enum(current) => {
            row.control_kind = "enum";
            row.value = descriptor_label(current).to_string();
        }
        GraphValue::Asset(asset) => {
            row.control_kind = "asset";
            if asset.asset != AssetId::NIL {
                row.value = asset.asset.to_string();
            }
            if let Some(expected) = &asset.expected {
                row.asset_kind = expected.key.to_string();
            }
        }
        GraphValue::List(list) => {
            row.control_kind = "list";
            row.value = list.values.len().to_string();
        }
        _ if component_layout(value).is_some() => {
            let (labels, is_color) = component_layout(value).unwrap();
            row.control_kind = if is_color { "color" } else { "vector" };
            row.component_count = labels.len() as i32;
            row.is_color = is_color;
            // Full-precision f64 text per channel so an untouched channel
            // round-trips byte-for-byte through the by-text component setter.
            for (component, item) in component_values(value).unwrap_or(&[]).iter().enumerate() {
                let text = item.to_string();
                match component {
                    0 => row.value_x = text,
                    1 => row.value_y = text,
                    2 => row.value_z = text,
                    3 => row.value_w = text,
                    _ => {}
                }
            }
            if let GraphValue::Color(color) = value {
                row.swatch = swatch_rgba(color);
            }
        }
        _ => {
            row.control_kind = "text";
            row.value = graph_value_text(value);
        }
    }
    row
}

pub(super) fn graph_value_text(value: &GraphValue) -> String {
    match value {
        GraphValue::Bool(value) => value.to_string(),
        GraphValue::I64(value) => value.to_string(),
        GraphValue::U64(value) => value.to_string(),
        GraphValue::F64(value) => value.to_string(),
        GraphValue::String(value) => value.clone(),
        GraphValue::Enum(value) => value.to_string(),
        GraphValue::Flags(values) => values
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", "),
        GraphValue::Vec2(value) => format!("{}, {}", value[0], value[1]),
        GraphValue::Vec3(value) => format!("{}, {}, {}", value[0], value[1], value[2]),
        GraphValue::Vec4(value) | GraphValue::Color(value) | GraphValue::Rect(value) => {
            format!("{}, {}, {}, {}", value[0], value[1], value[2], value[3])
        }
        GraphValue::Asset(value) => value.asset.to_string(),
        GraphValue::Graph(value) => value.to_string(),
        GraphValue::Node(value) => value.to_string(),
        GraphValue::Variable(value) => value.to_string(),
        GraphValue::List(value) => format!("{} values", value.values.len()),
        GraphValue::Map(value) => format!("{} entries", value.values.len()),
        GraphValue::Opaque(value) => value.to_string(),
    }
}
