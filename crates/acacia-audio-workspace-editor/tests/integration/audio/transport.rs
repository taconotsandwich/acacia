#[path = "../../../../acacia-editor-app/assets/scripts/rust/tests/editor/transport/backend.rs"]
mod backend;

#[path = "../../../examples/audio_live/inspect_backend.rs"]
#[allow(dead_code)]
pub(crate) mod inspect_backend;

pub(super) use backend::Backend;
