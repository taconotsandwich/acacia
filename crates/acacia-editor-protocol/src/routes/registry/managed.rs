use crate::routes::RouteId;

macro_rules! managed_routes {
    ($($constant:ident => $api:literal;)*) => {
        pub mod api {
            $(pub const $constant: &str = $api;)*
        }

        pub static ROUTE_IDS: &[RouteId] = &[
            $(RouteId {
                constant: stringify!($constant),
                api: api::$constant,
            },)*
        ];
    };
}

managed_routes! {
    AUTHORING_EDITOR_CREATE_MENU_REGISTER => "Acacia.Editor.Authoring.EditorCreateMenu.Register";
    AUTHORING_EDITOR_CREATE_MENU_GET_NODE_ENTRIES => "Acacia.Editor.Authoring.EditorCreateMenu.GetNodeEntries";
    AUTHORING_EDITOR_TOOLS_REGISTER => "Acacia.Editor.Authoring.EditorTools.Register";
    AUTHORING_EDITOR_TOOLS_GET_REGISTERED_TOOLS => "Acacia.Editor.Authoring.EditorTools.GetRegisteredTools";
    AUTHORING_ASSET_ACTION_REGISTRY_REGISTER => "Acacia.Editor.Authoring.AssetActionRegistry.Register";
    AUTHORING_ASSET_ACTION_REGISTRY_EXECUTE => "Acacia.Editor.Authoring.AssetActionRegistry.Execute";
    AUTHORING_ASSET_ACTION_REGISTRY_GET_REGISTERED_ACTIONS => "Acacia.Editor.Authoring.AssetActionRegistry.GetRegisteredActions";
    AUTHORING_ASSET_PREVIEW_PROVIDER_REGISTRY_REGISTER => "Acacia.Editor.Authoring.AssetPreviewProviderRegistry.Register";
    AUTHORING_ASSET_PREVIEW_PROVIDER_REGISTRY_GET_REGISTERED_PROVIDERS => "Acacia.Editor.Authoring.AssetPreviewProviderRegistry.GetRegisteredProviders";
    BUILD_BUILD_PIPELINE_GET_PROFILES => "Acacia.Editor.Build.BuildPipeline.GetProfiles";
    BUILD_BUILD_PIPELINE_GET_ACTIVE_PROFILE => "Acacia.Editor.Build.BuildPipeline.GetActiveProfile";
    BUILD_BUILD_PIPELINE_SET_ACTIVE_PROFILE => "Acacia.Editor.Build.BuildPipeline.SetActiveProfile";
    BUILD_BUILD_PIPELINE_BUILD => "Acacia.Editor.Build.BuildPipeline.Build";
    BUILD_BUILD_PIPELINE_BUILD_AND_RUN => "Acacia.Editor.Build.BuildPipeline.BuildAndRun";
    BUILD_BUILD_PIPELINE_CLEAN => "Acacia.Editor.Build.BuildPipeline.Clean";
    BUILD_BUILD_PIPELINE_REGISTER_PROCESSOR => "Acacia.Editor.Build.BuildPipeline.RegisterProcessor";
    BUILD_BUILD_PIPELINE_GET_REGISTERED_PROCESSORS => "Acacia.Editor.Build.BuildPipeline.GetRegisteredProcessors";
    BUILD_BUILD_PIPELINE_RUN_PREPROCESS_PROCESSORS => "Acacia.Editor.Build.BuildPipeline.RunPreprocessProcessors";
    BUILD_BUILD_PIPELINE_RUN_POSTPROCESS_PROCESSORS => "Acacia.Editor.Build.BuildPipeline.RunPostprocessProcessors";
    EDITOR_EVENTS_SUBSCRIBE => "Acacia.Editor.EditorEvents.Subscribe";
    EDITOR_EVENTS_UNSUBSCRIBE => "Acacia.Editor.EditorEvents.Unsubscribe";
    DIAGNOSTICS_EDITOR_PROFILER_CONFIG => "Acacia.Editor.Diagnostics.EditorProfiler.Config";
    DIAGNOSTICS_EDITOR_PROFILER_GET_FRAME => "Acacia.Editor.Diagnostics.EditorProfiler.GetFrame";
    DIAGNOSTICS_EDITOR_PROFILER_GET_FRAMES => "Acacia.Editor.Diagnostics.EditorProfiler.GetFrames";
    DIAGNOSTICS_EDITOR_PROFILER_CLEAR => "Acacia.Editor.Diagnostics.EditorProfiler.Clear";
    DIAGNOSTICS_EDITOR_PROFILER_PAUSE => "Acacia.Editor.Diagnostics.EditorProfiler.Pause";
    DIAGNOSTICS_EDITOR_PROFILER_RESUME => "Acacia.Editor.Diagnostics.EditorProfiler.Resume";
    DIAGNOSTICS_EDITOR_PROFILER_EXPORT_CHROME_TRACE => "Acacia.Editor.Diagnostics.EditorProfiler.ExportChromeTrace";
    INSPECTION_INSPECTOR_EDITOR_REGISTRY_INVOKE => "Acacia.Editor.Inspection.InspectorEditorRegistry.Invoke";
    REFLECTION_EDITOR_REFLECTION_GET_INSPECTABLE_TYPES => "Acacia.Editor.Reflection.EditorReflection.GetInspectableTypes";
    REFLECTION_EDITOR_REFLECTION_GET_INSPECTABLE_MEMBERS => "Acacia.Editor.Reflection.EditorReflection.GetInspectableMembers";
    REFLECTION_EDITOR_REFLECTION_BUILD_COMPONENT_SCHEMA => "Acacia.Editor.Reflection.EditorReflection.BuildComponentSchema";
    REFLECTION_EDITOR_REFLECTION_GET_COMPONENT_TYPE_REF => "Acacia.Editor.Reflection.EditorReflection.GetComponentTypeRef";
    REFLECTION_EDITOR_REFLECTION_REGISTER_SCHEMA_PROVIDER => "Acacia.Editor.Reflection.EditorReflection.RegisterSchemaProvider";
    REFLECTION_EDITOR_REFLECTION_UNREGISTER_SCHEMA_PROVIDER => "Acacia.Editor.Reflection.EditorReflection.UnregisterSchemaProvider";
    UNDO_EDITOR_UNDO_BEGIN_OPERATION_SCOPE => "Acacia.Editor.Undo.EditorUndo.BeginOperationScope";
    UNDO_EDITOR_UNDO_END_OPERATION_SCOPE => "Acacia.Editor.Undo.EditorUndo.EndOperationScope";
    UNDO_EDITOR_UNDO_EXECUTE => "Acacia.Editor.Undo.EditorUndo.Execute";
    UNDO_EDITOR_UNDO_RECORD => "Acacia.Editor.Undo.EditorUndo.Record";
    UNDO_EDITOR_UNDO_CLEAR => "Acacia.Editor.Undo.EditorUndo.Clear";
    WORLD_WORLD_NODES_GET_VIEWPORT_STATE => "Acacia.Editor.World.WorldNodes.GetViewportState";
    WORLD_WORLD_NODES_SET_VIEWPORT_STATE => "Acacia.Editor.World.WorldNodes.SetViewportState";
    WINDOWS_EDITOR_WINDOW_REPAINT => "Acacia.Editor.Windows.EditorWindow.Repaint";
    WINDOWS_EDITOR_WINDOW_CLOSE => "Acacia.Editor.Windows.EditorWindow.Close";
    WINDOWS_EDITOR_WINDOW_SAVE_CHANGES => "Acacia.Editor.Windows.EditorWindow.SaveChanges";
    WINDOWS_EDITOR_WINDOW_DISCARD_CHANGES => "Acacia.Editor.Windows.EditorWindow.DiscardChanges";
    WINDOWS_EDITOR_WINDOW_REGISTRY_REGISTER => "Acacia.Editor.Windows.EditorWindowRegistry.Register";
    WINDOWS_EDITOR_WINDOW_REGISTRY_GET_REGISTERED_WINDOWS => "Acacia.Editor.Windows.EditorWindowRegistry.GetRegisteredWindows";
    WINDOWS_EDITOR_WINDOW_REGISTRY_OPEN => "Acacia.Editor.Windows.EditorWindowRegistry.Open";
    WINDOWS_EDITOR_WINDOW_REGISTRY_CLOSE => "Acacia.Editor.Windows.EditorWindowRegistry.Close";
    WINDOWS_EDITOR_WINDOW_REGISTRY_GET_OPEN_WINDOWS => "Acacia.Editor.Windows.EditorWindowRegistry.GetOpenWindows";
    WINDOWS_EDITOR_COMMANDS_REGISTER => "Acacia.Editor.Windows.EditorCommands.Register";
    WINDOWS_EDITOR_COMMANDS_EXECUTE => "Acacia.Editor.Windows.EditorCommands.Execute";
    WINDOWS_EDITOR_COMMANDS_GET_REGISTERED_COMMANDS => "Acacia.Editor.Windows.EditorCommands.GetRegisteredCommands";
    WINDOWS_EDITOR_COMMANDS_SEARCH => "Acacia.Editor.Windows.EditorCommands.Search";
    WINDOWS_EDITOR_COMMANDS_REGISTER_MENU_ITEM => "Acacia.Editor.Windows.EditorCommands.RegisterMenuItem";
    WINDOWS_EDITOR_COMMANDS_REGISTER_SHORTCUT => "Acacia.Editor.Windows.EditorCommands.RegisterShortcut";
    WINDOWS_EDITOR_COMMANDS_GET_REGISTERED_MENU_ITEMS => "Acacia.Editor.Windows.EditorCommands.GetRegisteredMenuItems";
    WINDOWS_EDITOR_COMMANDS_GET_REGISTERED_SHORTCUTS => "Acacia.Editor.Windows.EditorCommands.GetRegisteredShortcuts";
    WINDOWS_DOCKING_GET_LAYOUTS => "Acacia.Editor.Windows.Docking.GetLayouts";
    WINDOWS_DOCKING_SAVE_LAYOUT => "Acacia.Editor.Windows.Docking.SaveLayout";
    WINDOWS_DOCKING_LOAD_LAYOUT => "Acacia.Editor.Windows.Docking.LoadLayout";
    WINDOWS_DOCKING_RESET_LAYOUT => "Acacia.Editor.Windows.Docking.ResetLayout";
    WINDOWS_DOCKING_MOVE_WINDOW => "Acacia.Editor.Windows.Docking.MoveWindow";
    VIEWPORTS_EDITOR_OVERLAY_REGISTRY_REGISTER => "Acacia.Editor.Viewports.EditorOverlayRegistry.Register";
    VIEWPORTS_EDITOR_OVERLAY_REGISTRY_GET_REGISTERED_OVERLAYS => "Acacia.Editor.Viewports.EditorOverlayRegistry.GetRegisteredOverlays";
    VIEWPORTS_EDITOR_GIZMOS_REGISTER => "Acacia.Editor.Viewports.EditorGizmos.Register";
    VIEWPORTS_EDITOR_GIZMOS_INVOKE_WORLD_GUI => "Acacia.Editor.Viewports.EditorGizmos.InvokeWorldGUI";
    VIEWPORTS_EDITOR_GIZMOS_INVOKE_DRAW_GIZMOS => "Acacia.Editor.Viewports.EditorGizmos.InvokeDrawGizmos";
    VIEWPORTS_EDITOR_GIZMOS_DRAW_LINE => "Acacia.Editor.Viewports.EditorGizmos.DrawLine";
    VIEWPORTS_EDITOR_GIZMOS_DRAW_WIRE_CUBE => "Acacia.Editor.Viewports.EditorGizmos.DrawWireCube";
    VIEWPORTS_EDITOR_GIZMOS_DRAW_WIRE_SPHERE => "Acacia.Editor.Viewports.EditorGizmos.DrawWireSphere";
    VIEWPORTS_VIEWPORT_MODE => "Acacia.Editor.Viewports.Viewport.Mode";
    VIEWPORTS_VIEWPORT_CAMERA => "Acacia.Editor.Viewports.Viewport.Camera";
    VIEWPORTS_VIEWPORT_ACTIVE_TOOL => "Acacia.Editor.Viewports.Viewport.ActiveTool";
    VIEWPORTS_VIEWPORT_TRANSFORM_SPACE => "Acacia.Editor.Viewports.Viewport.TransformSpace";
    VIEWPORTS_VIEWPORT_SNAP_SETTINGS => "Acacia.Editor.Viewports.Viewport.SnapSettings";
    VIEWPORTS_VIEWPORT_OPTIONS => "Acacia.Editor.Viewports.Viewport.Options";
    VIEWPORTS_VIEWPORT_FRAME_SELECTION => "Acacia.Editor.Viewports.Viewport.FrameSelection";
    VIEWPORTS_VIEWPORT_FOCUS => "Acacia.Editor.Viewports.Viewport.Focus";
    VIEWPORTS_VIEWPORT_PICK => "Acacia.Editor.Viewports.Viewport.Pick";
    VIEWPORTS_VIEWPORT_BEGIN_GIZMO_DRAG => "Acacia.Editor.Viewports.Viewport.BeginGizmoDrag";
    VIEWPORTS_VIEWPORT_UPDATE_GIZMO_DRAG => "Acacia.Editor.Viewports.Viewport.UpdateGizmoDrag";
    VIEWPORTS_VIEWPORT_END_GIZMO_DRAG => "Acacia.Editor.Viewports.Viewport.EndGizmoDrag";
    VIEWPORTS_VIEWPORT_CANCEL_GIZMO_DRAG => "Acacia.Editor.Viewports.Viewport.CancelGizmoDrag";
    VIEWPORTS_VIEWPORT_CAPTURE => "Acacia.Editor.Viewports.Viewport.Capture";
    VIEWPORTS_VIEWPORTS_GET => "Acacia.Editor.Viewports.Viewports.Get";
    VIEWPORTS_VIEWPORTS_GET_OPEN_VIEWPORTS => "Acacia.Editor.Viewports.Viewports.GetOpenViewports";
    VIEWPORTS_VIEWPORTS_OPEN => "Acacia.Editor.Viewports.Viewports.Open";
    VIEWPORTS_VIEWPORTS_CLOSE => "Acacia.Editor.Viewports.Viewports.Close";
    VIEWPORTS_VIEWPORTS_SET_VIEWPORT_RECT => "Acacia.Editor.Viewports.Viewports.SetViewportRect";
}
