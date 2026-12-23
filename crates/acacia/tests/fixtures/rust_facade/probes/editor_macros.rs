use acacia::editor::{
    assets::{AssetPostprocessor, AssetPreviewAnswer, AssetPreviewRequest},
    authoring::{AssetPreviewProvider, EditorTool},
    build::BuildProcessor,
    inspection::{ComponentEditor, FieldDrawer},
    settings::SettingsPage,
    viewports::EditorOverlay,
    windows::EditorWindow,
};
use acacia::script::editor::{
    asset_postprocessor, asset_preview_provider, build_processor, component_editor, custom_field_drawer, editor_tool,
    editor_window, field_drawer, menu_item, overlay, settings_page,
};
use acacia::script::inspector_attribute;

#[derive(Default)]
struct ProbeWindow;
#[editor_window(id = "probe.window", title = "Probe")]
impl EditorWindow for ProbeWindow {}

#[derive(Default)]
struct ProbeOverlay;
#[overlay(id = "probe.overlay", title = "Probe")]
impl EditorOverlay for ProbeOverlay {}

#[derive(Default)]
struct ProbePage;
#[settings_page("Project/Probe")]
impl SettingsPage for ProbePage {}

#[derive(Default)]
struct ProbeInspector;
#[component_editor("probe.component")]
impl ComponentEditor for ProbeInspector {}

#[derive(Default)]
struct ProbeNamedDrawer;
#[custom_field_drawer("script://Rust/probe::Range")]
impl FieldDrawer for ProbeNamedDrawer {}

#[inspector_attribute]
struct ProbeRange;

#[derive(Default)]
struct ProbeTypedDrawer;
#[field_drawer(ProbeRange)]
impl FieldDrawer for ProbeTypedDrawer {}

#[derive(Default)]
struct ProbeTool;
#[editor_tool("probe.tool", name = "Probe", icon = "assets/probe.png")]
impl EditorTool for ProbeTool {}

#[derive(Default)]
struct ProbePreview;
#[asset_preview_provider("probe.preview", extensions = [".probe"])]
impl AssetPreviewProvider for ProbePreview {
    fn open(
        &mut self,
        request: &AssetPreviewRequest,
    ) -> Result<AssetPreviewAnswer, Box<dyn std::error::Error + Send + Sync>> {
        Ok(AssetPreviewAnswer::pending(request.request))
    }
    fn poll(&mut self, request: u64) -> Result<AssetPreviewAnswer, Box<dyn std::error::Error + Send + Sync>> {
        Ok(AssetPreviewAnswer::pending(request))
    }
    fn release(&mut self, _request: u64) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
}

#[derive(Default)]
struct ProbeBuild;
#[build_processor]
impl BuildProcessor for ProbeBuild {}

#[derive(Default)]
struct ProbeAssets;
#[asset_postprocessor]
impl AssetPostprocessor for ProbeAssets {}

#[menu_item("Tools/Probe")]
fn probe_menu() {}

fn main() {}
