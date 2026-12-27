use super::emitters::{emit_web_bridge_js, emit_web_bridge_rust};
use super::lowering::{JsParamSpec, PointerSpec, lowered_js_param, pointer_spec};

include!("emission.rs");
include!("runtime.rs");
include!("web_manifest.rs");
include!("presentation.rs");
include!("strided.rs");
include!("audio_options.rs");
include!("single_outputs.rs");
include!("handles.rs");
include!("fn_pointers.rs");
include!("audio_presets.rs");
include!("audio_processors.rs");
include!("native_callbacks.rs");
include!("audio_worker.rs");

include!("audio_memory.rs");

include!("fixed_arena.rs");

include!("inline_borrows.rs");
