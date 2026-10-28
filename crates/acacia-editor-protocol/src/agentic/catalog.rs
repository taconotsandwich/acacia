use crate::routes::{RouteKind, RouteSpec};
use acacia_scripting_tools::{AgenticToolDescriptor, AgenticToolKind};
use serde_json::{json, Map, Value};

pub fn route_descriptor(spec: &RouteSpec) -> AgenticToolDescriptor {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for arg in spec.arguments {
        let mut property = shape(arg.ty);
        property["description"] = json!(arg.description);
        properties.insert(arg.name.into(), property);
        if arg.required {
            required.push(arg.name);
        }
    }
    AgenticToolDescriptor {
        name: spec.api.into(),
        description: spec.description.into(),
        kind: if spec.kind == RouteKind::Query {
            AgenticToolKind::Query
        } else {
            AgenticToolKind::Mutation
        },
        input_schema: json!({"type":"object","properties":properties,"required":required,"additionalProperties":false}),
        output_schema: shape(spec.result),
    }
}

fn shape(ty: &str) -> Value {
    let base = ty.split(':').next().unwrap_or(ty).trim();
    let mut value = json!({"description":ty});
    let mut depth = 0usize;
    for c in base.chars() {
        match c {
            '<' | '(' | '{' | '[' => depth += 1,
            '>' | ')' | '}' | ']' => depth = depth.saturating_sub(1),
            '|' if depth == 0 => return value,
            _ => {}
        }
    }
    let head = base
        .split(|c: char| c.is_whitespace() || "<[{(".contains(c))
        .next()
        .unwrap_or_default();
    let kind = match head {
        "string" => Some("string"),
        "bool" => Some("boolean"),
        "u32" | "u64" | "i32" | "i64" => Some("integer"),
        "f32" | "f64" | "number" => Some("number"),
        "list" => Some("array"),
        "object" => Some("object"),
        "" if base.starts_with('[') => Some("array"),
        _ => None,
    };
    if let Some(kind) = kind {
        value["type"] = json!(kind);
    }
    let alternatives = ty.split_once(':').or_else(|| {
        ty.split_once('(')
            .and_then(|(head, tail)| tail.strip_suffix(')').map(|tail| (head, tail)))
    });
    if let Some(("string", tail)) = alternatives.map(|(head, tail)| (head.trim(), tail)) {
        if tail.contains('|') {
            value["enum"] = json!(tail.split('|').map(str::trim).collect::<Vec<_>>());
        }
    }
    value
}
