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
    EDITOR_EVENTS_SUBSCRIBE => "Acacia.Editor.EditorEvents.Subscribe";
    EDITOR_EVENTS_UNSUBSCRIBE => "Acacia.Editor.EditorEvents.Unsubscribe";
    WINDOWS_EDITOR_WINDOW_REPAINT => "Acacia.Editor.Windows.EditorWindow.Repaint";
    WINDOWS_EDITOR_WINDOW_CLOSE => "Acacia.Editor.Windows.EditorWindow.Close";
    WINDOWS_EDITOR_WINDOW_REGISTRY_REGISTER => "Acacia.Editor.Windows.EditorWindowRegistry.Register";
    WINDOWS_EDITOR_WINDOW_REGISTRY_GET_REGISTERED_WINDOWS => "Acacia.Editor.Windows.EditorWindowRegistry.GetRegisteredWindows";
    WINDOWS_EDITOR_WINDOWS_OPEN => "Acacia.Editor.Windows.EditorWindows.Open";
    WINDOWS_EDITOR_WINDOWS_OPEN_NEW => "Acacia.Editor.Windows.EditorWindows.OpenNew";
    WINDOWS_EDITOR_WINDOWS_TRY_FIND => "Acacia.Editor.Windows.EditorWindows.TryFind";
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
    VIEWPORTS_EDITOR_OVERLAY_REGISTRY_REGISTER => "Acacia.Editor.Viewports.EditorOverlayRegistry.Register";
    VIEWPORTS_EDITOR_OVERLAY_REGISTRY_GET_REGISTERED_OVERLAYS => "Acacia.Editor.Viewports.EditorOverlayRegistry.GetRegisteredOverlays";
}
