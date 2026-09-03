pub mod authored_features;
pub mod batch;
pub mod batcher;
pub mod dynamic_source;
pub mod feature;
pub mod gpu_buffers;
pub mod instance;
pub mod paint_list;
pub mod painter;
pub mod pipeline;
#[cfg(feature = "shader-authoring")]
pub mod shader_registry;

pub use authored_features::register_authored_feature_constructors;
pub use batch::{
    BatchKind, NineSliceSource, UiBatch, UiCanvasDrawEntry, UiDrawList, UiOverlayDrawList,
    UiScreenCameraDrawList, UiWorldSpaceDrawList,
};
pub use batcher::build_draw_list;
pub use dynamic_source::{
    UiDynamicFrame, UiDynamicImageSources, UiDynamicSourceFormat, UiDynamicSourceId,
    UiDynamicSourceRefusal,
};
pub use feature::{
    UiOverlayFeature, UiOverlayTargetFeature, UiScreenCameraAuthoringPreview,
    UiScreenCameraAuthoringTarget, UiScreenCameraFeature, UiWorldSpaceFeature,
};
pub use gpu_buffers::{DynamicSourceEntry, ImageTextureEntry, UiGpuBuffers};
pub use instance::{
    UiBackgroundImageLayout, UiBackgroundPositionAxis, UiBackgroundRepeatStyle, UiBackgroundSize,
    UiBackgroundSizeValue, UiImageDrawInstance, UiImageGpuInstance, UiImageInstance, UiImageLength,
    UiImageSource, UiRectInstance, UiShadowInstance, UiTextInstance,
};
pub use paint_list::PaintList;
pub use painter::UiPainter;
pub use pipeline::UiPipelineRes;
