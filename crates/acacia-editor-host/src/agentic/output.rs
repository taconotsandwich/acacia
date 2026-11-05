use serde_json::{json, Value};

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
mod tests {
    use super::*;

    #[test]
    fn images_survive_text_truncation_and_escaped_text_stays_bounded() {
        let image = "a".repeat(128 * 1024);
        let value = bounded(
            json!({"value":{"pngBase64":image,"text":"\u{0}\"\\é".repeat(2000)}}),
            1024,
            &mut |_| None,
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
            &mut |_| None,
        );
        assert_eq!(value["value"]["imageTruncated"], true);
        assert!(value.to_string().len() <= 1024);
    }

    #[test]
    fn batches_bound_combined_text_without_losing_retained_images() {
        let step = bounded(
            json!({"value":{"text":"x".repeat(800),"pngBase64":"AAAA"}}),
            1024,
            &mut |_| None,
        );
        let value = batch(json!({"results":vec![step; 8]}), 1024, &mut |_| None);
        assert_eq!(value["truncated"], true);
        assert_eq!(value["images"].as_array().unwrap().len(), 8);
        let mut text = value;
        text.as_object_mut().unwrap().remove("images");
        assert!(text.to_string().len() <= 1024);
    }

    #[test]
    fn a_spilled_result_names_where_the_whole_of_it_went_and_stays_in_budget() {
        let mut spilled = String::new();
        let value = bounded(json!({"value":"x".repeat(4000)}), 1024, &mut |text| {
            spilled = text.to_owned();
            Some("session:1:1".into())
        });
        assert_eq!(value["artifact"], "session:1:1");
        assert_eq!(value["originalBytes"], spilled.len());
        assert_eq!(
            serde_json::from_str::<Value>(&spilled).unwrap()["value"]
                .as_str()
                .unwrap()
                .len(),
            4000
        );
        assert!(value.to_string().len() <= 1024);
    }

    #[test]
    fn total_budget_keeps_image_and_text_accounting_separate() {
        let image = "A".repeat(600);
        let value = bounded_to(
            json!({"value":{"pngBase64":image,"text":"x".repeat(4000)}}),
            4096,
            1024,
            &mut |_| None,
        );
        assert_eq!(value["images"][0]["pngBase64"], image);
        assert!(value.to_string().len() <= 1024);
        assert!(text_bytes(&value) < 400);
    }
}
