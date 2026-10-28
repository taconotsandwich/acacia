use crate::plugins::PluginScope;
pub use acacia_script_rs::editor::{agentic_tool, AgenticSchema};
pub use acacia_scripting_tools::{
    AgenticError, AgenticOutcome, AgenticToolDescriptor, AgenticToolKind,
};
use serde_json::Value;

#[doc(hidden)]
pub use {schemars, serde, serde_json};

#[doc(hidden)]
pub struct Registration {
    pub plugin: &'static str,
    pub name: &'static str,
    pub describe: fn() -> AgenticToolDescriptor,
    pub invoke: fn(Value) -> Result<Value, AgenticError>,
}

#[acacia_script_rs::editor::linkme::distributed_slice]
#[linkme(crate = acacia_script_rs::editor::linkme)]
#[doc(hidden)]
pub static TOOLS: [Registration] = [..];

pub(crate) fn list(plugins: &PluginScope) -> Result<Value, String> {
    let mut descriptors = Vec::new();
    for tool in TOOLS.iter().filter(|tool| plugins.admits(tool.plugin)) {
        acacia_scripting_tools::validate_name(tool.name).map_err(|error| error.to_string())?;
        descriptors.push(crate::session::catch_callback(|| Ok((tool.describe)()))?);
    }
    descriptors.sort_by(|a, b| a.name.cmp(&b.name));
    if descriptors
        .windows(2)
        .any(|pair| pair[0].name == pair[1].name)
    {
        return Err("Multiple agentic tools declare the same name".into());
    }
    serde_json::to_value(descriptors).map_err(|error| error.to_string())
}

pub(crate) fn run(plugins: &PluginScope, arguments: &Value) -> Result<Value, String> {
    let call: acacia_scripting_tools::AgenticCall =
        serde_json::from_value(arguments.clone()).map_err(|error| error.to_string())?;
    let mut matches = TOOLS
        .iter()
        .filter(|tool| plugins.admits(tool.plugin) && tool.name == call.operation);
    let outcome = match (matches.next(), matches.next()) {
        (Some(tool), None) => {
            match crate::session::catch_callback(|| Ok((tool.invoke)(call.args))) {
                Ok(result) => result,
                Err(error) => Err(AgenticError::new("tool_panicked", error)),
            }
        }
        (None, _) => Err(AgenticError::new(
            "missing_tool",
            format!("No tool named '{}' is loaded", call.operation),
        )),
        _ => Err(AgenticError::new(
            "duplicate_tool",
            "Multiple tools declare this name",
        )),
    };
    serde_json::to_value(AgenticOutcome::from(outcome)).map_err(|error| error.to_string())
}
