//! Runs the commands of custom undo steps in the managed startup session.
//! Each is the `Commands.Execute` route with the command and its arguments,
//! run with the live host cut off: the session is busy with the step, so
//! the command's calls back into the editor host are refused instead of
//! re-entering it.

use std::collections::BTreeMap;

use acacia_editor::session::{CustomOperationCommands, CustomOperationError};
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, EditorHostValue, routes::api};

use super::{invoke_startup_json, live_host::DetachedHostScope};

/// The commands the managed editor extension code registered, as custom
/// undo steps run them.
#[derive(Debug, Default)]
pub struct ManagedCustomOperations;

impl CustomOperationCommands for ManagedCustomOperations {
    fn run(&mut self, command_id: &str, arguments: &BTreeMap<String, String>) -> Result<(), CustomOperationError> {
        let arguments = arguments
            .iter()
            .map(|(name, value)| (name.clone(), EditorHostValue::String(value.clone())))
            .collect();
        let context = BTreeMap::from([
            ("commandId".to_string(), EditorHostValue::String(command_id.to_string())),
            ("arguments".to_string(), EditorHostValue::Object(arguments)),
        ]);
        let request = EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_EXECUTE)
            .with_argument("context", EditorHostValue::Object(context));
        let failed = |error: String| CustomOperationError::Command(error.into());
        let request = acacia_editor_protocol::encode_request(&request).map_err(|error| failed(error.to_string()))?;
        let _detached = DetachedHostScope::enter();
        let response: EditorHostResponse =
            invoke_startup_json("DispatchStartupRoute", &request).map_err(|error| failed(error.to_string()))?;
        match response.error {
            None => Ok(()),
            Some(error) => Err(failed(error.message)),
        }
    }
}
