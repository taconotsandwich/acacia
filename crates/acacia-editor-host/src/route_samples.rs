//! One representative request per host-bound route, and the masking that makes
//! two independently built sessions' answers comparable.
//!
//! Two crates drive the same table against two transports: the session-thread
//! differential in this crate, and the NDJSON differential in
//! `acacia-editor-cli`. Copying the sample builder into both would let a route
//! that gains an argument keep passing on one side while it is quietly skipped
//! on the other, so the table is built once, here, and both read it. Nothing in
//! this module is on a production path; it is compiled for this crate's own
//! tests and behind `route-samples` for the CLI's.

use acacia_editor_protocol::routes::{ROUTE_GROUPS, RouteSpec, api};
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, EditorHostValue};

/// Every route in the registry that the editor host answers itself.
pub fn host_bound_specs() -> impl Iterator<Item = &'static RouteSpec> {
    ROUTE_GROUPS
        .iter()
        .flat_map(|group| group.iter())
        .filter(|spec| spec.binding.host().is_some())
}

/// A request that satisfies `validate_argument_shape` for `spec`: every required
/// argument present and nothing else. The values are placeholders, so most
/// routes answer "not found" -- an answer every transport still owes identically.
pub fn request_for(spec: &RouteSpec) -> EditorHostRequest {
    let mut request = EditorHostRequest::new(spec.api);
    for argument in spec.arguments.iter().filter(|argument| argument.required) {
        let value = if spec.api == api::HEADLESS_DESCRIBE_ROUTE {
            EditorHostValue::String(api::HEADLESS_SNAPSHOT.to_string())
        } else {
            EditorHostValue::String(String::new())
        };
        request = request.with_argument(argument.name, value);
    }
    request
}

const UUID_LEN: usize = 36;

fn uuid_at(bytes: &[u8], start: usize) -> bool {
    const GROUPS: [usize; 5] = [8, 4, 4, 4, 12];
    if bytes.len() - start < UUID_LEN {
        return false;
    }
    let mut at = start;
    for (index, group) in GROUPS.iter().enumerate() {
        if index > 0 {
            if bytes[at] != b'-' {
                return false;
            }
            at += 1;
        }
        if !bytes[at..at + group].iter().all(u8::is_ascii_hexdigit) {
            return false;
        }
        at += group;
    }
    true
}

/// Replace every `Uuid::new_v4` shaped run with a fixed marker. Splices only
/// ASCII, so the result stays valid UTF-8.
pub fn mask_uuids(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut masked = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if uuid_at(bytes, index) {
            masked.extend_from_slice(b"<uuid>");
            index += UUID_LEN;
        } else {
            masked.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(masked).expect("masking splices ASCII only")
}

const TIMING_FIELDS: &[&str] = &["queuedAtMs", "startedAtMs", "durationMs"];

fn mask_json_number_field(text: &str, key: &str) -> String {
    let pattern = format!("\"{key}\":");
    let bytes = text.as_bytes();
    let pat = pattern.as_bytes();
    let mut masked = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index..].starts_with(pat) {
            masked.extend_from_slice(pat);
            index += pat.len();
            while index < bytes.len() && bytes[index] == b' ' {
                masked.push(bytes[index]);
                index += 1;
            }
            let num_start = index;
            while index < bytes.len()
                && (bytes[index].is_ascii_digit() || matches!(bytes[index], b'.' | b'-' | b'+' | b'e' | b'E'))
            {
                index += 1;
            }
            if index > num_start {
                masked.extend_from_slice(b"\"<timing>\"");
            }
        } else {
            masked.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(masked).expect("timing masking splices ASCII only")
}

/// The comparable form of an already encoded response line.
///
/// Two independently built sessions cannot agree on the identity they mint at
/// run time: the node and document ids that come from `Uuid::new_v4`, and the
/// temporary directory each one records its recent projects under, plus
/// per-invocation job timing fields. Masking all of them keeps a differential
/// about the transport -- does the far session answer what the near one answers
/// -- instead of about randomness or timing jitter.
pub fn comparable_line(line: &str, temp_token: &str) -> String {
    let mut masked = mask_uuids(&line.replace(temp_token, "<session-temp>"));
    for field in TIMING_FIELDS {
        masked = mask_json_number_field(&masked, field);
    }
    masked
}

/// The comparable form of a response, encoded exactly as the wire encodes it.
pub fn comparable(response: &EditorHostResponse, temp_token: &str) -> String {
    comparable_line(
        &acacia_editor_protocol::encode_response_or_fallback(response),
        temp_token,
    )
}
