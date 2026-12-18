use acacia::{
    editor::{
        EditorEvents,
        assets::{AssetPostprocessor, ImporterMetadata},
        authoring::EditorTools,
        build::BuildPipeline,
        inspection::FieldDrawer,
        persistence::SaveBrowser,
        settings::SettingsPage,
        viewports::EditorGizmos,
        windows::EditorWindows,
    },
    plugin::{EditorService, NativeImporterManifest, PluginExport},
};

fn _asset_postprocessor<T: AssetPostprocessor>() {}
fn _field_drawer<T: FieldDrawer>() {}
fn _settings_page<T: SettingsPage>() {}

fn main() {
    let _ = std::any::TypeId::of::<EditorEvents>();
    let _ = std::any::TypeId::of::<ImporterMetadata>();
    let _ = std::any::TypeId::of::<EditorTools>();
    let _ = std::any::TypeId::of::<BuildPipeline>();
    let _ = std::any::TypeId::of::<SaveBrowser>();
    let _ = std::any::TypeId::of::<EditorGizmos>();
    let _ = std::any::TypeId::of::<EditorWindows>();
    let _ = std::any::TypeId::of::<EditorService>();
    let _ = std::any::TypeId::of::<NativeImporterManifest>();
    let _ = std::any::TypeId::of::<PluginExport>();
}
