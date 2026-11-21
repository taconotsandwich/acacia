#[path = "../../examples/web_audio/shared.rs"]
mod shared;

pub(crate) use shared::{Host, build, locked_wasm_bindgen, run};
