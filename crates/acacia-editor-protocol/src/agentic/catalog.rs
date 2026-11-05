use crate::routes::{RouteKind, RouteSpec, RouteType};
use acacia_scripting_tools::{AgenticToolDescriptor, AgenticToolKind};
use serde_json::{Map, json};

pub fn route_descriptor(spec: &RouteSpec) -> AgenticToolDescriptor {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for arg in spec.arguments {
        let mut property = RouteType::parse(arg.ty).schema();
        property["description"] = json!(arg.description);
        properties.insert(arg.name.into(), property);
        if arg.required {
            required.push(arg.name);
        }
    }
    let mut output_schema = RouteType::parse(spec.result).schema();
    output_schema["description"] = json!(spec.result);
    AgenticToolDescriptor {
        name: spec.api.into(),
        description: spec.description.into(),
        kind: if spec.kind == RouteKind::Query {
            AgenticToolKind::Query
        } else {
            AgenticToolKind::Mutation
        },
        input_schema: json!({"type":"object","properties":properties,"required":required,"additionalProperties":false}),
        output_schema,
    }
}
