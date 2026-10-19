//! Runs `ComponentEditor<T>` hooks in the managed startup session. Each hook
//! is one JSON request to `InvokeComponentEditor`: the hook, the component's
//! descriptor key, the changed field path and the component's values; the
//! reply carries the fields the hook set and, from `Validate`, a refusal.

use acacia_editor::session::{
    ComponentEditorHook, ComponentEditorHooks, ComponentEditorOutcome, ComponentEditorRefusal,
    ComponentEditorTarget, ComponentFieldEdit,
};

use super::{
    bootstrap, live_host::DetachedHostScope, paths::resolve_dotnet_dir, required_file_for_invoke,
    shared_managed_editor_host, ManagedEditorInvokeError,
};

type InvokeComponentEditorFn = unsafe extern "C" fn(*const u8, i32, *mut u8, i32) -> i32;

const REPLY_CAPACITY: usize = 64 * 1024;

/// The hooks of the component editors the managed startup session declares.
#[derive(Debug, Default)]
pub struct ManagedComponentEditors;

impl ComponentEditorHooks for ManagedComponentEditors {
    fn run(
        &mut self,
        hook: ComponentEditorHook<'_>,
        target: &ComponentEditorTarget<'_>,
    ) -> Result<ComponentEditorOutcome, String> {
        let request = request_json(hook, target)?;
        let reply = invoke(&request).map_err(|error| error.to_string())?;
        parse_reply(&reply)
    }
}

pub(super) fn request_json(
    hook: ComponentEditorHook<'_>,
    target: &ComponentEditorTarget<'_>,
) -> Result<String, String> {
    let (name, changed) = match hook {
        ComponentEditorHook::Added => ("added", None),
        ComponentEditorHook::Validate { changed } => ("validate", Some(changed)),
        ComponentEditorHook::Changed { changed } => ("changed", Some(changed)),
    };
    let values = serde_json::to_value(target.values)
        .map_err(|error| format!("The component's values could not be encoded: {error}"))?;
    Ok(serde_json::json!({
        "hook": name,
        "componentType": target.component_type,
        "changed": changed,
        "values": values,
    })
    .to_string())
}

pub(super) fn parse_reply(reply: &str) -> Result<ComponentEditorOutcome, String> {
    let invalid = |detail: &str| format!("The component editor reply is invalid: {detail}.");
    let reply: serde_json::Value =
        serde_json::from_str(reply).map_err(|error| invalid(&error.to_string()))?;
    let text = |value: &serde_json::Value, field: &str| {
        value[field]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| invalid(&format!("'{field}' is not a string")))
    };
    let edits = reply["edits"]
        .as_array()
        .ok_or_else(|| invalid("'edits' is not a list"))?
        .iter()
        .map(|edit| {
            Ok(ComponentFieldEdit {
                path: text(edit, "path")?,
                value: text(edit, "value")?,
            })
        })
        .collect::<Result<_, String>>()?;
    let refusal = match &reply["refusal"] {
        serde_json::Value::Null => None,
        refusal => Some(ComponentEditorRefusal {
            message: text(refusal, "message")?,
            fixed: refusal["fixed"]
                .as_bool()
                .ok_or_else(|| invalid("'fixed' is not a boolean"))?,
        }),
    };
    Ok(ComponentEditorOutcome { edits, refusal })
}

fn invoke(request: &str) -> Result<String, ManagedEditorInvokeError> {
    let dotnet_dir = resolve_dotnet_dir().ok_or(ManagedEditorInvokeError::DotnetDirNotFound)?;
    let runtime_config =
        required_file_for_invoke(dotnet_dir.join("Acacia.Editor.runtimeconfig.json"))?;
    let editor_dll = required_file_for_invoke(dotnet_dir.join("Acacia.Editor.dll"))?;
    let request_len =
        i32::try_from(request.len()).map_err(|_| ManagedEditorInvokeError::InvalidInput)?;
    let host = shared_managed_editor_host(&runtime_config)?;
    let invoke = bootstrap::resolve_callback::<InvokeComponentEditorFn>(
        host.runtime(),
        &editor_dll,
        "InvokeComponentEditor",
    )?;
    let failed = |code| ManagedEditorInvokeError::BootstrapFailed {
        code,
        detail: if code == -2 {
            bootstrap::read_error(host.runtime(), &editor_dll)
        } else {
            "no component editor reply is waiting".into()
        },
    };

    let _detached = DetachedHostScope::enter();
    let mut output = vec![0_u8; REPLY_CAPACITY];
    let capacity = i32::try_from(output.len()).expect("the reply buffer fits an i32");
    let length = unsafe { invoke(request.as_ptr(), request_len, output.as_mut_ptr(), capacity) };
    let length = usize::try_from(length).map_err(|_| failed(length))?;
    if length > output.len() {
        output.resize(length, 0);
        let capacity = i32::try_from(length).expect("the managed reply length fits an i32");
        let copied = unsafe { invoke(std::ptr::null(), 0, output.as_mut_ptr(), capacity) };
        if usize::try_from(copied) != Ok(length) {
            return Err(failed(copied));
        }
    }
    output.truncate(length);
    String::from_utf8(output).map_err(|_| ManagedEditorInvokeError::BootstrapFailed {
        code: 0,
        detail: "the component editor reply is not UTF-8".into(),
    })
}

#[cfg(test)]
#[path = "../tests/managed_editor/component_editors.rs"]
mod tests;
