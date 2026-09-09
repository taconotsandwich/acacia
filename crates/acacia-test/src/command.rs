use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum TestCommand {
    ExpectLog { message: String, count: u32 },
    Observe { name: String, value: Value },
    AttachText { name: String, text: String },
    AttachFile { name: String, path: String },
}
