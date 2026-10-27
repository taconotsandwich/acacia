use serde::{Deserialize, Serialize};

pub use acacia_editor_protocol::viewport::ToolPointerButton;

mod key;
pub use key::Key;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ToolResponse {
    #[default]
    Ignored,
    Handled,
    Captured,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ToolPointerPhase {
    Down,
    Move,
    Drag,
    Up,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ToolModifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub meta: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolPointerEvent {
    pub phase: ToolPointerPhase,
    pub button: ToolPointerButton,
    pub modifiers: ToolModifiers,
    pub position: [f32; 2],
    pub ray_origin: [f32; 3],
    pub ray_direction: [f32; 3],
    pub view_projection: [f32; 16],
    pub view_size: [f32; 2],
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
    shapes: Vec<serde_json::Value>,
}

impl ToolDrawContext {
    /// Draw for the view `{viewProjection, size}`: the column-major world
    /// view-projection and the viewport's size in logical pixels.
    #[cfg(feature = "plugin")]
    pub(crate) fn new(view: &serde_json::Value) -> Result<Self, String> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct View {
            view_projection: [f32; 16],
            size: [f32; 2],
        }
        let view =
            View::deserialize(view).map_err(|error| format!("Invalid tool view: {error}"))?;
        Ok(Self {
            view_projection: glam::Mat4::from_cols_array(&view.view_projection),
            size: view.size,
            shapes: Vec::new(),
        })
    }

    pub fn line(
        &mut self,
        from: [f32; 3],
        to: [f32; 3],
        color: [f32; 4],
        overlay: bool,
    ) -> Result<(), String> {
        finite(from.iter().chain(&to).chain(&color))?;
        self.push(serde_json::json!({
            "kind": "line", "from": from, "to": to, "color": color, "overlay": overlay
        }))
    }

    pub fn triangle(
        &mut self,
        a: [f32; 3],
        b: [f32; 3],
        c: [f32; 3],
        color: [f32; 4],
        overlay: bool,
    ) -> Result<(), String> {
        finite(a.iter().chain(&b).chain(&c).chain(&color))?;
        self.push(serde_json::json!({
            "kind": "triangle", "a": a, "b": b, "c": c, "color": color, "overlay": overlay
        }))
    }

    /// The edges of the box `size` across around `center`.
    pub fn wire_box(
        &mut self,
        center: [f32; 3],
        size: [f32; 3],
        color: [f32; 4],
        overlay: bool,
    ) -> Result<(), String> {
        finite(center.iter().chain(&size).chain(&color))?;
        self.push(serde_json::json!({
            "kind": "wireBox", "center": center, "size": size, "color": color, "overlay": overlay
        }))
    }

    /// The imported mesh `mesh`'s triangles placed by `world`, filled with
    /// `tint`.
    pub fn mesh(
        &mut self,
        mesh: acacia_core::AssetId,
        world: glam::Mat4,
        tint: [f32; 4],
    ) -> Result<(), String> {
        if mesh == acacia_core::AssetId::NIL {
            return Err("Tool meshes must name a mesh asset".into());
        }
        let world = world.to_cols_array();
        finite(world.iter().chain(&tint))?;
        self.push(serde_json::json!({"kind": "mesh", "mesh": mesh, "world": world, "tint": tint}))
    }

    /// A square `pixels` logical pixels across, centred on `at`, at any distance.
    pub fn screen_square(
        &mut self,
        at: [f32; 3],
        pixels: f32,
        color: [f32; 4],
    ) -> Result<(), String> {
        screen_size(pixels)?;
        finite(at.iter().chain(&color))?;
        self.push(serde_json::json!({
            "kind": "screenSquare", "at": at, "pixels": pixels, "color": color
        }))
    }

    /// A disc `pixels` logical pixels across, centred on `at`, at any distance.
    pub fn screen_disc(
        &mut self,
        at: [f32; 3],
        pixels: f32,
        color: [f32; 4],
    ) -> Result<(), String> {
        screen_size(pixels)?;
        finite(at.iter().chain(&color))?;
        self.push(serde_json::json!({
            "kind": "screenDisc", "at": at, "pixels": pixels, "color": color
        }))
    }

    /// The world length one logical pixel of the viewport covers at `at`; 0
    /// where the view does not show `at`.
    pub fn pixels_to_world(&self, at: [f32; 3]) -> Result<f32, String> {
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

    fn push(&mut self, shape: serde_json::Value) -> Result<(), String> {
        self.shapes.push(shape);
        Ok(())
    }

    #[cfg(feature = "plugin")]
    pub(crate) fn finish(self) -> serde_json::Value {
        self.shapes.into()
    }
}

fn finite<'a>(mut values: impl Iterator<Item = &'a f32>) -> Result<(), String> {
    if values.any(|value| !value.is_finite()) {
        return Err("Tool drawing coordinates and colors must be finite".into());
    }
    Ok(())
}

fn screen_size(pixels: f32) -> Result<(), String> {
    if !pixels.is_finite() || pixels < 0.0 {
        return Err("Tool screen shapes need a finite, non-negative pixel size".into());
    }
    Ok(())
}

pub trait EditorTool {
    fn is_available(&self) -> Result<bool, String> {
        Ok(true)
    }
    fn on_enable(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn on_activated(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn on_pointer(&mut self, _event: &ToolPointerEvent) -> Result<ToolResponse, String> {
        Ok(ToolResponse::Ignored)
    }
    fn on_key(&mut self, _event: &ToolKeyEvent) -> Result<ToolResponse, String> {
        Ok(ToolResponse::Ignored)
    }
    fn on_draw(&mut self, _draw: &mut ToolDrawContext) -> Result<(), String> {
        Ok(())
    }
    fn on_will_be_deactivated(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn on_disable(&mut self) -> Result<(), String> {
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
    pub fn set_active(tool: &str) -> Result<(), String> {
        crate::EditorContext::current()?
            .invoke(
                "Acacia.Editor.Authoring.EditorTools.SetActive",
                serde_json::json!({"tool": tool}),
            )
            .map(|_| ())
    }

    pub fn set_active_type<T: DeclaredEditorTool>() -> Result<(), String> {
        Self::set_active(T::ID)
    }

    pub fn get_registered_tools() -> Result<Vec<acacia_script_rs::editor::EditorTool>, String> {
        let context = crate::EditorContext::current()?;
        context.check_active()?;
        let mut tools: Vec<_> = context
            .plugins()
            .declarations()
            .filter_map(|entry| match entry.kind {
                acacia_script_rs::editor::EditorDeclarationKind::Tool(tool) => Some(tool),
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
#[acacia_script_rs::editor::linkme::distributed_slice]
#[linkme(crate = acacia_script_rs::editor::linkme)]
#[doc(hidden)]
pub static EDITOR_TOOL_FACTORIES: [ToolFactory] = [..];
