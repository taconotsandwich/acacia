use std::collections::HashMap;

use acacia_api_desc::{DescriptorKey, DescriptorRef, FieldDescriptor, FieldType};
use acacia_binary::{Table, Value};
use acacia_core::{AssetId, Color, Entity};
use acacia_ecs::{Resource, World};
use acacia_node::node_component::{field_error, group_key};
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeError};
use glam::{Mat4, Quat, Vec2};

use crate::camera_source::CameraSourceKind;

/// Typed reference to an entity carrying a 2D or 3D camera component.
///
/// Scripts construct a `CameraRef` through `CameraRefScriptExt::from_entity`,
/// which verifies that the entity is alive and registered as a camera target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CameraRef(Entity);

impl CameraRef {
    /// The underlying camera entity.
    pub const fn entity(&self) -> Entity {
        self.0
    }

    pub(crate) const fn from_entity_unchecked(entity: Entity) -> Self {
        Self(entity)
    }
}

#[non_exhaustive]
#[repr(u8)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CameraClearMode {
    #[default]
    Sky,
    SolidColor,
    DepthOnly,
    DontClear,
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CameraRenderType {
    #[default]
    Base,
    Overlay,
}

/// Where a 3D camera's exposure value comes from. A camera that names none
/// takes the project's default, which is Fixed unless the project sets one.
#[non_exhaustive]
#[repr(u8)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ExposureMode {
    /// The authored EV100.
    #[default]
    Fixed,
    /// The EV100 that suits the luminance the camera measured in the frames
    /// before, reached at the camera's adaptation speeds.
    Automatic,
    /// The EV100 the lens aperture, the shutter time and the ISO give.
    Physical,
}

impl ExposureMode {
    /// Every mode, in the order a settings file counts them.
    pub const ALL: &'static [Self] = &[Self::Fixed, Self::Automatic, Self::Physical];

    /// The name a node file stores the mode as.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Fixed => "Fixed",
            Self::Automatic => "Automatic",
            Self::Physical => "Physical",
        }
    }

    /// The mode a node file names `name`.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|mode| mode.name() == name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CameraViewport {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl CameraViewport {
    pub const FULL: Self = Self {
        x: 0.0,
        y: 0.0,
        width: 1.0,
        height: 1.0,
    };

    /// Whether the rectangle is finite, not empty and inside the target.
    pub(crate) fn is_inside_target(self) -> bool {
        (0.0..=1.0).contains(&self.x)
            && (0.0..=1.0).contains(&self.y)
            && self.width > 0.0
            && self.height > 0.0
            && self.x + self.width <= 1.0
            && self.y + self.height <= 1.0
    }

    pub fn sanitized(self) -> Self {
        if !self.x.is_finite() || !self.y.is_finite() || !self.width.is_finite() || !self.height.is_finite() {
            return Self::FULL;
        }

        let x = self.x.clamp(0.0, 1.0);
        let y = self.y.clamp(0.0, 1.0);
        let width = if self.width > 0.0 { self.width } else { 1.0 };
        let height = if self.height > 0.0 { self.height } else { 1.0 };
        let width = width.min(1.0 - x);
        let height = height.min(1.0 - y);

        if width <= 0.0 || height <= 0.0 {
            return Self::FULL;
        }

        Self { x, y, width, height }
    }
}

impl Default for CameraViewport {
    fn default() -> Self {
        Self::FULL
    }
}

impl DescriptorField for CameraClearMode {
    fn descriptor_field_type() -> FieldType {
        acacia_api_desc::enum_field_type!(vec![
            "Sky".to_string(),
            "SolidColor".to_string(),
            "DepthOnly".to_string(),
            "DontClear".to_string(),
        ])
    }

    fn descriptor_default() -> Self {
        Self::Sky
    }

