#![forbid(unsafe_code)]

pub mod authored_features;
pub mod batch;
pub mod batcher;
pub mod clip;
mod color;
pub mod dynamic_source;
pub mod feature;
pub mod gpu_buffers;
pub mod gradient;
mod image_coverage;
mod image_metrics;
pub mod instance;
pub use image_coverage::{UiCoverageMask, UiCoverageMasks, UiImageCoverage};
pub use image_metrics::UiImageMetrics;
pub mod layer;
pub mod material;
pub mod paint_list;
pub mod painter;
pub mod path;
pub mod pipeline;
mod pixel_grid;
pub mod renderer;
#[cfg(feature = "shader-authoring")]
pub mod shader_registry;
pub mod upload;

pub use authored_features::register_authored_feature_constructors;
pub use batch::{
    BatchKind, NineSliceSource, UiBatch, UiCanvasDrawEntry, UiDrawEntryId, UiDrawList, UiOverlayDrawList,
    UiScreenCameraDrawList, UiWorldSpaceDrawList,
};
pub use batcher::build_draw_list;
pub use clip::{ClipId, ClipShape, ClipTree};
pub use color::{linear_to_srgb, srgb_to_linear};
pub use dynamic_source::{
    UiDynamicFrame, UiDynamicFramePayload, UiDynamicFramePump, UiDynamicFramePumps, UiDynamicFrameSink,
    UiDynamicImageSources, UiDynamicNv12Frame, UiDynamicPlanarFrame, UiDynamicSourceFormat, UiDynamicSourceId,
    UiDynamicSourceRefusal, UiDynamicTextureFrame,
};
pub use feature::{
    PreparedWorldUi, UiLayerHandles, UiOverlayFeature, UiOverlayTargetFeature, UiScreenCameraAuthoringPreview,
    UiScreenCameraAuthoringTarget, UiScreenCameraFeature, UiScreenCameraTargetFeature, UiWorldSpaceFeature,
    draw_world_ui_entry, prepare_world_ui_passes,
};
pub use gpu_buffers::{ImageTextureEntry, UiGpuBuffers};
pub use gradient::{
    GradientColorSpace, GradientGeometry, GradientLine, GradientStop, NormalizedGradient, NormalizedStop,
    UiGradientMask,
};
pub use instance::{
    UI_GRADIENT_CONIC, UI_GRADIENT_LINEAR, UI_GRADIENT_RADIAL, UiBackgroundImageLayout, UiBackgroundPositionAxis,
    UiBackgroundSize, UiBackgroundSizeValue, UiBlurAxis, UiBorderStyle, UiCompositeUniform, UiGradientDrawInstance,
    UiGradientGpuInstance, UiGradientQuad, UiGradientStopGpu, UiImageDrawInstance, UiImageGpuInstance, UiImageInstance,
    UiImageLength, UiImagePlacement, UiImageSource, UiObjectImageLayout, UiRectBorder, UiRectGpuInstance,
    UiRectInstance, UiShadowExtra, UiShadowGpuInstance, UiShadowInstance, UiTextGpuInstance, UiTextInstance,
};
pub use layer::{
    COLOR_IDENTITY, UiColorMatrix, UiColorTransform, UiEffect, UiEffectId, UiEffectPass, UiLayerComposite, UiLayerId,
    UiLayerPlan, UiLayerStep, UiLayerTree, UiMaskMode, UiMaskPlacement, UiMaskSource, UiMaterialRef, UiShaderEffect,
    padded_surface_size, ui_canvas_steps, ui_layer_plan, ui_layer_plans, ui_layer_steps, ui_layer_view_end,
};
pub use material::UiMaterialGpuCache;
pub use paint_list::PaintList;
pub use painter::UiPainter;
pub use path::UiPathVertex;
pub use pipeline::{UiPipelineRes, UiPipelines};
pub use pixel_grid::UiPixelGrid;
pub use renderer::{
    UiCameraTargetValidator, UiCameraViewport, UiViewProjection, UiViewSpace, collect_ui_camera_viewports,
    current_ui_view_projection, ensure_ui_camera_viewports, insert_ui_features, install_authored_feature_constructors,
    is_ui_camera_target, register_ui_camera_target_validator, ui_canvas_world_transform, world_ui_raster_scale,
};
pub use upload::resolvers::{ResolvedUiImage, UiImageResolveContext, UiImageResolver, UiImageResolvers};
pub use upload::{register_ui_image_loader, ui_gpu_upload_system};
