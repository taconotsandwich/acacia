//! Script-authored render feature registration and camera metadata.
//!
//! Rust and C# script features implement [`crate::AcaciaRenderFeature`] directly
//! and record passes onto [`crate::RenderGraph`] inside `add_passes` and
//! `add_frame_passes`.

mod host;
mod types;

pub(crate) use host::{CurrentScriptRenderCamera, replay_script_features};
pub use host::{
    HostRenderFeatureDesc, RegisteredScriptFeatures, ScriptFeatureCallback, ScriptFeatureHost,
    ScriptFeatureSubmissionError, install_script_feature_host, register_host_render_feature,
    register_host_render_feature_with_desc, register_render_feature,
};
pub use types::AcaciaRenderCamera;

#[cfg(test)]
#[path = "tests/script_feature.rs"]
mod tests;
