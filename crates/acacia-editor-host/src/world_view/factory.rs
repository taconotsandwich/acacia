use super::WorldViewError;
use super::unavailable::UnavailableWorldView;
use super::{WorldView, WorldViewConfiguration, WorldViews};

pub type WorldViewRendererCompiler =
    fn(&std::path::Path) -> Result<Option<Box<dyn WorldViewConfiguration>>, WorldViewError>;

pub struct WorldViewFactory {
    pub package: &'static str,
    pub headless: fn(u32, u32) -> Box<dyn WorldView>,
    pub offscreen: fn() -> Result<WorldViews, WorldViewError>,
    pub app: fn() -> acacia_app::App,
    pub compile_renderer: WorldViewRendererCompiler,
}

pub fn create_headless_world_view(width: u32, height: u32) -> Box<dyn WorldView> {
    acacia_editor_protocol::editor_registry()
        .entries::<WorldViewFactory>()
        .first()
        .map_or_else(
            || Box::new(UnavailableWorldView::new(width, height)) as Box<dyn WorldView>,
            |factory| (factory.headless)(width, height),
        )
}

pub fn create_offscreen_world_views() -> Result<WorldViews, WorldViewError> {
    let factory = acacia_editor_protocol::editor_registry()
        .entries::<WorldViewFactory>()
        .first()
        .ok_or(WorldViewError::Unavailable)?;
    (factory.offscreen)()
}

pub fn create_world_view_app() -> acacia_app::App {
    acacia_editor_protocol::editor_registry()
        .entries::<WorldViewFactory>()
        .first()
        .map_or_else(acacia_app::App::new, |factory| (factory.app)())
}

pub fn compile_world_view_renderer(
    project: &std::path::Path,
) -> Result<Option<Box<dyn WorldViewConfiguration>>, WorldViewError> {
    match acacia_editor_protocol::editor_registry()
        .entries::<WorldViewFactory>()
        .first()
    {
        Some(factory) => (factory.compile_renderer)(project),
        None => Ok(None),
    }
}
