use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Observation {
    pub name: String,
    pub value: Value,
    pub frame: u64,
    pub fixed_tick: u64,
}
