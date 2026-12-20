use std::borrow::Cow;

use acacia_core::{AssetId, Color, Entity};

use crate::camera::{CameraClearMode, CameraViewport};
use crate::camera_source::CameraSourceKind;
use crate::feature::RenderPassEvent;
use crate::material::MaterialPassTag;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum TargetKind {
    CameraColor,
    CameraDepth,
    CameraLdr,
    FrameOutput,
    Named(Cow<'static, str>),
}

/// A typed render target named by a script feature's declared passes.
///
/// Built-in constants name the camera's active color, depth, LDR and frame
/// output targets; [`AcaciaRenderTarget::named`] addresses package-provided or
/// transient graph targets by name without exposing internal pipeline slots.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AcaciaRenderTarget {
    pub(crate) kind: TargetKind,
}

impl AcaciaRenderTarget {
    /// The camera's active scene color target (the latest published scene color).
    pub const CAMERA_COLOR: Self = Self {
        kind: TargetKind::CameraColor,
    };
    /// The camera's depth target.
    pub const CAMERA_DEPTH: Self = Self {
        kind: TargetKind::CameraDepth,
    };
    /// The camera's tone-mapped LDR color target.
    pub const CAMERA_LDR: Self = Self {
        kind: TargetKind::CameraLdr,
    };
    /// The frame output target (swapchain or camera render texture).
    pub const FRAME_OUTPUT: Self = Self {
        kind: TargetKind::FrameOutput,
    };

    /// Address a package-provided or transient graph target by name.
    pub fn named(name: impl Into<Cow<'static, str>>) -> Self {
        Self {
            kind: TargetKind::Named(name.into()),
        }
    }

    /// Canonical name of this target.
    pub fn name(&self) -> &str {
        match &self.kind {
            TargetKind::CameraColor => "camera_color",
            TargetKind::CameraDepth => "camera_depth",
            TargetKind::CameraLdr => "camera_ldr",
            TargetKind::FrameOutput => "frame_output",
            TargetKind::Named(name) => name.as_ref(),
        }
    }

    /// Whether this target is one of the built-in constants.
    pub fn is_built_in(&self) -> bool {
        !matches!(self.kind, TargetKind::Named(_))
    }
}

/// Narrow per-camera view passed into script feature pass declaration.
#[derive(Debug, Clone, PartialEq)]
pub struct AcaciaRenderCamera {
    entity: Option<Entity>,
    kind: Option<CameraSourceKind>,
    is_main: bool,
    viewport: CameraViewport,
    pixel_width: u32,
    pixel_height: u32,
    culling_mask: u32,
    is_capture: bool,
    clear_mode: CameraClearMode,
    renderer: Option<AssetId>,
}

impl AcaciaRenderCamera {
    /// Build a camera view with the given render pixel dimensions.
    pub fn new(pixel_width: u32, pixel_height: u32) -> Self {
        Self {
            entity: None,
            kind: None,
            is_main: false,
            viewport: CameraViewport::FULL,
            pixel_width,
            pixel_height,
            culling_mask: u32::MAX,
            is_capture: false,
            clear_mode: CameraClearMode::Sky,
            renderer: None,
        }
    }

    pub fn entity(&self) -> Option<Entity> {
        self.entity
    }

    pub fn with_entity(mut self, entity: Option<Entity>) -> Self {
        self.entity = entity;
        self
    }

    pub fn kind(&self) -> Option<CameraSourceKind> {
        self.kind
    }

    pub fn with_kind(mut self, kind: Option<CameraSourceKind>) -> Self {
        self.kind = kind;
        self
    }

    pub fn is_main(&self) -> bool {
        self.is_main
    }

    pub fn with_is_main(mut self, is_main: bool) -> Self {
        self.is_main = is_main;
        self
    }

    pub fn viewport(&self) -> CameraViewport {
        self.viewport
    }

    pub fn with_viewport(mut self, viewport: CameraViewport) -> Self {
        self.viewport = viewport;
        self
    }

    pub fn pixel_width(&self) -> u32 {
        self.pixel_width
    }

    pub fn pixel_height(&self) -> u32 {
        self.pixel_height
    }

    pub fn culling_mask(&self) -> u32 {
        self.culling_mask
    }

    pub fn with_culling_mask(mut self, culling_mask: u32) -> Self {
        self.culling_mask = culling_mask;
        self
    }

    pub fn is_capture(&self) -> bool {
        self.is_capture
    }

    pub fn with_is_capture(mut self, is_capture: bool) -> Self {
        self.is_capture = is_capture;
        self
    }

