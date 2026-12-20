//! Script-authored render features and declared per-camera render passes.
//!
//! Scripts declare passes through [`AcaciaRenderPasses`] into a versioned
//! per-camera buffer that the engine validates and records natively into the
//! [`RenderGraph`](crate::RenderGraph) at the feature's `(event, order, id)`.

mod codec;
mod host;
mod record;
mod types;

pub use codec::{
    MAX_PASS_BUFFER_BYTES, MAX_PASS_COMMANDS, PASS_BUFFER_MAGIC, PASS_BUFFER_VERSION, ScriptPassBuffer,
    decode_pass_buffer, encode_pass_buffer,
};
pub(crate) use host::{CurrentScriptRenderCamera, replay_script_features};
pub use host::{
    ScriptFeatureCallback, ScriptFeatureHost, ScriptFeaturePassBuffers, ScriptFeatureSubmissionError,
    install_script_feature_host, register_script_feature, submit_script_feature_passes,
};
pub use record::{ScriptMaterialPassDrawer, record_script_passes};
pub use types::{
    AcaciaRenderCamera, AcaciaRenderFeatureScript, AcaciaRenderPasses, AcaciaRenderTarget, BlitPass, BlurPass,
    ClearTargetPass, DrawMaterialPass, ScriptPassError,
};

#[cfg(test)]
#[path = "tests/script_feature.rs"]
mod tests;
