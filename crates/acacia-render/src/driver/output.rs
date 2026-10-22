use crate::{CameraClearMode, CameraSourceKind, CameraViewport, CurrentRenderView};
use acacia_core::{AssetId, Entity};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderOutputDescriptor {
    pub camera_entity: Option<Entity>,
    pub is_main_camera: bool,
    pub viewport: CameraViewport,
    pub clear_mode: CameraClearMode,
    pub color_clear: Option<acacia_gpu::api::Color>,
    pub clear_depth: bool,
    pub draws_sky: bool,
    pub environment_effects: crate::camera::EnvironmentEffects,
    /// The exposure the camera multiplies scene-referred light by before it
    /// is written to `hdr`. Cameras without photometric exposure use `1.0`.
    pub pre_exposure: f32,
    pub target_texture: Option<u64>,
    pub view: Option<CurrentRenderView>,
    /// The renderer the camera names. `None`, or a renderer with no pipeline in
    /// [`crate::CameraRenderers`], draws with the pipeline of the camera's `kind`
    /// there, else with the live [`crate::RenderPipeline`].
    pub renderer: Option<AssetId>,
    /// The kind of camera the output renders, `None` for an output with no
    /// camera.
    pub kind: Option<CameraSourceKind>,
    /// The layers the camera sees, all of them for an output with no camera.
    pub culling_mask: u32,
    pub zone_point: Option<crate::ZonePoint>,
    pub zone_layers: u32,
    pub capture: bool,
}

impl Default for RenderOutputDescriptor {
    fn default() -> Self {
        Self {
            camera_entity: None,
            is_main_camera: true,
            viewport: CameraViewport::FULL,
            clear_mode: CameraClearMode::SolidColor,
            color_clear: Some(acacia_gpu::api::Color::BLACK),
            clear_depth: true,
            draws_sky: false,
            environment_effects: crate::camera::EnvironmentEffects::ALL,
            pre_exposure: 1.0,
            target_texture: None,
            view: None,
            renderer: None,
            kind: None,
            culling_mask: u32::MAX,
            zone_point: None,
            zone_layers: u32::MAX,
            capture: false,
        }
    }
}
