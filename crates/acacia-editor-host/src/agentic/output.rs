use serde_json::{json, Value};

// Images have a separate bounded allowance so the normal text budget does not
// turn a screenshot into an unusable prefix of base64.
pub(super) fn bounded(mut value: Value, max_bytes: usize) -> Value {
    let mut images = Vec::new();
    let mut remaining = acacia_editor_protocol::agentic::MAX_MESSAGE_BYTES / 2 - 4096;
    take_images(&mut value, &mut images, &mut remaining);
    let encoded = value.to_string();
    if encoded.len() > max_bytes {
        // A JSON-escaped character takes at most six bytes per input byte.
        let end = encoded.floor_char_boundary(max_bytes.saturating_sub(256) / 6);
        value = json!({"truncated":true,"originalBytes":encoded.len(),"preview":&encoded[..end],"failed":value["failed"] == true});
    }
    if !images.is_empty() {
        value["images"] = json!(images);
    }
    value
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
mod tests {
    use super::*;

    #[test]
    fn images_survive_text_truncation_and_escaped_text_stays_bounded() {
        let image = "a".repeat(128 * 1024);
        let value = bounded(
            json!({"value":{"pngBase64":image,"text":"\u{0}\"\\é".repeat(2000)}}),
            1024,
        );
        assert_eq!(value["truncated"], true);
        assert_eq!(value["images"][0]["pngBase64"], image);
        let mut text = value;
        text.as_object_mut().unwrap().remove("images");
        assert!(text.to_string().len() <= 1024);
    }

    #[test]
    fn oversized_images_are_explicitly_omitted() {
        let value = bounded(
            json!({"value":{"pngBase64":"a".repeat(9 * 1024 * 1024)}}),
            1024,
        );
        assert_eq!(value["value"]["imageTruncated"], true);
        assert!(value.to_string().len() <= 1024);
    }
}