    fn encode_field(&self) -> Value {
        Value::String(
            match self {
                Self::Sky => "Sky",
                Self::SolidColor => "SolidColor",
                Self::DepthOnly => "DepthOnly",
                Self::DontClear => "DontClear",
            }
            .to_string(),
        )
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        let Some(text) = value.as_str() else {
            return Err(field_error(component, field, "must be a string"));
        };
        match text {
            "Sky" => Ok(Self::Sky),
            "SolidColor" => Ok(Self::SolidColor),
            "DepthOnly" => Ok(Self::DepthOnly),
            "DontClear" => Ok(Self::DontClear),
            other => Err(field_error(component, field, format!("has invalid value '{other}'"))),
        }
    }
}

impl DescriptorField for CameraRenderType {
    fn descriptor_field_type() -> FieldType {
        acacia_api_desc::enum_field_type!(vec!["Base".to_string(), "Overlay".to_string()])
    }

    fn descriptor_default() -> Self {
        Self::Base
    }

    fn encode_field(&self) -> Value {
        Value::String(
            match self {
                Self::Base => "Base",
                Self::Overlay => "Overlay",
            }
            .to_string(),
        )
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        let Some(text) = value.as_str() else {
            return Err(field_error(component, field, "must be a string"));
        };
        match text {
            "Base" => Ok(Self::Base),
            "Overlay" => Ok(Self::Overlay),
            other => Err(field_error(component, field, format!("has invalid value '{other}'"))),
        }
    }
}

