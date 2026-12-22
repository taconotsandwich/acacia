//! Results and messages small enough to keep in a job's record and to send to
//! every reader of it.

use crate::agentic::MAX_MESSAGE_BYTES;
use serde_json::{Value, json};

/// Keeps the whole of a result that does not fit, answering with where it went.
pub type Spill<'a> = &'a mut dyn FnMut(&str) -> Option<String>;

const MAX_JOB_MESSAGE_BYTES: usize = 4096;

/// `text` as a job's message, cut when it is too long for one. The job's result
/// keeps the whole of a longer error.
pub fn job_message(text: &str) -> String {
    text[..text.floor_char_boundary(MAX_JOB_MESSAGE_BYTES)].to_owned()
}

/// `value` with its text cut to a preview when it outgrows `max_bytes`. Images
/// have an allowance of their own, so the text budget does not turn a
/// screenshot into an unusable prefix of base64.
pub fn bounded(value: Value, max_bytes: usize, spill: Spill) -> Value {
    bounded_to(value, max_bytes, MAX_MESSAGE_BYTES - 4096, spill)
}

/// [`bounded`], with images and text together held to `total_bytes`.
pub fn bounded_to(mut value: Value, max_bytes: usize, total_bytes: usize, spill: Spill) -> Value {
    let mut images = Vec::new();
    let mut remaining = total_bytes.saturating_sub(256).min(MAX_MESSAGE_BYTES / 2 - 4096);
    take_images(&mut value, &mut images, &mut remaining);
    let image_bytes = if images.is_empty() {
        0
    } else {
        json!(images).to_string().len() + 16
    };
    let max_bytes = max_bytes.min(total_bytes.saturating_sub(image_bytes)).max(128);
    let encoded = value.to_string();
    if encoded.len() > max_bytes {
        // A JSON-escaped character takes at most six bytes per input byte.
        let end = encoded.floor_char_boundary(max_bytes.saturating_sub(256) / 6);
        value = json!({
            "truncated":true,
            "originalBytes":encoded.len(),
            "preview":&encoded[..end],
            "failed":value["failed"] == true,
        });
        if let Some(artifact) = spill(&encoded) {
            value["artifact"] = json!(artifact);
        }
    }
    if !images.is_empty() {
        value["images"] = json!(images);
    }
    value
}

/// What `value` counts against a text budget: all of it but its images.
pub fn text_bytes(value: &Value) -> usize {
    let mut text = value.clone();
    if let Some(object) = text.as_object_mut() {
        object.remove("images");
    }
    text.to_string().len()
}

/// The results of a batch, whose steps already have their own image references.
/// They stay intact when the combined text fits; if it does not, one preview and
/// its images stand for them all.
pub fn batch(value: Value, max_bytes: usize, spill: Spill) -> Value {
    let mut text = value.clone();
    let mut images = Vec::new();
    let mut remaining = MAX_MESSAGE_BYTES / 2 - 4096;
    take_images(&mut text, &mut images, &mut remaining);
    if text.to_string().len() <= max_bytes {
        return value;
    }
    let mut text = bounded(text, max_bytes, spill);
    if !images.is_empty() {
        text["images"] = json!(images);
    }
    text
}

fn take_images(value: &mut Value, images: &mut Vec<Value>, remaining: &mut usize) {
    match value {
        Value::Object(object) => {
            if object.get("pngBase64").is_some_and(Value::is_string) {
                let Some(Value::String(data)) = object.remove("pngBase64") else {
                    unreachable!()
                };
                let bytes = data.len().saturating_add(64);
                // Base64 contains only ASCII; do not trust arbitrary extension
                // strings to remain the same size when JSON-escaped.
                if bytes <= *remaining
                    && data
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"+/=".contains(&byte))
                {
                    object.insert("imageIndex".into(), json!(images.len()));
                    images.push(json!({"pngBase64":data}));
                    *remaining -= bytes;
                } else {
                    object.insert("imageTruncated".into(), json!(true));
                    object.insert("imageBytes".into(), json!(data.len()));
                }
            }
            for value in object.values_mut() {
                take_images(value, images, remaining);
            }
        }
        Value::Array(values) => {
            for value in values {
                take_images(value, images, remaining);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
#[path = "../tests/jobs/output.rs"]
mod tests;
