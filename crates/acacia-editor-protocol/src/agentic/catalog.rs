use crate::routes::{self, RouteSpec, RouteType};
use acacia_scripting_tools::{RouteDescriptor, RouteKind, RouteScope};
use serde_json::{Map, json};

pub fn route_descriptor(spec: &RouteSpec) -> RouteDescriptor {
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
    RouteDescriptor {
        name: spec.api.into(),
        description: spec.description.into(),
        scope: match spec.scope {
            routes::RouteScope::Launcher => RouteScope::Launcher,
            routes::RouteScope::Project => RouteScope::Project,
            routes::RouteScope::Session => RouteScope::Session,
            routes::RouteScope::Window => RouteScope::Window,
        },
        kind: if spec.kind == routes::RouteKind::Query {
            RouteKind::Query
        } else {
            RouteKind::Mutation
        },
        agent: spec.agent,
        input_schema: json!({"type":"object","properties":properties,"required":required,"additionalProperties":false}),
        output_schema,
    }
}