/// A camera's renderer reference: one id type per camera family, so the
/// inspector's picker lists only the renderer assets that family can draw with.
/// The nil id names no renderer, and the camera draws with the project default
/// for its family.
macro_rules! camera_renderer_id {
    ($(#[$doc:meta])* $name:ident, $asset_type:literal) => {
        $(#[$doc])*
        #[repr(transparent)]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
        pub struct $name(pub AssetId);

        impl $name {
            /// The authored type of the renderer assets this id may name.
            pub const ASSET_TYPE: &'static str = $asset_type;

            /// The renderer asset this camera names, or `None` when it uses the
            /// project default.
            pub fn asset(self) -> Option<AssetId> {
                (self.0 != AssetId::NIL).then_some(self.0)
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self(AssetId::NIL)
            }
        }

        impl DescriptorField for $name {
            fn descriptor_field_type() -> FieldType {
                FieldType::AssetRef {
                    asset_type: Some(DescriptorRef::new(
                        DescriptorKey::new(Self::ASSET_TYPE)
                            .expect("a renderer asset type is a descriptor key"),
                    )),
                }
            }

            fn descriptor_default() -> Self {
                Self::default()
            }

            fn encode_field(&self) -> Value {
                self.0.encode_field()
            }

            fn decode_field(
                component: &str,
                field: &str,
                value: &Value,
            ) -> Result<Self, NodeError> {
                AssetId::decode_field(component, field, value).map(Self)
            }
        }
    };
}

/// The renderer asset a `Camera3D` names in an [`AssetRef`](acacia_core::AssetRef).
pub struct AcaciaRenderer3D;

/// The renderer asset a `Camera2D` names in an [`AssetRef`](acacia_core::AssetRef).
pub struct AcaciaRenderer2D;

impl acacia_core::Resource for AcaciaRenderer3D {}

impl acacia_core::Resource for AcaciaRenderer2D {}

impl acacia_core::Asset for AcaciaRenderer3D {
    const TYPE_NAME: &'static str = AcaciaRenderer3DId::ASSET_TYPE;
}

impl acacia_core::Asset for AcaciaRenderer2D {
    const TYPE_NAME: &'static str = AcaciaRenderer2DId::ASSET_TYPE;
}

camera_renderer_id!(
    /// The 3D renderer a `Camera3D` draws with.
    AcaciaRenderer3DId,
    "acacia.render.renderer3d"
);
camera_renderer_id!(
    /// The 2D renderer a `Camera2D` draws with.
    AcaciaRenderer2DId,
    "acacia.render.renderer2d"
);

/// A camera's clear colour authors as four scalars suffixed `R`, `G`, `B` and
/// `A`, each defaulting to opaque black. Both cameras fan it out that way, so
/// one adapter serves them, and it lives here because that is the deepest crate
/// both reach. A channel outside 0 to 1 loads as the nearest one inside.
///
/// It stays separate from `Color`'s own conversion, which keeps the four
/// channels under one key and defaults to opaque white.
pub struct ClearColorKeys;

impl DescriptorFieldGroup for ClearColorKeys {
    type Value = Color;

    fn group_fields(field: &str, _display: &str) -> Vec<FieldDescriptor> {
        ["R", "G", "B", "A"]
            .into_iter()
            .map(|channel| {
                acacia_api_desc::field_descriptor!(
                    format!("{field}{channel}"),
                    format!("{_display} {channel}"),
                    FieldType::F32,
                )
            })
            .collect()
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        let channels = [value.r(), value.g(), value.b(), value.a()];
        for (channel, component) in ["R", "G", "B", "A"].into_iter().zip(channels) {
            table.insert(format!("{field}{channel}"), component.encode_field());
        }
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        Ok(acacia_core::engine::color(
            group_key(component, &format!("{field}R"), table, 0.0)?,
            group_key(component, &format!("{field}G"), table, 0.0)?,
            group_key(component, &format!("{field}B"), table, 0.0)?,
            group_key(component, &format!("{field}A"), table, 1.0)?,
        ))
    }
}

/// A viewport authors as four scalars named for the field plus the rectangle's
/// components, and the assembled rectangle goes through [`CameraViewport::sanitized`]
/// so an authored file can never hand the render graph a viewport outside the
/// target. That last step is why the fan-out belongs to the type rather than to
/// four independent `f32` fields.
impl DescriptorFieldGroup for CameraViewport {
    type Value = Self;

    fn group_fields(field: &str, _display: &str) -> Vec<FieldDescriptor> {
        vec![
            acacia_api_desc::field_descriptor!(format!("{field}X"), format!("{_display} X"), FieldType::F32,),
            acacia_api_desc::field_descriptor!(format!("{field}Y"), format!("{_display} Y"), FieldType::F32,),
            acacia_api_desc::field_descriptor!(format!("{field}Width"), format!("{_display} Width"), FieldType::F32,),
            acacia_api_desc::field_descriptor!(format!("{field}Height"), format!("{_display} Height"), FieldType::F32,),
        ]
    }

    fn encode_group(value: &Self, field: &str, table: &mut Table) {
        table.insert(format!("{field}X"), value.x.encode_field());
        table.insert(format!("{field}Y"), value.y.encode_field());
        table.insert(format!("{field}Width"), value.width.encode_field());
        table.insert(format!("{field}Height"), value.height.encode_field());
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self, NodeError> {
        Ok(Self {
            x: group_key(component, &format!("{field}X"), table, 0.0)?,
            y: group_key(component, &format!("{field}Y"), table, 0.0)?,
            width: group_key(component, &format!("{field}Width"), table, 1.0)?,
            height: group_key(component, &format!("{field}Height"), table, 1.0)?,
        }
        .sanitized())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CameraViewportPixels {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

pub type CameraViewportProvider = fn(world: &World, viewports: &mut HashMap<Entity, CameraViewport>);
pub type CameraTargetValidator = fn(world: &World, target: Entity) -> bool;
/// Adds the cameras that draw into a render texture, by the raw bits of the
/// texture's handle in the render texture registry.
pub type CameraTargetTextureProvider = fn(world: &World, targets: &mut HashMap<Entity, u64>);
/// Reports the winning base camera of one [`CameraSourceKind`] that draws into
/// the window (active, with a transform, admitted by any exclusive-camera
/// override, excluding render-texture and overlay cameras), together with its
/// priority.
pub type WindowMainCameraProvider = fn(world: &World) -> Option<(Entity, i32)>;

#[derive(Default)]
pub struct CameraViewportProviders {
    viewport_providers: Vec<CameraViewportProvider>,
    target_validators: Vec<CameraTargetValidator>,
    target_texture_providers: Vec<CameraTargetTextureProvider>,
    window_main_camera_providers: HashMap<CameraSourceKind, WindowMainCameraProvider>,
}

impl Resource for CameraViewportProviders {}

impl CameraViewportProviders {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_viewport_provider(&mut self, provider: CameraViewportProvider) {
        self.viewport_providers.push(provider);
    }

    pub fn register_target_validator(&mut self, validator: CameraTargetValidator) {
        self.target_validators.push(validator);
    }

    pub fn register_target_texture_provider(&mut self, provider: CameraTargetTextureProvider) {
        self.target_texture_providers.push(provider);
    }

    /// Register `provider` as the window main camera selector for `kind`,
    /// replacing any previous registration for `kind`.
    pub fn register_window_main_camera_provider(&mut self, kind: CameraSourceKind, provider: WindowMainCameraProvider) {
        self.window_main_camera_providers.insert(kind, provider);
    }

    pub fn collect_viewports(&self, world: &World, viewports: &mut HashMap<Entity, CameraViewport>) {
        for provider in &self.viewport_providers {
            provider(world, viewports);
        }
    }

    pub fn is_target_camera(&self, world: &World, target: Entity) -> bool {
        self.target_validators.iter().any(|validator| validator(world, target))
    }

    pub fn collect_target_textures(&self, world: &World, targets: &mut HashMap<Entity, u64>) {
        for provider in &self.target_texture_providers {
            provider(world, targets);
        }
    }

    /// Select the window's main camera across all registered camera kinds by
    /// comparing `(priority, kind)`, matching the render driver's draw order
    /// independent of plugin registration order.
    pub fn window_main_camera(&self, world: &World) -> Option<Entity> {
        self.window_main_camera_providers
            .iter()
            .filter_map(|(&kind, provider)| {
                let (entity, priority) = provider(world)?;
                Some((priority, kind, entity))
            })
            .max_by_key(|&(priority, kind, _)| (priority, kind))
            .map(|(_, _, entity)| entity)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CurrentRenderCamera {
    pub entity: Option<Entity>,
    pub is_main: bool,
    pub target_texture: Option<u64>,
    /// The kind of camera being rendered, `None` for an output with no camera.
    pub kind: Option<CameraSourceKind>,
    /// The layers the camera sees.
    pub culling_mask: u32,
}

impl Resource for CurrentRenderCamera {}

pub fn collect_camera_viewports(world: &World, viewports: &mut HashMap<Entity, CameraViewport>) {
    viewports.clear();
    if let Some(providers) = world.get_resource::<CameraViewportProviders>() {
        providers.collect_viewports(world, viewports);
    }
}

pub fn is_camera_target(world: &World, target: Entity) -> bool {
    world
        .get_resource::<CameraViewportProviders>()
        .is_some_and(|providers| providers.is_target_camera(world, target))
}

/// The render texture every camera that draws into one draws into, by camera.
/// A camera that draws into its window is left out.
pub fn collect_camera_target_textures(world: &World, targets: &mut HashMap<Entity, u64>) {
    targets.clear();
    if let Some(providers) = world.get_resource::<CameraViewportProviders>() {
        providers.collect_target_textures(world, targets);
    }
}

/// The window's main camera across all registered camera kinds: the base camera
/// that draws into the window last on top.
///
/// Each registered [`CameraSourceKind`] contributes its winning base camera
/// drawing into the window (active, with a transform, admitted by any
/// exclusive-camera override, excluding render-texture and overlay cameras,
/// with lower entity index winning ties inside a kind). Across kinds, higher
/// priority wins, and equal priority follows [`CameraSourceKind`] order
/// (matching the render driver's camera plan, independent of plugin
/// registration order).
///
/// This is distinct from:
/// - [`RenderOutputDescriptor::is_main_camera`](crate::RenderOutputDescriptor::is_main_camera)
///   and [`CurrentRenderCamera::is_main`], which mark the main camera of the
///   frame's base kind in the render driver;
/// - per-kind selectors (`acacia_render2d::active_camera_2d` and
///   `acacia_render3d::main_camera_3d`), which stay within one camera kind and
///   include cameras targeting render textures.
pub fn window_main_camera(world: &World) -> Option<Entity> {
    world
        .get_resource::<CameraViewportProviders>()
        .and_then(|providers| providers.window_main_camera(world))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderViewSpace {
    World3D,
    World2D,
}

/// The view an output renders, for the passes that draw what its camera
/// sees. The driver resolves it against the view's history before it
/// prepares the output: its previous frame, and the jitter of its
/// projection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurrentRenderView {
    pub entity: Option<Entity>,
    pub space: RenderViewSpace,
    /// The view-projection the view draws with this frame: the camera's,
    /// offset by [`Self::jitter`].
    pub view_projection: Mat4,
    /// The camera's view-projection, without the jitter: what culling and
    /// motion work from.
    pub unjittered_view_projection: Mat4,
    /// The unjittered view-projection of the view's previous frame, or of
    /// this frame when the view has no history.
    pub previous_view_projection: Mat4,
    /// How far the projection is offset this frame, in clip space, x right
    /// and y up: within half a render pixel when the view's pipeline
    /// resolves over frames and the view has a history, else zero.
    pub jitter: Vec2,
    /// The jitter of the view's previous frame.
    pub previous_jitter: Vec2,
    pub camera_rotation: Quat,
    pub target_texture: Option<u64>,
}

impl Resource for CurrentRenderView {}

impl CurrentRenderView {
    /// The view of a camera seeing through `view_projection`, unjittered and
    /// unmoved since its previous frame until the driver resolves it.
    pub fn new(
        entity: Option<Entity>,
        space: RenderViewSpace,
        view_projection: Mat4,
        camera_rotation: Quat,
        target_texture: Option<u64>,
    ) -> Self {
        Self {
            entity,
            space,
            view_projection,
            unjittered_view_projection: view_projection,
            previous_view_projection: view_projection,
            jitter: Vec2::ZERO,
            previous_jitter: Vec2::ZERO,
            camera_rotation,
            target_texture,
        }
    }

    /// `projection`, the camera's, offset by this view's jitter.
    pub fn jitter_projection(&self, projection: Mat4) -> Mat4 {
        crate::jitter::jitter_projection(projection, self.jitter)
    }

    /// This view with its projections cropped to `upscale`'s visible output
    /// sub-rectangle. Returns `self` unchanged when `upscale` covers the full
    /// `[0, 0, 1, 1]` source rectangle.
    pub fn cropped_to_output(self, upscale: crate::driver::OutputUpscale) -> Self {
        if !upscale.has_custom_source_uv() {
            return self;
        }
        Self {
            view_projection: upscale.crop_view_projection(self.view_projection),
            unjittered_view_projection: upscale.crop_view_projection(self.unjittered_view_projection),
            previous_view_projection: upscale.crop_view_projection(self.previous_view_projection),
            ..self
        }
    }

    /// This view in a frame that follows one drawn through
    /// `previous_view_projection`, if any, jittered by `jitter` after
    /// `previous_jitter`.
    pub(crate) fn resolved(self, previous_view_projection: Option<Mat4>, jitter: Vec2, previous_jitter: Vec2) -> Self {
        Self {
            view_projection: crate::jitter::jitter_projection(self.unjittered_view_projection, jitter),
            previous_view_projection: previous_view_projection.unwrap_or(self.unjittered_view_projection),
            jitter,
            previous_jitter,
            ..self
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurrentRenderCameraOutput {
    pub clear_mode: CameraClearMode,
    pub clears_color: bool,
    pub clears_depth: bool,
    pub draws_sky: bool,
    pub environment_effects: crate::camera::EnvironmentEffects,
    /// The exposure scene-referred light was multiplied by before it was
    /// written to `hdr`. Cameras without photometric exposure use `1.0`.
    pub pre_exposure: f32,
    pub capture: bool,
    /// Whether a feature drawing in the output samples
    /// [`MOTION`](crate::motion::MOTION), so the objects that moved write
    /// it. A capture is a still and never does.
    pub motion_vectors: bool,
    /// Whether the view is drawn through a jittered projection that a
    /// feature resolves over frames, so the passes drawing what has no
    /// motion write [`REACTIVE`](crate::reactive::REACTIVE). A capture is a
    /// still and never jitters.
    pub jitters: bool,
}

impl Resource for CurrentRenderCameraOutput {}

pub use crate::environment_effects::EnvironmentEffects;

#[cfg(test)]
#[path = "tests/camera/mod.rs"]
mod tests;
