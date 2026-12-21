//! Script-facing API re-exports.

pub use crate::CameraClearMode;
pub use crate::CameraRenderType;
pub use crate::CameraSourceKind;
pub use crate::CameraViewport;
pub use crate::EnvironmentEffects;
pub use crate::RenderPassEvent;
pub use crate::RenderingPath;
pub use crate::ScreenSize;
pub use crate::SortLayerSettings;
pub use crate::TextRenderer;
pub use crate::camera::ExposureMode;
pub use crate::driver::{AcaciaRenderPipeline, AcaciaRenderPipelineFrame};
pub use crate::material::{MaterialPassTag, TextureSampler};
pub use crate::script_feature::{
    AcaciaRenderCamera, AcaciaRenderFeatureScript, AcaciaRenderPasses, AcaciaRenderTarget, BlitPass, BlurPass,
    ClearTargetPass, DrawMaterialPass, ScriptPassError,
};
