//! Results and messages small enough to keep in a job's record and to send to
//! every reader of it.

use crate::agentic::{MAX_BATCH, MAX_MESSAGE_BYTES};
use serde_json::{Value, json};

/// Keeps the whole of a result that does not fit, answering with where it went.
pub type Spill<'a> = &'a mut dyn FnMut(&str) -> Option<String>;

const MAX_JOB_MESSAGE_BYTES: usize = 4096;

/// How large the result of a run may get with its images. It leaves room in a
/// message for the largest page of events beside the job.
const MAX_RESULT_BYTES: usize = MAX_MESSAGE_BYTES - 1024 * 1024 - MAX_BATCH * 256 - 8192;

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
fn bounded_to(mut value: Value, max_bytes: usize, total_bytes: usize, spill: Spill) -> Value {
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
fn text_bytes(value: &Value) -> usize {
    let mut text = value.clone();
    if let Some(object) = text.as_object_mut() {
        object.remove("images");
    }
    text.to_string().len()
}

/// `result` with each image back where [`bounded`] took it from.
pub fn with_images(mut result: Value) -> Value {
    let images = result.as_object_mut().and_then(|result| result.remove("images"));
    let images = images.as_ref().and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    match result.get_mut("results").and_then(Value::as_array_mut) {
        // Each step refers to images of its own. Those a cut batch keeps for
        // all of them belong there.
        Some(steps) => {
            for step in steps {
                if let Some(own) = step.get_mut("images") {
                    put_images(own, images);
                }
                *step = with_images(step.take());
            }
        }
        None => put_images(&mut result, images),
    }
    result
}

fn put_images(value: &mut Value, images: &[Value]) {
    match value {
        Value::Object(object) => {
            let image = object
                .get("imageIndex")
                .and_then(Value::as_u64)
                .and_then(|index| images.get(usize::try_from(index).ok()?)?.get("pngBase64"));
            if let Some(image) = image {
                object.remove("imageIndex");
                object.insert("pngBase64".into(), image.clone());
            }
            for value in object.values_mut() {
                put_images(value, images);
            }
        }
        Value::Array(values) => {
            for value in values {
                put_images(value, images);
            }
        }
        _ => {}
    }
}

/// What the steps of a run have come to so far, held to the text budget of the run.
pub struct StepResults {
    results: Vec<Value>,
    max_bytes: usize,
    text_bytes: usize,
    retained_bytes: usize,
}

impl StepResults {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            results: Vec::new(),
            max_bytes,
            text_bytes: 0,
            retained_bytes: 0,
        }
    }

    /// How many steps are over.
    pub fn count(&self) -> usize {
        self.results.len()
    }

    /// The memory the results take.
    pub fn retained_bytes(&self) -> usize {
        self.retained_bytes
    }

    /// Keep the `result` of the next step, cut to what is left of the budget,
    /// and with its images to `total_bytes` and what a message can carry.
    pub fn push(&mut self, result: Value, total_bytes: usize, spill: Spill) {
        let max_bytes = self.max_bytes.saturating_sub(self.text_bytes).max(128);
        let total_bytes = total_bytes
            .min(MAX_RESULT_BYTES.saturating_sub(self.retained_bytes))
            .max(256);
        let result = bounded_to(result, max_bytes, total_bytes, spill);
        self.text_bytes += text_bytes(&result);
        self.retained_bytes += result.to_string().len();
        self.results.push(result);
    }

    /// Hand over the result of the run: that of its only step, or for a `batch`
    /// those of all its steps and whether the last one failed.
    pub fn take(&mut self, is_batch: bool, stopped_on_error: bool, spill: Spill) -> Value {
        let mut results = std::mem::take(&mut self.results);
        let result = if is_batch {
            let whole = json!({"results":results,"stoppedOnError":stopped_on_error});
            batch(whole, self.max_bytes, spill)
        } else {
            results.pop().unwrap_or_default()
        };
        self.retained_bytes = result.to_string().len();
        result
    }
}

/// The results of a batch, whose steps already have their own image references.
/// They stay intact when the combined text fits; if it does not, one preview and
/// its images stand for them all.
fn batch(value: Value, max_bytes: usize, spill: Spill) -> Value {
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
