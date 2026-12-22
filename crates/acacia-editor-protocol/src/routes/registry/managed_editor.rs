//! Routes C# editor code serves: the windows, commands, tools, overlays and
//! asset extensions the loaded C# assemblies registered.

use crate::routes::{RefreshTarget, RouteBinding, RouteRequirement};

crate::route_group! {
    pub enum ManagedEditorRoute;
    pub static ROUTES;
    EDITOR_WINDOW_CREATE_MENU_GET_NODE_ENTRIES => CreateMenuGetNodeEntries {
        api: "Acacia.Editor.Window.CreateMenu.GetNodeEntries",
        kind: Query,
        scope: Window,
        binding: RouteBinding::Managed(ManagedEditorRoute::CreateMenuGetNodeEntries),
        description: "List the node creation entries C# editor code registered.",
        arguments: [],
        result: "list<object { id: string, menuPath: string, displayName: string, dimension: string (general | 2d | \
         3d), components: list<object { stableId: string, displayName: string }>, iconId: string, order: i32, \
         placement: string (none | transform2d | transform3d), commandId?: string }>",
        requirements: [RouteRequirement::VisibleEditor],
        refresh: [],
        notes: [],
    }
    EDITOR_WINDOW_TOOLS_GET_REGISTERED_TOOLS => ToolsGetRegisteredTools {
        api: "Acacia.Editor.Window.Tools.GetRegisteredTools",
        kind: Query,
        scope: Window,
        binding: RouteBinding::Managed(ManagedEditorRoute::ToolsGetRegisteredTools),
        description: "List the viewport tools C# editor code declares.",
        arguments: [],
        result: "list<object { id: string, displayName: string, dimensions: list<string>, icon: string, order: i32, \
         componentTarget?: string, engine?: bool }>",
        requirements: [RouteRequirement::VisibleEditor],
        refresh: [],
        notes: ["The editor's built-in tools are not declared, so they are not listed."],
    }
    EDITOR_WINDOW_ASSET_ACTION_REGISTRY_EXECUTE => AssetActionRegistryExecute {
        api: "Acacia.Editor.Window.AssetActionRegistry.Execute",
        kind: Command,
        scope: Window,
        binding: RouteBinding::Managed(ManagedEditorRoute::AssetActionRegistryExecute),
        description: "Run a registered asset action on one asset.",
        arguments: [
            (
                "context",
                "object { actionId: string, asset: string, path: string, arguments?: object }",
                true,
                "The action's id, the asset's id and project path, and the string arguments the action reads."
            ),
        ],
        result: "command result",
        requirements: [RouteRequirement::VisibleEditor],
        refresh: [],
        notes: ["The action is C# code: it answers once the action returned, and an exception it throws is the error."],
    }
    EDITOR_WINDOW_ASSET_ACTION_REGISTRY_GET_REGISTERED_ACTIONS => AssetActionRegistryGetRegisteredActions {
        api: "Acacia.Editor.Window.AssetActionRegistry.GetRegisteredActions",
        kind: Query,
        scope: Window,
        binding: RouteBinding::Managed(ManagedEditorRoute::AssetActionRegistryGetRegisteredActions),
        description: "List the asset actions C# editor code registered.",
        arguments: [],
        result: "list<object { id: string, menuPath: string, displayName: string, extensions: list<string>, iconId: \
         string, order: i32, commandId?: string }>",
        requirements: [RouteRequirement::VisibleEditor],
        refresh: [],
        notes: [],
    }
    EDITOR_WINDOW_ASSET_PREVIEW_PROVIDER_REGISTRY_GET_REGISTERED_PROVIDERS =>
        AssetPreviewProviderRegistryGetRegisteredProviders {
        api: "Acacia.Editor.Window.AssetPreviewProviderRegistry.GetRegisteredProviders",
        kind: Query,
        scope: Window,
        binding: RouteBinding::Managed(ManagedEditorRoute::AssetPreviewProviderRegistryGetRegisteredProviders),
        description: "List the asset preview providers C# editor code registered.",
        arguments: [],
        result: "list<object { id: string, displayName: string, extensions: list<string>, dataTypes: list<string>, \
         order: i32 }>",
        requirements: [RouteRequirement::VisibleEditor],
        refresh: [],
        notes: [],
    }
    EDITOR_WINDOW_WINDOWS_REPAINT => WindowsRepaint {
        api: "Acacia.Editor.Window.Windows.Repaint",
        kind: Command,
        scope: Window,
        binding: RouteBinding::Managed(ManagedEditorRoute::WindowsRepaint),
        description: "Ask one open C# editor window to draw again.",
        arguments: [
            ("window", "string", true, "Id of the open window, as WindowRegistry.GetOpenWindows lists it."),
        ],
        result: "command result",
        requirements: [RouteRequirement::VisibleEditor],
        refresh: [],
        notes: [],
    }
    EDITOR_WINDOW_WINDOWS_CLOSE => WindowsClose {
        api: "Acacia.Editor.Window.Windows.Close",
        kind: Command,
        scope: Window,
        binding: RouteBinding::Managed(ManagedEditorRoute::WindowsClose),
        description: "Close one open C# editor window.",
        arguments: [
            ("window", "string", true, "Id of the open window, as WindowRegistry.GetOpenWindows lists it."),
        ],
        result: "command result",
        requirements: [RouteRequirement::VisibleEditor],
        refresh: [RefreshTarget::Dock],
        notes: ["A window with unsaved changes stays open and asks the person at the editor what to do with them."],
    }
    EDITOR_WINDOW_WINDOW_REGISTRY_GET_REGISTERED_WINDOWS => WindowRegistryGetRegisteredWindows {
        api: "Acacia.Editor.Window.WindowRegistry.GetRegisteredWindows",
        kind: Query,
        scope: Window,
        binding: RouteBinding::Managed(ManagedEditorRoute::WindowRegistryGetRegisteredWindows),
        description: "List the editor windows C# editor code registered.",
        arguments: [],
        result: "list<object { id: string, title: string, category: string, defaultDockArea: string, instances: \
         string, opens: list<object { dataType: string, extension: string, order: i32 }> }>",
        requirements: [RouteRequirement::VisibleEditor],
        refresh: [],
        notes: [],
    }
    EDITOR_WINDOW_WINDOWS_OPEN => WindowsOpen {
        api: "Acacia.Editor.Window.Windows.Open",
        kind: CommandValue,
        scope: Window,
        binding: RouteBinding::Managed(ManagedEditorRoute::WindowsOpen),
        description: "Open the window of a C# type, or answer the one already open.",
        arguments: [
            ("windowType", "string", true, "Full name of the C# window type, namespace included."),
        ],
        result: "string | null",
        requirements: [RouteRequirement::VisibleEditor],
        refresh: [RefreshTarget::Dock],
        notes: [
            "Answers the id of the open window, or null when the window closed itself while it opened. The type \
             must have exactly one registration.",
        ],
    }
    EDITOR_WINDOW_WINDOWS_OPEN_NEW => WindowsOpenNew {
        api: "Acacia.Editor.Window.Windows.OpenNew",
        kind: CommandValue,
        scope: Window,
        binding: RouteBinding::Managed(ManagedEditorRoute::WindowsOpenNew),
        description: "Open another window of a C# type.",
        arguments: [
            ("windowType", "string", true, "Full name of the C# window type, namespace included."),
        ],
        result: "string | null",
        requirements: [RouteRequirement::VisibleEditor],
        refresh: [RefreshTarget::Dock],
        notes: [
            "Answers the id of the new window, or null when the window closed itself while it opened. A window \
             registered as single refuses a second instance.",
        ],
    }
    EDITOR_WINDOW_WINDOWS_TRY_FIND => WindowsTryFind {
        api: "Acacia.Editor.Window.Windows.TryFind",
        kind: Query,
        scope: Window,
        binding: RouteBinding::Managed(ManagedEditorRoute::WindowsTryFind),
        description: "Find the first opened window of a C# type.",
        arguments: [
            ("windowType", "string", true, "Full name of the C# window type, namespace included."),
        ],
        result: "string | null",
        requirements: [RouteRequirement::VisibleEditor],
        refresh: [],
        notes: ["Answers the window's id, or null when no window of the type is open."],
    }
    EDITOR_WINDOW_WINDOW_REGISTRY_CLOSE => WindowRegistryClose {
        api: "Acacia.Editor.Window.WindowRegistry.Close",
        kind: Command,
        scope: Window,
        binding: RouteBinding::Managed(ManagedEditorRoute::WindowRegistryClose),
        description: "Close the C# editor window with an id, if it is open.",
        arguments: [
            ("id", "string", true, "Window id, as WindowRegistry.GetOpenWindows lists it."),
        ],
        result: "command result",
        requirements: [RouteRequirement::VisibleEditor],
        refresh: [RefreshTarget::Dock],
        notes: ["A window with unsaved changes stays open and asks the person at the editor what to do with them."],
    }
    EDITOR_WINDOW_WINDOW_REGISTRY_GET_OPEN_WINDOWS => WindowRegistryGetOpenWindows {
        api: "Acacia.Editor.Window.WindowRegistry.GetOpenWindows",
        kind: Query,
        scope: Window,
        binding: RouteBinding::Managed(ManagedEditorRoute::WindowRegistryGetOpenWindows),
        description: "List the ids of the open C# editor windows.",
        arguments: [],
        result: "list<string>",
        requirements: [RouteRequirement::VisibleEditor],
        refresh: [],
        notes: [],
    }
    EDITOR_WINDOW_COMMANDS_EXECUTE => CommandsExecute {
        api: "Acacia.Editor.Window.Commands.Execute",
        kind: Command,
        scope: Window,
        binding: RouteBinding::Managed(ManagedEditorRoute::CommandsExecute),
        description: "Run a command C# editor code registered.",
        arguments: [
            ("commandId", "string", false, "Id of the command to run without arguments. Give this or context."),
            (
                "context",
                "object { commandId: string, arguments?: object }",
                false,
                "The command's id and the string arguments it reads. Give this or commandId."
            ),
        ],
        result: "command result",
        requirements: [RouteRequirement::VisibleEditor],
        refresh: [],
        notes: [
            "The command is C# code: it answers once the command returned, and an exception it throws is the error.",
        ],
    }
    EDITOR_WINDOW_COMMANDS_GET_REGISTERED_COMMANDS => CommandsGetRegisteredCommands {
        api: "Acacia.Editor.Window.Commands.GetRegisteredCommands",
        kind: Query,
        scope: Window,
        binding: RouteBinding::Managed(ManagedEditorRoute::CommandsGetRegisteredCommands),
        description: "List the commands C# editor code registered.",
        arguments: [],
        result: "list<object { id: string, displayName: string, category: string, description: string }>",
        requirements: [RouteRequirement::VisibleEditor],
        refresh: [],
        notes: [],
    }
    EDITOR_WINDOW_COMMANDS_SEARCH => CommandsSearch {
        api: "Acacia.Editor.Window.Commands.Search",
        kind: Query,
        scope: Window,
        binding: RouteBinding::Managed(ManagedEditorRoute::CommandsSearch),
        description: "List the registered commands whose id, name, category or description holds a text.",
        arguments: [
            ("query", "string", true, "Text to look for, in any letter case. Empty lists every command."),
        ],
        result: "list<object { id: string, displayName: string, category: string, description: string }>",
        requirements: [RouteRequirement::VisibleEditor],
        refresh: [],
        notes: [],
    }
    EDITOR_WINDOW_COMMANDS_GET_REGISTERED_MENU_ITEMS => CommandsGetRegisteredMenuItems {
        api: "Acacia.Editor.Window.Commands.GetRegisteredMenuItems",
        kind: Query,
        scope: Window,
        binding: RouteBinding::Managed(ManagedEditorRoute::CommandsGetRegisteredMenuItems),
        description: "List the menu items C# editor code registered.",
        arguments: [],
        result: "list<object { path: string, commandId: string, order: i32 }>",
        requirements: [RouteRequirement::VisibleEditor],
        refresh: [],
        notes: [],
    }
    EDITOR_WINDOW_COMMANDS_GET_REGISTERED_SHORTCUTS => CommandsGetRegisteredShortcuts {
        api: "Acacia.Editor.Window.Commands.GetRegisteredShortcuts",
        kind: Query,
        scope: Window,
        binding: RouteBinding::Managed(ManagedEditorRoute::CommandsGetRegisteredShortcuts),
        description: "List the shortcuts C# editor code registered.",
        arguments: [],
        result: "list<object { commandId: string, shortcut: string, context?: string }>",
        requirements: [RouteRequirement::VisibleEditor],
        refresh: [],
        notes: ["A shortcut with a context is bound inside the window with that id only."],
    }
    EDITOR_WINDOW_OVERLAY_REGISTRY_GET_REGISTERED_OVERLAYS => OverlayRegistryGetRegisteredOverlays {
        api: "Acacia.Editor.Window.OverlayRegistry.GetRegisteredOverlays",
        kind: Query,
        scope: Window,
        binding: RouteBinding::Managed(ManagedEditorRoute::OverlayRegistryGetRegisteredOverlays),
        description: "List the viewport overlays C# editor code registered.",
        arguments: [],
        result: "list<object { id: string, title: string, defaultDisplay: bool }>",
        requirements: [RouteRequirement::VisibleEditor],
        refresh: [],
        notes: [],
    }
}
