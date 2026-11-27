use acacia_core::Entity;
use acacia_node::{NodeComponentRegistry, NodeDimension, NodeError, save_node, to_toml_string};
use acacia_scripting_core::field_map::FieldMapResource;
use acacia_scripting_core::{PendingScriptFields, ScriptTypeMap};
use uuid::Uuid;

mod live;
mod native;
mod scripts;
mod test_support;
