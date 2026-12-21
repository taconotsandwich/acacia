use super::*;
use crate::managed_editor::ExtensionProvider;
use acacia_editor_protocol::EditorHostValue;
use acacia_editor_rs::native::{GuiTarget, HostRequest, PresentationOperation};

/// The project's Rust editor image calls the host through this exchange.
///
/// # Safety
///
/// The contract of the managed bridge's dispatch: a non-null `request` must
/// point to `length` readable bytes, and a non-null `output` to `capacity`
/// writable bytes, both valid for the call and not overlapping. A negative
/// size, or a null pointer with a nonzero size, is refused with -1 before
/// either buffer is touched.
pub(crate) unsafe extern "C" fn dispatch(request: *const u8, length: i32, output: *mut u8, capacity: i32) -> i32 {
    RESPONSE.with(|response| {
        // SAFETY: the caller upholds this function's `# Safety` contract,
        // which is the one `exchange` requires; `exchange` itself refuses bad
        // sizes and null pointers, and catches panics.
        unsafe {
            response.exchange::<HostRequest>(request, length, output, capacity, |request| {
                execute(request, ExtensionProvider::Rust)
            })
        }
    })
}

/// The linked package editors call the host here, in process: the request
/// and its result stay values, read as an image reads its exchanged response.
pub(crate) fn linked_dispatch(request: HostRequest) -> Result<serde_json::Value, String> {
    in_process(request, ExtensionProvider::Linked)
}

/// A native plugin calls an editor API here, on the thread it was called on. Any
/// other thread has no host, so its call fails.
pub(crate) fn native_dispatch(api: String, arguments: serde_json::Value) -> Result<serde_json::Value, String> {
    in_process(HostRequest::Editor { api, arguments }, ExtensionProvider::Native)
}

fn in_process(request: HostRequest, provider: ExtensionProvider) -> Result<serde_json::Value, String> {
    let response = serde_json::to_value(execute(request, provider)).map_err(|error| error.to_string())?;
    if !response["error"].is_null() {
        return Err(response["error"]["message"]
            .as_str()
            .unwrap_or("Editor host failed")
            .to_owned());
    }
    Ok(response["value"].clone())
}

fn execute(request: HostRequest, provider: ExtensionProvider) -> EditorHostResponse {
    let context = HOST.with(|host| host.borrow().clone());
    let Some((services, metrics)) = context.and_then(|context| {
        context
            .services
            .upgrade()
            .map(|services| (services, context.metrics.get()))
    }) else {
        return EditorHostResponse::error(
            EditorHostErrorKind::MissingRoute,
            "The editor host is not available on this thread.",
        );
    };
    let result =
        match request {
            HostRequest::Editor { api, arguments } => {
                let arguments = match serde_json::from_value(arguments) {
                    Ok(arguments) => arguments,
                    Err(error) => {
                        return EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, error.to_string());
                    }
                };
                return services.dispatch(
                    &EditorHost,
                    metrics,
                    &acacia_editor_protocol::EditorHostRequest {
                        api,
                        arguments,
                        target: None,
                    },
                );
            }
            HostRequest::ClaimToken => {
                // Managed instances use positive Int64 tokens. Reserve the other
                // half for Rust so delayed mounts cannot match another provider.
                static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1 << 63);
                NEXT.try_update(
                    std::sync::atomic::Ordering::Relaxed,
                    std::sync::atomic::Ordering::Relaxed,
                    |id| id.checked_add(1),
                )
                .map(serde_json::Value::from)
                .map_err(|_| "Window token space exhausted".into())
            }
            HostRequest::Presentation {
                owner,
                instance,
                canvas,
                operation,
            } => presentation(&services, provider, &owner, instance, canvas, operation),
            HostRequest::PluginFunction { plugin, function } => Ok(acacia_dylib::find_export(&plugin, &function)
                .map_or(serde_json::Value::Null, |export| {
                    serde_json::json!({
                        "address": export.address as u64,
                        "signature": export.signature,
                    })
                })),
        };
    match result {
        Ok(value) => EditorHostResponse::success(Some(EditorHostValue::from_json(value))),
        Err(error) => EditorHostResponse::error(EditorHostErrorKind::State, error),
    }
}

fn presentation(
    services: &EditorServices,
    provider: ExtensionProvider,
    owner: &GuiTarget,
    instance: u64,
    canvas: u64,
    operation: PresentationOperation,
) -> Result<serde_json::Value, String> {
    let owns = services.call_rust_editor(
        provider,
        "guiOwns",
        serde_json::json!({"owner": owner, "instance": instance, "canvas": canvas}),
    )?;
    if owns != true {
        return Err("The Rust editor GUI no longer owns this presentation".into());
    }
    let proxy = crate::presentation::bound().ok_or("No editor presentation proxy is bound")?;
    let entity = acacia_core::Entity::new(canvas as u32, (canvas >> 32) as u32);
    if !proxy.presents(entity) {
        return Err("The editor UI canvas is no longer mounted".into());
    }
    match operation {
        PresentationOperation::DocumentInstance => {
            Ok(serde_json::json!(proxy.document_instance(entity).map(|id| id.value())))
        }
        PresentationOperation::Root => Ok(serde_json::json!(proxy.root(entity).map(acacia_events::entity_to_u64))),
        PresentationOperation::GetElement { element } => {
            let el = if element == 0 {
                acacia_core::Entity::PLACEHOLDER
            } else {
                acacia_core::Entity::new(element as u32, (element >> 32) as u32)
            };
            Ok(serde_json::json!(proxy.get_element(entity, el)))
        }
        PresentationOperation::GetElementById { id } => Ok(serde_json::json!(
            proxy.get_element_by_id(entity, &id).map(acacia_events::entity_to_u64)
        )),
        PresentationOperation::ResolveState { name } => {
            let trimmed = name.trim();
            if trimmed.is_empty() {
                Ok(serde_json::Value::Null)
            } else {
                Ok(serde_json::json!(acacia_ui_mount::intern_custom_state(trimmed).value()))
            }
        }
        PresentationOperation::Apply { op } => Ok(serde_json::json!(proxy.record_op(op))),
        PresentationOperation::TakeEvents => {
            let events: Vec<acacia_editor_rs::native::PresentationUIEvent> = proxy
                .take_events(entity)
                .into_iter()
                .map(|event| acacia_editor_rs::native::PresentationUIEvent {
                    frame: event.frame,
                    sequence: event.sequence,
                    wire: event.wire,
                })
                .collect();
            Ok(serde_json::json!(events))
        }
    }
}
