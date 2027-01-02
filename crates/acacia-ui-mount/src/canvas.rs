use crate::engine::UICanvasDocumentHandle;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::AssetRef;
use acacia_core::engine::EntityBits;
use acacia_core::{AssetId, ClockId, Entity, RemovalPolicy, Vector2, WindowId};
use acacia_ecs::{Component, World};
use acacia_loader::Handle;
use acacia_node::{DescriptorField, NodeAsset};

macro_rules! ui_enum_field {
    ($ty:ty, $default:expr, [$($variant:ident),+ $(,)?]) => {
        impl acacia_node::DescriptorField for $ty {
            fn descriptor_field_type() -> acacia_api_desc::FieldType {
                acacia_api_desc::enum_field_type!(vec![$(stringify!($variant).to_string()),+])
            }

            fn descriptor_default() -> Self {
                $default
            }

            fn encode_field(&self) -> acacia_binary::Value {
                let name = match self {
                    $(Self::$variant => stringify!($variant),)+
                };
                acacia_binary::Value::String(name.to_string())
            }

            fn decode_field(
                component: &str,
                field: &str,
                value: &acacia_binary::Value,
            ) -> Result<Self, acacia_node::NodeError> {
                let Some(name) = value.as_str() else {
                    return Err(acacia_node::node_component::field_error(
                        component,
                        field,
                        "must be a string",
                    ));
                };
                match name {
                    $(stringify!($variant) => Ok(Self::$variant),)+
                    other => Err(acacia_node::node_component::field_error(
                        component,
                        field,
                        format!("invalid value '{other}'"),
                    )),
                }
            }
        }
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RenderMode {
    ScreenSpaceOverlay,
    ScreenSpaceCamera,
    WorldSpace,
}

ui_enum_field!(
    RenderMode,
    Self::ScreenSpaceOverlay,
    [ScreenSpaceOverlay, ScreenSpaceCamera, WorldSpace]
);

/// Which rectangle a [`RenderMode::ScreenSpaceOverlay`] [`UICanvas`] frames
/// itself into.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(u8)]
#[non_exhaustive]
pub enum CanvasFrameMode {
    /// Cover the whole target window, including any letterbox or pillarbox bars.
    #[default]
    Window = 0,
    /// Frame inside the viewport of `target_camera`, or the window's main camera
    /// when `target_camera` is unset. Uses the full window when no valid window
    /// camera applies; a canvas on another window covers that full window, since
    /// only the primary window draws cameras.
    CameraFrame = 1,
}

ui_enum_field!(CanvasFrameMode, Self::Window, [Window, CameraFrame]);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum CanvasScaleMode {
    ConstantPixelSize,
    ScaleWithScreenSize,
    /// A CSS pixel is 1/96 inch on the monitor the canvas is drawn on, read
    /// from the monitor's density; a monitor that reports none falls back to
    /// one CSS pixel per logical pixel, as `ConstantPixelSize` lays out.
    ConstantPhysicalSize,
}

ui_enum_field!(
    CanvasScaleMode,
    Self::ConstantPixelSize,
    [ConstantPixelSize, ScaleWithScreenSize, ConstantPhysicalSize]
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum CanvasScreenMatchMode {
    MatchWidthOrHeight,
    Expand,
    Shrink,
}

ui_enum_field!(
    CanvasScreenMatchMode,
    Self::MatchWidthOrHeight,
    [MatchWidthOrHeight, Expand, Shrink]
);

/// Preserves `FieldType::AssetRef { asset_type: None }` for `UICanvas.Document`
/// so untyped document picker fixtures continue matching schema expectations,
/// while world-aware deserialization upgrades the id via `AssetServer::load`.
struct UIDocumentAssetField;

impl acacia_node::DescriptorFieldGroup for UIDocumentAssetField {
    type Value = Handle<NodeAsset>;

    fn group_fields(field: &str, _display: &str) -> Vec<acacia_api_desc::FieldDescriptor> {
        vec![acacia_api_desc::field_descriptor!(
            field,
            _display,
            acacia_api_desc::FieldType::AssetRef { asset_type: None },
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut acacia_binary::Table) {
        table.insert(field.to_string(), value.id().encode_field());
    }

    fn decode_group(
        component: &str,
        field: &str,
        table: &acacia_binary::Table,
    ) -> Result<Self::Value, acacia_node::NodeError> {
        match table.get(field) {
            Some(value) => AssetId::decode_field(component, field, value).map(Handle::new),
            None => Ok(Handle::new(AssetId::NIL)),
        }
    }
}

/// Authored placeholder for optional `EntityRef` fields resolved against `World`.
struct OptionalEntityRefField;

impl acacia_node::DescriptorFieldGroup for OptionalEntityRefField {
    type Value = Option<Entity>;

    fn group_fields(field: &str, _display: &str) -> Vec<acacia_api_desc::FieldDescriptor> {
        vec![acacia_api_desc::field_descriptor!(
            field,
            _display,
            acacia_api_desc::FieldType::EntityRef,
        )]
    }

    fn encode_group(_value: &Self::Value, field: &str, table: &mut acacia_binary::Table) {
        table.insert(field.to_string(), acacia_binary::Value::String(String::new()));
    }

    fn decode_group(
        component: &str,
        field: &str,
        table: &acacia_binary::Table,
    ) -> Result<Self::Value, acacia_node::NodeError> {
        let Some(value) = table.get(field) else {
            return Ok(None);
        };
        let Some(raw) = value.as_str() else {
            return Err(acacia_node::node_component::field_error(
                component,
                field,
                "must be a node id string",
            ));
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        trimmed.parse::<AssetId>().map(|_| None).map_err(|error| {
            acacia_node::node_component::field_error(component, field, format!("must be a valid UUID: {error}"))
        })
    }
}

/// Authored codec for [`UICanvas::clock`], treating missing or empty string as
/// `None` (space-based default) while validating explicit clock names.
struct OptionalClockField;

impl acacia_node::DescriptorFieldGroup for OptionalClockField {
    type Value = Option<ClockId>;

    fn group_fields(field: &str, _display: &str) -> Vec<acacia_api_desc::FieldDescriptor> {
        vec![acacia_api_desc::field_descriptor!(
            field,
            _display,
            acacia_api_desc::FieldType::String,
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut acacia_binary::Table) {
        let text = value.map_or_else(String::new, |id| id.as_str().to_string());
        table.insert(field.to_string(), acacia_binary::Value::String(text));
    }

    fn decode_group(
        component: &str,
        field: &str,
        table: &acacia_binary::Table,
    ) -> Result<Self::Value, acacia_node::NodeError> {
        let Some(value) = table.get(field) else {
            return Ok(None);
        };
        let Some(raw) = value.as_str() else {
            return Err(acacia_node::node_component::field_error(
                component,
                field,
                "must be a clock name string",
            ));
        };
        if raw.is_empty() {
            return Ok(None);
        }
        ClockId::new(raw).map(Some).map_err(|error| {
            acacia_node::node_component::field_error(component, field, format!("invalid Clock: {error}"))
        })
    }
}

/// A UI document an entity draws, with its render mode and placement.
/// Cloning a canvas is refused: the UI runtime keeps per-canvas state a copy
/// would not have.
#[derive(Component, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.ui.Canvas",
    display = "UI Canvas",
    category = UI,
    dimension = Any,
    icon = acacia_node::EditorIcons::RECTANGLE_GROUP
)]
#[component(enableable, clone = never)]
pub struct UICanvas {
    #[node_component(rename = "Document", group = UIDocumentAssetField)]
    pub(crate) document_id: Handle<NodeAsset>,
    #[node_component(rename = "RenderMode")]
    pub(crate) mode: RenderMode,
    /// Which rectangle a `ScreenSpaceOverlay` canvas frames itself into
    /// (`Window` by default; `CameraFrame` fits inside `target_camera` or the
    /// window's main camera).
    #[node_component(rename = "FrameMode")]
    pub(crate) frame_mode: CanvasFrameMode,
    #[node_component(rename = "ScaleMode")]
    pub(crate) scale_mode: CanvasScaleMode,
    #[node_component(rename = "TargetWindow")]
    pub(crate) target_window: WindowId,
    #[node_component(rename = "SortLayer", default = SortLayer::new(1))]
    pub(crate) sort_layer: SortLayer,
    #[node_component(rename = "SortOrder")]
    pub(crate) sort_order: SortOrder,
    /// Camera entity for `ScreenSpaceCamera` mode, or an optional explicit
    /// camera for `ScreenSpaceOverlay` canvases with `CanvasFrameMode::CameraFrame`.
    #[node_component(rename = "TargetCamera", group = OptionalEntityRefField)]
    pub(crate) target_camera: Option<Entity>,
    /// Placement entity for `WorldSpace` mode. Required for world-space
    /// canvases; the entity must carry either a 2D or 3D authored transform.
    #[node_component(rename = "WorldPlacement", group = OptionalEntityRefField)]
    pub(crate) world_placement: Option<Entity>,
    #[node_component(rename = "ReferenceResolution", default = [960.0_f32, 540.0_f32])]
    pub(crate) reference_resolution: [f32; 2],
    #[node_component(rename = "ScreenMatchMode")]
    pub(crate) screen_match_mode: CanvasScreenMatchMode,
    #[node_component(rename = "MatchWidthOrHeight", default = 0.5_f32)]
    pub(crate) match_width_or_height: f32,
    /// When `true` on an unmounted screen-space [`CanvasScaleMode::ScaleWithScreenSize`]
    /// canvas, quantize the scale factor in whole physical target pixels (`>= 1`)
    /// so every CSS layout pixel maps to an exact `k x k` square of physical pixels.
    #[node_component(rename = "IntegerScale")]
    pub(crate) integer_scale: bool,
    #[node_component(rename = "PixelsPerUnit", default = 100.0_f32)]
    pub(crate) pixels_per_unit: f32,
    #[node_component(rename = "WorldSize", default = [1.0_f32, 1.0_f32])]
    pub(crate) world_size: [f32; 2],
    #[node_component(rename = "DepthTest", default = true)]
    pub(crate) depth_test: bool,
    #[node_component(rename = "FaceCamera")]
    pub(crate) face_camera: bool,
    /// Optional clock override (`None` defaults by space: `"real"` in screen
    /// space, `"game"` in world space).
    #[node_component(rename = "Clock", group = OptionalClockField)]
    pub(crate) clock: Option<ClockId>,
}

/// The 2D or 3D node a world-space [`UICanvas`] is placed at.
///
/// Scripts build one with `ScriptCtx::ui_world_placement`, which checks that
/// the entity is a live 2D or 3D node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct UIWorldPlacement(Entity);

impl UIWorldPlacement {
    /// The node the canvas is placed at.
    pub const fn entity(&self) -> Entity {
        self.0
    }

    pub(crate) const fn from_entity_unchecked(entity: Entity) -> Self {
        Self(entity)
    }
}

impl Default for UICanvas {
    fn default() -> Self {
        Self {
            document_id: Handle::new(AssetId::NIL),
            mode: RenderMode::ScreenSpaceOverlay,
            frame_mode: CanvasFrameMode::Window,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: WindowId::PRIMARY,
            sort_layer: SortLayer::new(1),
            sort_order: SortOrder::new(0),
            target_camera: None,
            world_placement: None,
            reference_resolution: [960.0, 540.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            integer_scale: false,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: true,
            face_camera: false,
            clock: None,
        }
    }
}

impl UICanvas {
    pub fn document_id(&self) -> AssetRef<NodeAsset> {
        AssetRef::new(self.document_id.id())
    }

    pub fn set_document_id(&mut self, document_id: AssetRef<NodeAsset>) {
        if self.document_id.id() != document_id.id() {
            self.set_document_id_handle(Handle::new(document_id.id()));
        }
    }

    #[must_use]
    pub fn with_document_id(mut self, document_id: AssetRef<NodeAsset>) -> Self {
        self.set_document_id(document_id);
        self
    }

    pub const fn mode(&self) -> RenderMode {
        self.mode
    }

    pub fn set_mode(&mut self, mode: RenderMode) {
        self.mode = mode;
    }

    #[must_use]
    pub const fn with_mode(mut self, mode: RenderMode) -> Self {
        self.mode = mode;
        self
    }

    pub const fn frame_mode(&self) -> CanvasFrameMode {
        self.frame_mode
    }

    pub fn set_frame_mode(&mut self, frame_mode: CanvasFrameMode) {
        self.frame_mode = frame_mode;
    }

    #[must_use]
    pub const fn with_frame_mode(mut self, frame_mode: CanvasFrameMode) -> Self {
        self.frame_mode = frame_mode;
        self
    }

    pub const fn scale_mode(&self) -> CanvasScaleMode {
        self.scale_mode
    }

    pub fn set_scale_mode(&mut self, scale_mode: CanvasScaleMode) {
        self.scale_mode = scale_mode;
    }

    #[must_use]
    pub const fn with_scale_mode(mut self, scale_mode: CanvasScaleMode) -> Self {
        self.scale_mode = scale_mode;
        self
    }

    pub const fn target_window(&self) -> WindowId {
        self.target_window
    }

    pub fn set_target_window(&mut self, target_window: WindowId) {
        self.target_window = target_window;
    }

    #[must_use]
    pub const fn with_target_window(mut self, target_window: WindowId) -> Self {
        self.target_window = target_window;
        self
    }

    pub const fn sort_layer(&self) -> SortLayer {
        self.sort_layer
    }

    pub fn set_sort_layer(&mut self, sort_layer: SortLayer) {
        self.sort_layer = sort_layer;
    }

    #[must_use]
    pub const fn with_sort_layer(mut self, sort_layer: SortLayer) -> Self {
        self.sort_layer = sort_layer;
        self
    }

    pub const fn sort_order(&self) -> SortOrder {
        self.sort_order
    }

    pub fn set_sort_order(&mut self, sort_order: SortOrder) {
        self.sort_order = sort_order;
    }

    #[must_use]
    pub const fn with_sort_order(mut self, sort_order: SortOrder) -> Self {
        self.sort_order = sort_order;
        self
    }

    pub const fn target_camera(&self) -> Option<acacia_render::CameraRef> {
        match self.target_camera {
            Some(entity) => Some(acacia_render::engine::camera_ref_from_entity_unchecked(entity)),
            None => None,
        }
    }

    pub fn set_target_camera(&mut self, target_camera: Option<acacia_render::CameraRef>) {
        self.target_camera = target_camera.map(|camera| camera.entity());
    }

    #[must_use]
    pub const fn with_target_camera(mut self, target_camera: Option<acacia_render::CameraRef>) -> Self {
        self.target_camera = match target_camera {
            Some(camera) => Some(camera.entity()),
            None => None,
        };
        self
    }

    pub const fn world_placement(&self) -> Option<UIWorldPlacement> {
        match self.world_placement {
            Some(entity) => Some(UIWorldPlacement::from_entity_unchecked(entity)),
            None => None,
        }
    }

    pub fn set_world_placement(&mut self, world_placement: Option<UIWorldPlacement>) {
        self.world_placement = world_placement.map(|placement| placement.entity());
    }

    #[must_use]
    pub const fn with_world_placement(mut self, world_placement: Option<UIWorldPlacement>) -> Self {
        self.world_placement = match world_placement {
            Some(placement) => Some(placement.entity()),
            None => None,
        };
        self
    }

    pub const fn reference_resolution(&self) -> Vector2 {
        Vector2::from_array(self.reference_resolution)
    }

    pub fn set_reference_resolution(&mut self, reference_resolution: Vector2) {
        self.reference_resolution = reference_resolution.to_array();
    }

    #[must_use]
    pub const fn with_reference_resolution(mut self, reference_resolution: Vector2) -> Self {
        self.reference_resolution = reference_resolution.to_array();
        self
    }

    pub const fn screen_match_mode(&self) -> CanvasScreenMatchMode {
        self.screen_match_mode
    }

    pub fn set_screen_match_mode(&mut self, screen_match_mode: CanvasScreenMatchMode) {
        self.screen_match_mode = screen_match_mode;
    }

    #[must_use]
    pub const fn with_screen_match_mode(mut self, screen_match_mode: CanvasScreenMatchMode) -> Self {
        self.screen_match_mode = screen_match_mode;
        self
    }

    pub const fn match_width_or_height(&self) -> f32 {
        self.match_width_or_height
    }

    pub fn set_match_width_or_height(&mut self, match_width_or_height: f32) {
        self.match_width_or_height = match_width_or_height;
    }

    #[must_use]
    pub const fn with_match_width_or_height(mut self, match_width_or_height: f32) -> Self {
        self.match_width_or_height = match_width_or_height;
        self
    }

    pub const fn integer_scale(&self) -> bool {
        self.integer_scale
    }

    pub fn set_integer_scale(&mut self, integer_scale: bool) {
        self.integer_scale = integer_scale;
    }

    #[must_use]
    pub const fn with_integer_scale(mut self, integer_scale: bool) -> Self {
        self.integer_scale = integer_scale;
        self
    }

    pub const fn pixels_per_unit(&self) -> f32 {
        self.pixels_per_unit
    }

    pub fn set_pixels_per_unit(&mut self, pixels_per_unit: f32) {
        self.pixels_per_unit = pixels_per_unit;
    }

    #[must_use]
    pub const fn with_pixels_per_unit(mut self, pixels_per_unit: f32) -> Self {
        self.pixels_per_unit = pixels_per_unit;
        self
    }

    pub const fn world_size(&self) -> Vector2 {
        Vector2::from_array(self.world_size)
    }

    pub fn set_world_size(&mut self, world_size: Vector2) {
        self.world_size = world_size.to_array();
    }

    #[must_use]
    pub const fn with_world_size(mut self, world_size: Vector2) -> Self {
        self.world_size = world_size.to_array();
        self
    }

    pub const fn depth_test(&self) -> bool {
        self.depth_test
    }

    pub fn set_depth_test(&mut self, depth_test: bool) {
        self.depth_test = depth_test;
    }

    #[must_use]
    pub const fn with_depth_test(mut self, depth_test: bool) -> Self {
        self.depth_test = depth_test;
        self
    }

    pub const fn face_camera(&self) -> bool {
        self.face_camera
    }

    pub fn set_face_camera(&mut self, face_camera: bool) {
        self.face_camera = face_camera;
    }

    #[must_use]
    pub const fn with_face_camera(mut self, face_camera: bool) -> Self {
        self.face_camera = face_camera;
        self
    }

    pub const fn clock(&self) -> Option<ClockId> {
        self.clock
    }

    pub fn set_clock(&mut self, clock: Option<ClockId>) {
        self.clock = clock;
    }

    #[must_use]
    pub const fn with_clock(mut self, clock: Option<ClockId>) -> Self {
        self.clock = clock;
        self
    }

    /// Default clock domain for a canvas render mode (`"real"` in screen
    /// space, `"game"` in world space).
    pub(crate) const fn default_clock_for_mode(mode: RenderMode) -> ClockId {
        match mode {
            RenderMode::ScreenSpaceOverlay | RenderMode::ScreenSpaceCamera => ClockId::REAL,
            RenderMode::WorldSpace => ClockId::GAME,
        }
    }

    /// Resolved clock domain driving this canvas: [`Self::clock`] when set,
    /// otherwise [`Self::default_clock_for_mode`].
    pub const fn effective_clock(&self) -> ClockId {
        match self.clock {
            Some(clock) => clock,
            None => Self::default_clock_for_mode(self.mode),
        }
    }
}

/// Mounts a canvas at an element of another canvas, the way a component
/// container embeds a component inside a host.
///
/// A canvas carrying this is laid out in the content box of `element`, an
/// element of the canvas on `host`: that box is its viewport, its viewport
/// units are hundredths of it, and it follows the box as the host lays out,
/// scrolls and resizes. It is drawn on the window its host is drawn on, in
/// the host's paint order at that element, so whatever the host paints later
/// stays above it. Its own popups are the window's: they are placed against
/// the window, drawn over everything the host draws and pointed at wherever
/// they are. Where canvases mounted at one element, or at elements one inside
/// another, overlap, the one drawn over the others takes the pointer; one
/// mounted at an element is drawn over those mounted inside it. Tab walks the
/// canvas where the element is in the host's order, after what the element
/// holds. While mounted, the canvas's own window, render mode, scale mode and
/// sort order are not read.
///
/// An element that is not shown, a handle that no longer names an element of
/// the host, or a host that is not placed itself leaves the canvas laid out in
/// nothing, drawing nothing. Element handles are runtime identities, so a
/// mount is not saved with a scene, and cloning one is refused.
///
/// [`set_canvas_mount`] sets one, and refuses a mount that would draw a canvas
/// inside itself. A mount places the canvas it is on, so removing the canvas
/// removes the mount with it.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
#[component(clone = never)]
pub struct UICanvasMount {
    pub(crate) host: Entity,
    pub(crate) element: Entity,
}

impl UICanvasMount {
    /// Mount a canvas at `element` inside `host`.
    pub const fn new(host: Entity, element: Entity) -> Self {
        Self { host, element }
    }

    /// Host canvas entity whose element hosts the mounted canvas.
    pub const fn host(&self) -> Entity {
        self.host
    }

    /// Element entity of `host` whose content box the mounted canvas fills.
    pub const fn element(&self) -> Entity {
        self.element
    }
}

/// Why [`set_canvas_mount`] refused a mount. The canvas keeps the mount it
/// had.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UICanvasMountRefusal {
    /// The entity to mount is not a live canvas.
    #[error("the entity is not a live canvas")]
    NotACanvas,
    /// The host is not a live canvas.
    #[error("the mount host is not a live canvas")]
    HostNotACanvas,
    /// The mount names no element of the host.
    #[error("the mount must name an element")]
    NoElement,
    /// The host is the canvas itself, or is drawn inside it through a chain
    /// of mounts, so the canvas would be drawn inside itself.
    #[error("the mount would draw the canvas inside itself")]
    Cycle,
}

/// Mount `canvas` at an element of another canvas, or with `None` draw it on
/// its own window again.
///
/// A canvas is never drawn inside itself: a host that is the canvas, or that
/// is mounted in it through any chain of mounts, is refused, and so is a host
/// that is not a live canvas and a mount that names no element. A refused
/// mount leaves the canvas as it was.
pub fn set_canvas_mount(
    world: &mut World,
    canvas: Entity,
    mount: Option<UICanvasMount>,
) -> Result<(), UICanvasMountRefusal> {
    if !is_canvas(world, canvas) {
        return Err(UICanvasMountRefusal::NotACanvas);
    }
    let Some(mount) = mount else {
        world.remove_component::<UICanvasMount>(canvas);
        return Ok(());
    };
    if !is_canvas(world, mount.host) {
        return Err(UICanvasMountRefusal::HostNotACanvas);
    }
    if mount.element == Entity::PLACEHOLDER {
        return Err(UICanvasMountRefusal::NoElement);
    }
    // Out from the host through the canvases it is drawn in. A loop set some
    // other way, which `canvas` is not on, is walked round once.
    let mut walked = Vec::new();
    let mut current = Some(mount.host);
    while let Some(outer) = current {
        if outer == canvas {
            return Err(UICanvasMountRefusal::Cycle);
        }
        if walked.contains(&outer) {
            break;
        }
        walked.push(outer);
        current = world.get_component::<UICanvasMount>(outer).map(|outer| outer.host);
    }
    world.insert(canvas, mount);
    Ok(())
}

/// Whether `entity` is alive and carries a canvas.
fn is_canvas(world: &World, entity: Entity) -> bool {
    world.is_alive(entity) && world.get_component::<UICanvas>(entity).is_some()
}

/// Register the canvas components on `world`, a mount going with the canvas
/// it places whenever that canvas is removed.
pub fn register_canvas_components(world: &mut World) {
    crate::components::register_ui_element_components(world);
    let canvas = world.register_component::<UICanvas>("UICanvas");
    let mount = world.register_component::<UICanvasMount>("UICanvasMount");
    let placed = world.component_registry().get(mount).is_some_and(|info| {
        info.required_components
            .iter()
            .any(|required| required.type_id == canvas)
    });
    if placed {
        return;
    }
    // No default: a mount alone adds no canvas, it is only removed with one.
    let mut registry = world.component_registry_mut();
    registry.add_required_by_id(mount, canvas, "UICanvas", None, RemovalPolicy::Cascade);
    registry.rebuild_required_by();
}

#[cfg(test)]
#[path = "tests/canvas.rs"]
mod tests;
