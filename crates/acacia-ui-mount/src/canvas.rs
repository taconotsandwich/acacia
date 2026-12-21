use acacia_core::{AssetId, ClockId, Entity, RemovalPolicy};
use acacia_ecs::{Component, World};
use acacia_loader::Handle;
use acacia_node::DescriptorField;
use acacia_window::WindowId;

use acacia_ui_api::UIElementId;
use acacia_ui_core::CompiledUIDocument;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    type Value = Handle<CompiledUIDocument>;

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
    pub document_id: Handle<CompiledUIDocument>,
    #[node_component(rename = "RenderMode")]
    pub mode: RenderMode,
    #[node_component(rename = "ScaleMode")]
    pub scale_mode: CanvasScaleMode,
    #[node_component(rename = "TargetWindow")]
    pub target_window: WindowId,
    #[node_component(rename = "SortLayer", default = 1_u8)]
    pub sort_layer: u8,
    #[node_component(rename = "SortOrder")]
    pub sort_order: i16,
    /// Camera entity for `ScreenSpaceCamera` mode. Required for screen-space
    /// camera canvases; overlay and world-space canvases ignore it.
    #[node_component(rename = "TargetCamera", group = OptionalEntityRefField)]
    pub target_camera: Option<Entity>,
    /// Placement entity for `WorldSpace` mode. Required for world-space
    /// canvases; the entity must carry either a 2D or 3D authored transform.
    #[node_component(rename = "WorldPlacement", group = OptionalEntityRefField)]
    pub world_placement: Option<Entity>,
    #[node_component(rename = "ReferenceResolution", default = [960.0_f32, 540.0_f32])]
    pub reference_resolution: [f32; 2],
    #[node_component(rename = "ScreenMatchMode")]
    pub screen_match_mode: CanvasScreenMatchMode,
    #[node_component(rename = "MatchWidthOrHeight", default = 0.5_f32)]
    pub match_width_or_height: f32,
    #[node_component(rename = "PixelsPerUnit", default = 100.0_f32)]
    pub pixels_per_unit: f32,
    #[node_component(rename = "WorldSize", default = [1.0_f32, 1.0_f32])]
    pub world_size: [f32; 2],
    #[node_component(rename = "DepthTest", default = true)]
    pub depth_test: bool,
    #[node_component(rename = "FaceCamera")]
    pub face_camera: bool,
    /// Optional clock override (`None` defaults by space: `"real"` in screen
    /// space, `"game"` in world space).
    #[node_component(rename = "Clock", group = OptionalClockField)]
    pub clock: Option<ClockId>,
}

impl UICanvas {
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
    pub host: Entity,
    pub element: UIElementId,
}

/// Why [`set_canvas_mount`] refused a mount. The canvas keeps the mount it
/// had.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UICanvasMountRefusal {
    /// The entity to mount is not a live canvas.
    NotACanvas,
    /// The host is not a live canvas.
    HostNotACanvas,
    /// The mount names no element of the host.
    NoElement,
    /// The host is the canvas itself, or is drawn inside it through a chain
    /// of mounts, so the canvas would be drawn inside itself.
    Cycle,
}

impl std::fmt::Display for UICanvasMountRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotACanvas => "the entity is not a live canvas",
            Self::HostNotACanvas => "the mount host is not a live canvas",
            Self::NoElement => "the mount must name an element",
            Self::Cycle => "the mount would draw the canvas inside itself",
        })
    }
}

impl std::error::Error for UICanvasMountRefusal {}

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
    if mount.element.is_none() {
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
