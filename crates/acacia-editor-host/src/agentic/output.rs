use serde_json::{Value, json};

/// Keeps the whole of a result that does not fit, answering with where it went.
pub(super) type Spill<'a> = &'a mut dyn FnMut(&str) -> Option<String>;

// Images have a separate bounded allowance so the normal text budget does not
// turn a screenshot into an unusable prefix of base64.
fn bounded(value: Value, max_bytes: usize, spill: Spill) -> Value {
    bounded_to(
        value,
        max_bytes,
        acacia_editor_protocol::agentic::MAX_MESSAGE_BYTES - 4096,
        spill,
    )
}

pub(super) fn bounded_to(
    mut value: Value,
    max_bytes: usize,
    total_bytes: usize,
    spill: Spill,
) -> Value {
    let mut images = Vec::new();
    let mut remaining = total_bytes
        .saturating_sub(256)
        .min(acacia_editor_protocol::agentic::MAX_MESSAGE_BYTES / 2 - 4096);
    take_images(&mut value, &mut images, &mut remaining);
    let image_bytes = if images.is_empty() {
        0
    } else {
        json!(images).to_string().len() + 16
    };
    let max_bytes = max_bytes
        .min(total_bytes.saturating_sub(image_bytes))
        .max(128);
    let encoded = value.to_string();
    if encoded.len() > max_bytes {
        // A JSON-escaped character takes at most six bytes per input byte.
        let end = encoded.floor_char_boundary(max_bytes.saturating_sub(256) / 6);
        value = json!({"truncated":true,"originalBytes":encoded.len(),"preview":&encoded[..end],"failed":value["failed"] == true});
        if let Some(artifact) = spill(&encoded) {
            value["artifact"] = json!(artifact);
        }
    }
    if !images.is_empty() {
        value["images"] = json!(images);
    }
    value
}

pub(super) fn text_bytes(value: &Value) -> usize {
    let mut text = value.clone();
    if let Some(object) = text.as_object_mut() {
        object.remove("images");
    }
    text.to_string().len()
}

// Batch steps already have their own image references. Keep them intact when
// the combined text fits; if it does not, return one preview and its images.
pub(super) fn batch(value: Value, max_bytes: usize, spill: Spill) -> Value {
    let mut text = value.clone();
    let mut images = Vec::new();
    let mut remaining = acacia_editor_protocol::agentic::MAX_MESSAGE_BYTES / 2 - 4096;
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
#[path = "../tests/agentic/output.rs"]
mod tests;
