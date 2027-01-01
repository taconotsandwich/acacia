//! Runs `ComponentEditor<T>` hooks in the managed startup session. Each hook
//! is one JSON request to `InvokeComponentEditor`: the hook, the component's
//! descriptor key, the changed field path and the component's values; the
//! reply carries the fields the hook set, from `Validate` a refusal and,
//! from `GetFrameBounds`, the bounds. The Inspector's sections for component
//! editors and field drawers are shown the same way.

use acacia_core::Aabb3D;
use acacia_editor::session::{
    ComponentEditorGui, ComponentEditorHook, ComponentEditorHooks, ComponentEditorOutcome, ComponentEditorRefusal,
    ComponentEditorSection, ComponentEditorTarget, ComponentFieldEdit, ComponentFieldEditValue, DefaultFields,
};
use glam::Vec3;

use super::{EditorBinding, ManagedEditorInvokeError, invoke_startup_json, live_host::DetachedHostScope};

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
    ) -> Result<ComponentEditorOutcome, acacia_editor::session::ComponentEditorHookError> {
        let request = request_json(hook, target)?;
        let reply = invoke(&request)
            .map_err(|error| acacia_editor::session::ComponentEditorHookError::ManagedInvoke(Box::new(error)))?;
        parse_reply(&reply)
    }
}

pub(super) fn request_value(
    hook: ComponentEditorHook<'_>,
    target: &ComponentEditorTarget<'_>,
) -> Result<serde_json::Value, acacia_editor::session::ComponentEditorHookError> {
    let (name, changed) = match hook {
        ComponentEditorHook::Added => ("added", None),
        ComponentEditorHook::Validate { changed } => ("validate", Some(changed)),
        ComponentEditorHook::Changed { changed } => ("changed", Some(changed)),
        ComponentEditorHook::FrameBounds => ("frameBounds", None),
    };
    let values =
        serde_json::to_value(target.values).map_err(acacia_editor::session::ComponentEditorHookError::EncodeRequest)?;
    Ok(serde_json::json!({
        "hook": name,
        "componentType": target.component_type,
        "changed": changed,
        "values": values,
    }))
}

pub(super) fn request_json(
    hook: ComponentEditorHook<'_>,
    target: &ComponentEditorTarget<'_>,
) -> Result<String, acacia_editor::session::ComponentEditorHookError> {
    request_value(hook, target).map(|value| value.to_string())
}

pub(super) fn parse_reply(
    reply: &str,
) -> Result<ComponentEditorOutcome, acacia_editor::session::ComponentEditorHookError> {
    use acacia_editor::session::ComponentEditorHookError;
    let invalid = |detail: &str| ComponentEditorHookError::InvalidReplyField(detail.to_owned());
    let reply: serde_json::Value = serde_json::from_str(reply).map_err(ComponentEditorHookError::ParseReplyJson)?;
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
            let value = match &edit["value"] {
                serde_json::Value::String(text) => ComponentFieldEditValue::Text(text.clone()),
                value @ (serde_json::Value::Array(_) | serde_json::Value::Object(_)) => {
                    ComponentFieldEditValue::Json(value.clone())
                }
                _ => return Err(invalid("'value' is not a string, array or object")),
            };
            Ok(ComponentFieldEdit {
                path: text(edit, "path")?,
                value,
            })
        })
        .collect::<Result<_, ComponentEditorHookError>>()?;
    let refusal = match &reply["refusal"] {
        serde_json::Value::Null => None,
        refusal => Some(ComponentEditorRefusal {
            message: text(refusal, "message")?,
            fixed: refusal["fixed"]
                .as_bool()
                .ok_or_else(|| invalid("'fixed' is not a boolean"))?,
        }),
    };
    let frame_bounds = match &reply["frameBounds"] {
        serde_json::Value::Null => None,
        bounds => {
            let vector = |field: &str| -> Result<Vec3, ComponentEditorHookError> {
                let values = bounds[field]
                    .as_array()
                    .filter(|values| values.len() == 3)
                    .ok_or_else(|| invalid(&format!("'{field}' is not three numbers")))?;
                let mut vector = [0.0; 3];
                for (slot, value) in vector.iter_mut().zip(values) {
                    *slot = value
                        .as_f64()
                        .map(|value| value as f32)
                        .filter(|value| value.is_finite())
                        .ok_or_else(|| invalid(&format!("'{field}' is not three finite numbers")))?;
                }
                Ok(Vec3::from_array(vector))
            };
            let min = vector("min")?;
            let max = vector("max")?;
            if min.cmpgt(max).any() {
                return Err(invalid("'min' exceeds 'max'"));
            }
            Some(acacia_core::engine::aabb3d(min, max))
        }
    };
    Ok(ComponentEditorOutcome {
        edits,
        refusal,
        frame_bounds,
    })
}

