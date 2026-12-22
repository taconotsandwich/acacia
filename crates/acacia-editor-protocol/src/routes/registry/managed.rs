//! Operations only C# editor code serves, so they carry no route spec.

route_ids! {
    EDITOR_WINDOW_CREATE_MENU_REGISTER => "Acacia.Editor.Window.CreateMenu.Register";
    EDITOR_WINDOW_CREATE_MENU_GET_NODE_ENTRIES => "Acacia.Editor.Window.CreateMenu.GetNodeEntries";
    EDITOR_WINDOW_TOOLS_REGISTER => "Acacia.Editor.Window.Tools.Register";
    EDITOR_WINDOW_TOOLS_GET_REGISTERED_TOOLS => "Acacia.Editor.Window.Tools.GetRegisteredTools";
    EDITOR_WINDOW_ASSET_ACTION_REGISTRY_REGISTER => "Acacia.Editor.Window.AssetActionRegistry.Register";
    EDITOR_WINDOW_ASSET_ACTION_REGISTRY_EXECUTE => "Acacia.Editor.Window.AssetActionRegistry.Execute";
    EDITOR_WINDOW_ASSET_ACTION_REGISTRY_GET_REGISTERED_ACTIONS => "Acacia.Editor.Window.AssetActionRegistry.GetRegisteredActions";
    EDITOR_WINDOW_ASSET_PREVIEW_PROVIDER_REGISTRY_REGISTER => "Acacia.Editor.Window.AssetPreviewProviderRegistry.Register";
    EDITOR_WINDOW_ASSET_PREVIEW_PROVIDER_REGISTRY_GET_REGISTERED_PROVIDERS => "Acacia.Editor.Window.AssetPreviewProviderRegistry.GetRegisteredProviders";
    EDITOR_WINDOW_EVENTS_SUBSCRIBE => "Acacia.Editor.Window.Events.Subscribe";
    EDITOR_WINDOW_EVENTS_UNSUBSCRIBE => "Acacia.Editor.Window.Events.Unsubscribe";
    EDITOR_WINDOW_WINDOWS_REPAINT => "Acacia.Editor.Window.Windows.Repaint";
    EDITOR_WINDOW_WINDOWS_CLOSE => "Acacia.Editor.Window.Windows.Close";
    EDITOR_WINDOW_WINDOW_REGISTRY_REGISTER => "Acacia.Editor.Window.WindowRegistry.Register";
    EDITOR_WINDOW_WINDOW_REGISTRY_GET_REGISTERED_WINDOWS => "Acacia.Editor.Window.WindowRegistry.GetRegisteredWindows";
    EDITOR_WINDOW_WINDOWS_OPEN => "Acacia.Editor.Window.Windows.Open";
    EDITOR_WINDOW_WINDOWS_OPEN_NEW => "Acacia.Editor.Window.Windows.OpenNew";
    EDITOR_WINDOW_WINDOWS_TRY_FIND => "Acacia.Editor.Window.Windows.TryFind";
    EDITOR_WINDOW_WINDOW_REGISTRY_CLOSE => "Acacia.Editor.Window.WindowRegistry.Close";
    EDITOR_WINDOW_WINDOW_REGISTRY_GET_OPEN_WINDOWS => "Acacia.Editor.Window.WindowRegistry.GetOpenWindows";
    EDITOR_WINDOW_COMMANDS_REGISTER => "Acacia.Editor.Window.Commands.Register";
    EDITOR_WINDOW_COMMANDS_EXECUTE => "Acacia.Editor.Window.Commands.Execute";
    EDITOR_WINDOW_COMMANDS_GET_REGISTERED_COMMANDS => "Acacia.Editor.Window.Commands.GetRegisteredCommands";
    EDITOR_WINDOW_COMMANDS_SEARCH => "Acacia.Editor.Window.Commands.Search";
    EDITOR_WINDOW_COMMANDS_REGISTER_MENU_ITEM => "Acacia.Editor.Window.Commands.RegisterMenuItem";
    EDITOR_WINDOW_COMMANDS_REGISTER_SHORTCUT => "Acacia.Editor.Window.Commands.RegisterShortcut";
    EDITOR_WINDOW_COMMANDS_GET_REGISTERED_MENU_ITEMS => "Acacia.Editor.Window.Commands.GetRegisteredMenuItems";
    EDITOR_WINDOW_COMMANDS_GET_REGISTERED_SHORTCUTS => "Acacia.Editor.Window.Commands.GetRegisteredShortcuts";
    EDITOR_WINDOW_OVERLAY_REGISTRY_REGISTER => "Acacia.Editor.Window.OverlayRegistry.Register";
    EDITOR_WINDOW_OVERLAY_REGISTRY_GET_REGISTERED_OVERLAYS => "Acacia.Editor.Window.OverlayRegistry.GetRegisteredOverlays";
}
