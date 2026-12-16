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
pub use image_coverage::{UICoverageMask, UICoverageMasks, UIImageCoverage};
pub use image_metrics::UIImageMetrics;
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
    BatchKind, NineSliceSource, UIBatch, UICanvasDrawEntry, UIDrawEntryId, UIDrawList, UIOverlayDrawList,
    UIScreenCameraDrawList, UIWorldSpaceDrawList,
};
pub use batcher::build_draw_list;
pub use clip::{ClipId, ClipShape, ClipTree};
pub use color::{linear_to_srgb, srgb_to_linear};
pub use dynamic_source::{
    UIDynamicFrame, UIDynamicFramePayload, UIDynamicFramePump, UIDynamicFramePumps, UIDynamicFrameSink,
    UIDynamicImageSources, UIDynamicNv12Frame, UIDynamicPlanarFrame, UIDynamicSourceError, UIDynamicSourceFormat,
    UIDynamicSourceId, UIDynamicTextureFrame,
};
pub use feature::{
    PreparedWorldUI, UILayerHandles, AcaciaUIOverlayFeature, AcaciaUIOverlayTargetFeature, UIScreenCameraAuthoringPreview,
    UIScreenCameraAuthoringTarget, AcaciaUIScreenCameraFeature, AcaciaUIScreenCameraTargetFeature, AcaciaUIWorldSpaceFeature,
    draw_world_ui_entry, prepare_world_ui_passes,
};
pub use gpu_buffers::{ImageTextureEntry, UIGpuBuffers};
pub use gradient::{
    GradientColorSpace, GradientGeometry, GradientLine, GradientStop, NormalizedGradient, NormalizedStop,
    UIGradientMask,
};
pub use instance::{
    UI_GRADIENT_CONIC, UI_GRADIENT_LINEAR, UI_GRADIENT_RADIAL, UIBackgroundImageLayout, UIBackgroundPositionAxis,
    UIBackgroundSize, UIBackgroundSizeValue, UIBlurAxis, UIBorderStyle, UICompositeUniform, UIGradientDrawInstance,
    UIGradientGpuInstance, UIGradientQuad, UIGradientStopGpu, UIImageDrawInstance, UIImageGpuInstance, UIImageInstance,
    UIImageLength, UIImagePlacement, UIImageSource, UIObjectImageLayout, UIRectBorder, UIRectGpuInstance,
    UIRectInstance, UIShadowExtra, UIShadowGpuInstance, UIShadowInstance, UITextGpuInstance, UITextInstance,
};
pub use layer::{
    COLOR_IDENTITY, UIColorMatrix, UIColorTransform, UIEffect, UIEffectId, UIEffectPass, UILayerComposite, UILayerId,
    UILayerPlan, UILayerStep, UILayerTree, UIMaskMode, UIMaskPlacement, UIMaskSource, UIMaterialRef, UIShaderEffect,
    padded_surface_size, ui_canvas_steps, ui_layer_plan, ui_layer_plans, ui_layer_steps, ui_layer_view_end,
};
pub use material::UIMaterialGpuCache;
pub use paint_list::PaintList;
pub use painter::UIPainter;
pub use path::UIPathVertex;
pub use pipeline::{UIPipelineRes, UIPipelines};
pub use pixel_grid::UIPixelGrid;
pub use renderer::{
    UICameraTargetValidator, UICameraViewport, UIViewProjection, UIViewSpace, collect_ui_camera_viewports,
    current_ui_view_projection, ensure_ui_camera_viewports, insert_ui_features, install_authored_feature_constructors,
    is_ui_camera_target, register_ui_camera_target_validator, ui_canvas_world_transform, world_ui_raster_scale,
};
pub use upload::resolvers::{ResolvedUIImage, UIImageResolveContext, UIImageResolver, UIImageResolvers};
pub use upload::{register_ui_image_loader, ui_gpu_upload_system};