/// Have the component editors and field drawers of the managed startup
/// session show the Inspector's `sections`: those no longer listed go, and
/// each new one builds its GUI. Returns what each shows, in the same order.
/// Call with the live host entered and no session borrow held, since editor
/// code calls back into the session.
pub(crate) fn show_component_editor_sections(
    sections: &[ComponentEditorSection],
) -> Result<Vec<ComponentEditorGui>, ManagedEditorInvokeError> {
    let request = section_request_json(sections).map_err(|_| ManagedEditorInvokeError::InvalidInput)?;
    let layouts = invoke_startup_json("ShowStartupComponentEditorSections", &request)?;
    section_guis(sections, layouts).map_err(ManagedEditorInvokeError::InvalidResult)
}

/// The request that shows `sections`.
pub(crate) fn section_request_json(sections: &[ComponentEditorSection]) -> serde_json::Result<String> {
    let request = sections
        .iter()
        .map(|section| SectionRequest {
            id: section.id(),
            node: &section.node_id,
            nodes: &section.node_ids,
            component_type: &section.component_type,
            field: section.field.as_ref().map(|field| FieldRequest {
                path: &field.path,
                label: &field.label,
                attribute: &field.attribute,
                arguments: &field.arguments,
            }),
        })
        .collect::<Vec<_>>();
    serde_json::to_string(&request)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SectionRequest<'a> {
    id: String,
    node: &'a str,
    /// Every node the section shows, `node` first.
    nodes: &'a [String],
    component_type: &'a str,
    /// The field a drawer draws; absent for a component editor's section.
    #[serde(skip_serializing_if = "Option::is_none")]
    field: Option<FieldRequest<'a>>,
}

#[derive(serde::Serialize)]
struct FieldRequest<'a> {
    path: &'a str,
    label: &'a str,
    attribute: &'a str,
    arguments: &'a serde_json::Value,
}

/// What the managed side says one section shows.
#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SectionLayout {
    pub id: String,
    pub document: Option<String>,
    pub default_fields: Option<String>,
    pub instance: u64,
}

pub(crate) fn section_guis(
    sections: &[ComponentEditorSection],
    layouts: Vec<SectionLayout>,
) -> Result<Vec<ComponentEditorGui>, String> {
    if layouts.len() != sections.len() {
        return Err(format!(
            "{} sections were shown but {} came back",
            sections.len(),
            layouts.len()
        ));
    }
    sections
        .iter()
        .zip(layouts)
        .map(|(section, layout)| {
            if layout.id != section.id() {
                return Err(format!("section '{}' came back as '{}'", section.id(), layout.id));
            }
            let default_fields = match layout.default_fields.as_deref() {
                None => None,
                Some("before") => Some(DefaultFields::BeforeDocument),
                Some("after") => Some(DefaultFields::AfterDocument),
                Some(other) => return Err(format!("'{other}' is not where default fields go")),
            };
            Ok(ComponentEditorGui {
                section: section.clone(),
                document: layout.document,
                default_fields,
                instance: layout.instance,
            })
        })
        .collect()
}

fn invoke(request: &str) -> Result<String, ManagedEditorInvokeError> {
    let binding = EditorBinding::bind()?;
    let request_len = i32::try_from(request.len()).map_err(|_| ManagedEditorInvokeError::InvalidInput)?;
    // SAFETY: `EditorPluginBootstrap.InvokeComponentEditor` takes a request
    // and a reply buffer with their lengths and returns `int`.
    let invoke: InvokeComponentEditorFn = unsafe { binding.fn_ptr("InvokeComponentEditor") }?;
    let failed = |code| ManagedEditorInvokeError::BootstrapFailed {
        code,
        detail: if code == -2 {
            binding.read_error()
        } else {
            "no component editor reply is waiting".into()
        },
    };

    let _detached = DetachedHostScope::enter();
    let mut output = vec![0_u8; REPLY_CAPACITY];
    let capacity = i32::try_from(output.len()).expect("the reply buffer fits an i32");
    // SAFETY: `request` is live for `request_len` bytes and `output` holds
    // `capacity` writable bytes.
    let length = unsafe { invoke(request.as_ptr(), request_len, output.as_mut_ptr(), capacity) };
    let length = usize::try_from(length).map_err(|_| failed(length))?;
    if length > output.len() {
        output.resize(length, 0);
        let capacity = i32::try_from(length).expect("the managed reply length fits an i32");
        // SAFETY: `output` now holds `capacity` writable bytes.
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
