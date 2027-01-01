use std::collections::HashSet;

#[cfg(feature = "plugin")]
use acacia_editor_protocol::viewport::ToolView;
use acacia_editor_protocol::viewport::{GizmoDepthMode, ShapeValidationError, ToolShape};
use acacia_input_core::Key;

pub use acacia_editor_protocol::viewport::{
    ToolDrawOutput, ToolHandle, ToolHandleEvent, ToolHandleKind, ToolHandlePhase, ToolHandleValue, ToolModifiers,
    ToolPointerButton, ToolPointerEvent, ToolPointerPhase, ToolResponse,
};

/// Why a [`ToolDrawContext`] geometry, handle or projection call was rejected.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ToolDrawError {
    #[error("Tool drawing coordinates and colors must be finite")]
    NonFiniteValue,
    #[error("A tool {field} must not be zero")]
    ZeroVector { field: &'static str },
    #[error("Tool meshes must name a mesh asset")]
    NilMeshAsset,
    #[error("Tool screen shapes need a finite, non-negative pixel size")]
    InvalidScreenSize,
    #[error("duplicate tool handle id {id} in one draw")]
    DuplicateHandleId { id: u64 },
    #[error("{0}")]
    InvalidHandle(#[from] ShapeValidationError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolKeyEvent {
    pub key: Key,
    pub pressed: bool,
    pub modifiers: ToolModifiers,
}

/// What a tool draws in the world viewport for one frame, in world space,
/// with straight RGBA colours in 0..1. Overlay shapes draw over the frame;
/// the others and meshes are depth-tested against the 3D world.
pub struct ToolDrawContext {
    view_projection: glam::Mat4,
    size: [f32; 2],
    shapes: Vec<ToolShape>,
    handles: Vec<ToolHandle>,
    handle_ids: HashSet<u64>,
}

impl ToolDrawContext {
    /// Draw for the view `{viewProjection, size}`: the column-major world
    /// view-projection and the viewport's size in logical pixels.
    #[cfg(feature = "plugin")]
    pub(crate) fn new(view: &serde_json::Value) -> Result<Self, serde_json::Error> {
        let view: ToolView = serde_json::from_value(view.clone())?;
        Ok(Self {
            view_projection: glam::Mat4::from_cols_array(&view.view_projection),
            size: view.size,
            shapes: Vec::new(),
            handles: Vec::new(),
            handle_ids: HashSet::new(),
        })
    }

    /// Declare an interactive handle for this frame. Two handles with the same
    /// id in one draw fail with [`ToolDrawError::DuplicateHandleId`].
    pub fn handle(&mut self, handle: ToolHandle) -> Result<(), ToolDrawError> {
        handle.validate()?;
        if !self.handle_ids.insert(handle.id) {
            return Err(ToolDrawError::DuplicateHandleId { id: handle.id });
        }
        self.handles.push(handle);
        Ok(())
    }

    pub fn line(
        &mut self,
        from: [f32; 3],
        to: [f32; 3],
        color: [f32; 4],
        depth_mode: GizmoDepthMode,
    ) -> Result<(), ToolDrawError> {
        finite(from.iter().chain(&to).chain(&color))?;
        self.push(ToolShape::Line {
            from,
            to,
            color,
            depth_mode,
        })
    }

    pub fn triangle(
        &mut self,
        a: [f32; 3],
        b: [f32; 3],
        c: [f32; 3],
        color: [f32; 4],
        depth_mode: GizmoDepthMode,
    ) -> Result<(), ToolDrawError> {
        finite(a.iter().chain(&b).chain(&c).chain(&color))?;
        self.push(ToolShape::Triangle {
            a,
            b,
            c,
            color,
            depth_mode,
        })
    }

    /// The edges of the box `size` across around `center`.
    pub fn wire_box(
        &mut self,
        center: [f32; 3],
        size: [f32; 3],
        color: [f32; 4],
        depth_mode: GizmoDepthMode,
    ) -> Result<(), ToolDrawError> {
        finite(center.iter().chain(&size).chain(&color))?;
        self.push(ToolShape::WireBox {
            center,
            rotation: None,
            size,
            color,
            depth_mode,
        })
    }

    /// The edges of a `size` box around `center` turned by `rotation`, a
    /// quaternion as x, y, z, w.
    pub fn oriented_wire_box(
        &mut self,
        center: [f32; 3],
        rotation: [f32; 4],
        size: [f32; 3],
        color: [f32; 4],
        depth_mode: GizmoDepthMode,
    ) -> Result<(), ToolDrawError> {
        finite(center.iter().chain(&rotation).chain(&size).chain(&color))?;
        non_zero(&rotation, "rotation")?;
        self.push(ToolShape::WireBox {
            center,
            rotation: Some(rotation),
            size,
            color,
            depth_mode,
        })
    }

    /// Three circles of `radius` around `center`, optionally turned by
    /// `rotation`, a quaternion as x, y, z, w.
    pub fn wire_sphere(
        &mut self,
        center: [f32; 3],
        rotation: Option<[f32; 4]>,
        radius: f32,
        color: [f32; 4],
        depth_mode: GizmoDepthMode,
    ) -> Result<(), ToolDrawError> {
        finite(
            center
                .iter()
                .chain(rotation.iter().flatten())
                .chain(&[radius])
                .chain(&color),
        )?;
        if let Some(rotation) = &rotation {
            non_zero(rotation, "rotation")?;
        }
        self.push(ToolShape::WireSphere {
            center,
            rotation,
            radius,
            color,
            depth_mode,
        })
    }

    /// A circle of `radius` around `center` in the plane facing `normal`.
    pub fn wire_disc(
        &mut self,
        center: [f32; 3],
        normal: [f32; 3],
        radius: f32,
        color: [f32; 4],
        depth_mode: GizmoDepthMode,
    ) -> Result<(), ToolDrawError> {
        finite(center.iter().chain(&normal).chain(&[radius]).chain(&color))?;
        non_zero(&normal, "normal")?;
        self.push(ToolShape::WireDisc {
            center,
            normal,
            radius,
            color,
            depth_mode,
        })
    }

    /// The imported mesh `mesh`'s triangles placed by `world`, filled with
    /// `tint`.
    pub fn mesh(&mut self, mesh: acacia_core::AssetId, world: glam::Mat4, tint: [f32; 4]) -> Result<(), ToolDrawError> {
        if mesh == acacia_core::AssetId::NIL {
            return Err(ToolDrawError::NilMeshAsset);
        }
        let world = world.to_cols_array();
        finite(world.iter().chain(&tint))?;
        self.push(ToolShape::Mesh {
            mesh: mesh.to_string(),
            world,
            tint,
        })
    }

    /// A square `pixels` logical pixels across, centred on `at`, at any distance.
    pub fn screen_square(&mut self, at: [f32; 3], pixels: f32, color: [f32; 4]) -> Result<(), ToolDrawError> {
        screen_size(pixels)?;
        finite(at.iter().chain(&color))?;
        self.push(ToolShape::ScreenSquare { at, pixels, color })
    }

    /// A disc `pixels` logical pixels across, centred on `at`, at any distance.
    pub fn screen_disc(&mut self, at: [f32; 3], pixels: f32, color: [f32; 4]) -> Result<(), ToolDrawError> {
        screen_size(pixels)?;
        finite(at.iter().chain(&color))?;
        self.push(ToolShape::ScreenDisc { at, pixels, color })
    }

    /// The world length one logical pixel of the viewport covers at `at`; 0
    /// where the view does not show `at`.
    pub fn pixels_to_world(&self, at: [f32; 3]) -> Result<f32, ToolDrawError> {
        finite(at.iter())?;
        let at = glam::Vec3::from(at);
        let clip = self.view_projection * at.extend(1.0);
        if clip.w <= 0.0 || self.size[0] <= 0.0 {
            return Ok(0.0);
        }
        let ndc = clip.truncate() / clip.w;
        let beside = ndc + glam::Vec3::new(2.0 / self.size[0], 0.0, 0.0);
        let world = self.view_projection.inverse().project_point3(beside);
        let distance = world.distance(at);
        Ok(if distance.is_finite() { distance } else { 0.0 })
    }

    fn push(&mut self, shape: ToolShape) -> Result<(), ToolDrawError> {
        shape.depth_mode().map_or(Ok(()), GizmoDepthMode::validate)?;
        self.shapes.push(shape);
        Ok(())
    }

    #[cfg(feature = "plugin")]
    pub(crate) fn finish(self) -> serde_json::Value {
        serde_json::to_value(ToolDrawOutput {
            shapes: self.shapes,
            handles: self.handles,
        })
        .unwrap_or_else(|_| serde_json::json!({"shapes": [], "handles": []}))
    }
}

fn finite<'a>(mut values: impl Iterator<Item = &'a f32>) -> Result<(), ToolDrawError> {
    if values.any(|value| !value.is_finite()) {
        return Err(ToolDrawError::NonFiniteValue);
    }
    Ok(())
}

