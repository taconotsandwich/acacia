use std::{
    ffi::OsStr,
    io::{Read, Write},
};

use self::protocol::{
    DriverErrorCode, DriverErrorProjection, HierarchyCallbackRequest, HierarchyCallbackResponse,
    PROTOCOL_VERSION,
};

mod execute;
mod paths;
mod projection;
mod protocol;
#[path = "../../../../../src/tests/editor_driver.rs"]
#[allow(dead_code)]
mod support;
mod surface;

pub(crate) const MODE_ARGUMENT: &str = "--acceptance-hierarchy-callback-driver";
const MAX_REQUEST_BYTES: usize = 64 * 1024;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    crate::initialize_editor_registry();
    let response = match read_request().and_then(|request| execute::execute(&request)) {
        Ok(observation) => HierarchyCallbackResponse::observed(observation),
        Err(error) => HierarchyCallbackResponse::rejected(error),
    };
    let stdout = std::io::stdout();
    let mut stdout = stdout.lock();
    serde_json::to_writer(&mut stdout, &response)?;
    stdout.write_all(b"\n")?;
    stdout.flush()?;
    Ok(())
}

fn read_request() -> Result<HierarchyCallbackRequest, DriverErrorProjection> {
    validate_invocation()?;
    let stdin = std::io::stdin();
    let mut bytes = Vec::new();
    stdin
        .lock()
        .take((MAX_REQUEST_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|error| {
            fault(
                DriverErrorCode::InvalidNdjson,
                format!("failed to read stdin: {error}"),
            )
        })?;
    if bytes.len() > MAX_REQUEST_BYTES {
        return Err(fault(
            DriverErrorCode::RequestTooLarge,
            format!("request exceeds {MAX_REQUEST_BYTES} bytes"),
        ));
    }
    if bytes.is_empty() || !bytes.ends_with(b"\n") {
        return Err(fault(
            DriverErrorCode::InvalidNdjson,
            "request must be exactly one newline-terminated JSON object",
        ));
    }
    let payload = &bytes[..bytes.len() - 1];
    if payload.is_empty() || payload.contains(&b'\n') || payload.contains(&b'\r') {
        return Err(fault(
            DriverErrorCode::InvalidNdjson,
            "request must be exactly one newline-terminated JSON object",
        ));
    }
    let request: HierarchyCallbackRequest = serde_json::from_slice(payload).map_err(|error| {
        fault(
            DriverErrorCode::InvalidNdjson,
            format!("request does not match the closed schema: {error}"),
        )
    })?;
    if request.protocol_version != PROTOCOL_VERSION {
        return Err(fault(
            DriverErrorCode::UnsupportedProtocol,
            format!(
                "unsupported protocolVersion {}; expected {PROTOCOL_VERSION}",
                request.protocol_version
            ),
        ));
    }
    let canonical = serde_json::to_vec(&request).map_err(|error| {
        fault(
            DriverErrorCode::NonCanonicalRequest,
            format!("failed to canonicalize request: {error}"),
        )
    })?;
    if canonical != payload {
        return Err(fault(
            DriverErrorCode::NonCanonicalRequest,
            "request field order or JSON spelling is not canonical",
        ));
    }
    Ok(request)
}

fn validate_invocation() -> Result<(), DriverErrorProjection> {
    let arguments = std::env::args_os().collect::<Vec<_>>();
    if arguments.len() != 2 || arguments[1] != OsStr::new(MODE_ARGUMENT) {
        return Err(fault(
            DriverErrorCode::InvalidInvocation,
            format!("driver requires the sole argument '{MODE_ARGUMENT}'"),
        ));
    }
    Ok(())
}

fn fault(code: DriverErrorCode, message: impl Into<String>) -> DriverErrorProjection {
    DriverErrorProjection::new(code, message)
}

fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        acacia_editor_app::register(&mut registry);
        acacia_editor_ui::register(&mut registry);
        acacia_ui_editor::register(&mut registry);
        acacia_rendering_editor::register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}