    pub fn clear_mode(&self) -> CameraClearMode {
        self.clear_mode
    }

    pub fn with_clear_mode(mut self, clear_mode: CameraClearMode) -> Self {
        self.clear_mode = clear_mode;
        self
    }

    pub fn renderer(&self) -> Option<AssetId> {
        self.renderer
    }

    pub fn with_renderer(mut self, renderer: Option<AssetId>) -> Self {
        self.renderer = renderer;
        self
    }
}

/// Descriptor for a declared pass that clears a render target.
#[derive(Debug, Clone, PartialEq)]
pub struct ClearTargetPass {
    name: String,
    target: AcaciaRenderTarget,
    color: Color,
    clear_depth: bool,
}

impl ClearTargetPass {
    pub fn new(target: AcaciaRenderTarget) -> Self {
        Self {
            name: String::new(),
            target,
            color: Color::BLACK,
            clear_depth: false,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    pub fn target(&self) -> &AcaciaRenderTarget {
        &self.target
    }

    pub fn color(&self) -> Color {
        self.color
    }

    pub fn with_color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    pub fn clear_depth(&self) -> bool {
        self.clear_depth
    }

    pub fn with_clear_depth(mut self, clear_depth: bool) -> Self {
        self.clear_depth = clear_depth;
        self
    }
}

/// Descriptor for a declared fullscreen blit pass between two color targets.
#[derive(Debug, Clone, PartialEq)]
pub struct BlitPass {
    name: String,
    source: AcaciaRenderTarget,
    destination: AcaciaRenderTarget,
    tint: Color,
    publish_scene_color: bool,
}

impl BlitPass {
    pub fn new(source: AcaciaRenderTarget, destination: AcaciaRenderTarget) -> Self {
        Self {
            name: String::new(),
            source,
            destination,
            tint: Color::WHITE,
            publish_scene_color: false,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    pub fn source(&self) -> &AcaciaRenderTarget {
        &self.source
    }

    pub fn destination(&self) -> &AcaciaRenderTarget {
        &self.destination
    }

    pub fn tint(&self) -> Color {
        self.tint
    }

    pub fn with_tint(mut self, tint: Color) -> Self {
        self.tint = tint;
        self
    }

    pub fn publish_scene_color(&self) -> bool {
        self.publish_scene_color
    }

    pub fn with_publish_scene_color(mut self, publish_scene_color: bool) -> Self {
        self.publish_scene_color = publish_scene_color;
        self
    }
}

/// Descriptor for a declared separable Gaussian blur pass between two color targets.
#[derive(Debug, Clone, PartialEq)]
pub struct BlurPass {
    name: String,
    source: AcaciaRenderTarget,
    destination: AcaciaRenderTarget,
    sigma: f32,
    publish_scene_color: bool,
}

impl BlurPass {
    pub fn new(source: AcaciaRenderTarget, destination: AcaciaRenderTarget) -> Self {
        Self {
            name: String::new(),
            source,
            destination,
            sigma: 2.0,
            publish_scene_color: false,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    pub fn source(&self) -> &AcaciaRenderTarget {
        &self.source
    }

    pub fn destination(&self) -> &AcaciaRenderTarget {
        &self.destination
    }

    pub fn sigma(&self) -> f32 {
        self.sigma
    }

    pub fn with_sigma(mut self, sigma: f32) -> Self {
        self.sigma = sigma;
        self
    }

    pub fn publish_scene_color(&self) -> bool {
        self.publish_scene_color
    }

    pub fn with_publish_scene_color(mut self, publish_scene_color: bool) -> Self {
        self.publish_scene_color = publish_scene_color;
        self
    }
}

/// Descriptor for a declared pass that draws material passes matching a [`MaterialPassTag`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawMaterialPass {
    name: String,
    tag: MaterialPassTag,
    destination: AcaciaRenderTarget,
    depth: Option<AcaciaRenderTarget>,
    culling_mask: Option<u32>,
}

impl DrawMaterialPass {
    pub fn new(tag: MaterialPassTag, destination: AcaciaRenderTarget) -> Self {
        Self {
            name: String::new(),
            tag,
            destination,
            depth: None,
            culling_mask: None,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    pub fn tag(&self) -> &MaterialPassTag {
        &self.tag
    }

    pub fn destination(&self) -> &AcaciaRenderTarget {
        &self.destination
    }

    pub fn depth(&self) -> Option<&AcaciaRenderTarget> {
        self.depth.as_ref()
    }

    pub fn with_depth(mut self, depth: Option<AcaciaRenderTarget>) -> Self {
        self.depth = depth;
        self
    }

    pub fn culling_mask(&self) -> Option<u32> {
        self.culling_mask
    }

    pub fn with_culling_mask(mut self, culling_mask: Option<u32>) -> Self {
        self.culling_mask = culling_mask;
        self
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum PassCommand {
    ClearTarget(ClearTargetPass),
    Blit(BlitPass),
    Blur(BlurPass),
    DrawMaterialPass(DrawMaterialPass),
}

/// Builder through which a script feature declares its per-camera passes.
///
/// Commands are added by method call and encoded into a versioned binary
/// buffer; the command set grows by adding methods without exposing an enum.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AcaciaRenderPasses {
    pub(crate) commands: Vec<PassCommand>,
}

impl AcaciaRenderPasses {
    pub fn new() -> Self {
        Self { commands: Vec::new() }
    }

    pub fn clear_target(&mut self, pass: ClearTargetPass) -> &mut Self {
        self.commands.push(PassCommand::ClearTarget(pass));
        self
    }

    pub fn blit(&mut self, pass: BlitPass) -> &mut Self {
        self.commands.push(PassCommand::Blit(pass));
        self
    }

    pub fn blur(&mut self, pass: BlurPass) -> &mut Self {
        self.commands.push(PassCommand::Blur(pass));
        self
    }

    pub fn draw_material_pass(&mut self, pass: DrawMaterialPass) -> &mut Self {
        self.commands.push(PassCommand::DrawMaterialPass(pass));
        self
    }

    pub fn len(&self) -> usize {
        self.commands.len()
    }

    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    pub fn clear(&mut self) {
        self.commands.clear();
    }
}

/// A script-authored render feature that declares passes for each camera.
pub trait AcaciaRenderFeatureScript: Send + Sync + 'static {
    /// Stable feature identifier used for ordering ties and runtime lookup.
    fn id(&self) -> &str;

    /// Display name shown in diagnostics and editor inspection.
    fn name(&self) -> &str {
        self.id()
    }

    /// Injection point in the renderer's frame.
    fn event(&self) -> RenderPassEvent;

    /// Fine ordering within [`Self::event`], lowest first.
    fn order(&self) -> i32 {
        0
    }

    /// Declare passes to record natively for `camera`.
    fn add_passes(&self, passes: &mut AcaciaRenderPasses, camera: &AcaciaRenderCamera);
}

/// Typed errors produced while encoding, decoding or recording declared script passes.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ScriptPassError {
    #[error("pass buffer header magic does not match ARPB")]
    InvalidMagic,
    #[error("pass buffer format version {version} is not supported")]
    UnsupportedVersion { version: u16 },
    #[error("pass buffer header flags 0x{flags:04x} are not supported")]
    UnsupportedFlags { flags: u16 },
    #[error("pass buffer length {len} exceeds maximum {max} bytes")]
    BufferTooLarge { len: usize, max: usize },
    #[error("pass buffer command count {count} exceeds maximum {max}")]
    TooManyCommands { count: u32, max: u32 },
    #[error("pass buffer ended unexpectedly while decoding")]
    TruncatedBuffer,
    #[error("pass buffer has {remaining} unexpected trailing byte(s)")]
    TrailingBytes { remaining: usize },
    #[error("pass buffer contains invalid UTF-8 text")]
    InvalidUtf8,
    #[error("pass buffer boolean byte must be 0 or 1, got {value}")]
    InvalidBool { value: u8 },
    #[error("pass buffer contains unknown command tag {tag}")]
    UnknownCommand { tag: u16 },
    #[error("pass buffer contains unknown render target tag {tag}")]
    UnknownTargetTag { tag: u8 },
    #[error("render target name \"{name}\" is invalid")]
    InvalidTargetName { name: String },
    #[error("render target \"{target}\" does not exist in the render graph")]
    UnknownTarget { target: String },
    #[error("render target \"{target}\" is incompatible with this pass: {reason}")]
    IncompatibleTarget { target: String, reason: &'static str },
    #[error("pass source and destination cannot both resolve to \"{target}\"")]
    SameSourceAndDestination { target: String },
    #[error("pass color components must all be finite")]
    InvalidColor,
    #[error("blur sigma {sigma} must be finite and non-negative")]
    InvalidSigma { sigma: f32 },
    #[error("render graph rejected declared pass: {detail}")]
    RenderGraph { detail: String },
}

impl From<crate::RenderGraphError> for ScriptPassError {
    fn from(error: crate::RenderGraphError) -> Self {
        Self::RenderGraph {
            detail: error.to_string(),
        }
    }
}