fn non_zero(values: &[f32], field: &'static str) -> Result<(), ToolDrawError> {
    if values.iter().any(|value| *value != 0.0) {
        return Ok(());
    }
    Err(ToolDrawError::ZeroVector { field })
}

fn screen_size(pixels: f32) -> Result<(), ToolDrawError> {
    if !pixels.is_finite() || pixels < 0.0 {
        return Err(ToolDrawError::InvalidScreenSize);
    }
    Ok(())
}

pub trait EditorTool {
    fn is_available(&self) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        Ok(true)
    }
    fn on_enable(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn on_activated(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn on_pointer(
        &mut self,
        _event: &ToolPointerEvent,
    ) -> Result<ToolResponse, Box<dyn std::error::Error + Send + Sync>> {
        Ok(ToolResponse::Ignored)
    }
    fn on_handle(&mut self, _event: &ToolHandleEvent) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn on_key(&mut self, _event: &ToolKeyEvent) -> Result<ToolResponse, Box<dyn std::error::Error + Send + Sync>> {
        Ok(ToolResponse::Ignored)
    }
    fn on_draw(&mut self, _draw: &mut ToolDrawContext) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn on_will_be_deactivated(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn on_disable(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
}

#[cfg(feature = "plugin")]
pub trait DeclaredEditorTool: EditorTool {
    const ID: &'static str;
}

#[cfg(feature = "plugin")]
pub struct EditorTools;

#[cfg(feature = "plugin")]
impl EditorTools {
    pub fn set_active(tool: &str) -> Result<(), crate::EditorContextError> {
        crate::EditorContext::current()?
            .invoke(
                acacia_editor_protocol::routes::api::EDITOR_WINDOW_TOOLS_SET_ACTIVE,
                serde_json::json!({"tool": tool}),
            )
            .map(|_| ())
    }

    pub fn set_active_type<T: DeclaredEditorTool>() -> Result<(), crate::EditorContextError> {
        Self::set_active(T::ID)
    }

    pub fn get_registered_tools()
    -> Result<Vec<acacia_script_host::editor::EditorToolDescriptor>, crate::EditorContextError> {
        let context = crate::EditorContext::current()?;
        context.check_active()?;
        let mut tools: Vec<_> = context
            .plugins()
            .declarations()
            .filter_map(|entry| match entry.kind {
                acacia_script_host::editor::EditorDeclarationKind::Tool(tool) => Some(tool),
                _ => None,
            })
            .collect();
        tools.sort_by_key(|tool| (tool.order, tool.display_name, tool.id));
        Ok(tools)
    }
}

#[cfg(feature = "plugin")]
#[doc(hidden)]
pub struct ToolFactory {
    pub id: &'static str,
    pub plugin: &'static str,
    pub type_name: &'static str,
    pub create: fn() -> Box<dyn EditorTool>,
}

#[cfg(feature = "plugin")]
#[acacia_script_host::export::linkme::distributed_slice]
#[linkme(crate = acacia_script_host::export::linkme)]
#[doc(hidden)]
pub static EDITOR_TOOL_FACTORIES: [ToolFactory] = [..];
