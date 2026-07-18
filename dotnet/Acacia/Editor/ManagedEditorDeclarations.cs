using Acacia.Editor.Authoring;
using Acacia.Editor.Assets;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor;

internal sealed partial class ManagedEditorDeclarationHost
{
    private const string CommandRegisterApi = "Acacia.Editor.Windows.EditorCommands.Register";
    private const string CommandExecuteStringApi = "Acacia.Editor.Windows.EditorCommands.Execute";
    private const string CommandsApi = "Acacia.Editor.Windows.EditorCommands.GetRegisteredCommands";
    private const string CommandSearchApi = "Acacia.Editor.Windows.EditorCommands.Search";
    private const string MenuRegisterApi = "Acacia.Editor.Windows.EditorCommands.RegisterMenuItem";
    private const string MenusApi = "Acacia.Editor.Windows.EditorCommands.GetRegisteredMenuItems";
    private const string ShortcutRegisterApi = "Acacia.Editor.Windows.EditorCommands.RegisterShortcut";
    private const string ShortcutsApi = "Acacia.Editor.Windows.EditorCommands.GetRegisteredShortcuts";
    private const string CreateRegisterApi = "Acacia.Editor.Authoring.EditorCreateMenu.Register";
    private const string CreateEntriesApi = "Acacia.Editor.Authoring.EditorCreateMenu.GetNodeEntries";
    private const string ToolRegisterApi = "Acacia.Editor.Authoring.EditorTools.Register";
    private const string ToolsApi = "Acacia.Editor.Authoring.EditorTools.GetRegisteredTools";
    private const string AssetActionRegisterApi = "Acacia.Editor.Authoring.AssetActionRegistry.Register";
    private const string AssetActionExecuteApi = "Acacia.Editor.Authoring.AssetActionRegistry.Execute";
    private const string AssetActionsApi = "Acacia.Editor.Authoring.AssetActionRegistry.GetRegisteredActions";
    private const string PreviewProviderRegisterApi = "Acacia.Editor.Authoring.AssetPreviewProviderRegistry.Register";
    private const string PreviewProvidersApi = "Acacia.Editor.Authoring.AssetPreviewProviderRegistry.GetRegisteredProviders";
    private const string OverlayRegisterApi = "Acacia.Editor.Viewports.EditorOverlayRegistry.Register";
    private const string OverlaysApi = "Acacia.Editor.Viewports.EditorOverlayRegistry.GetRegisteredOverlays";
    private const string GizmoRegisterApi = "Acacia.Editor.Viewports.EditorGizmos.Register";
    private const string GizmoWorldGuiApi = "Acacia.Editor.Viewports.EditorGizmos.InvokeWorldGUI";
    private const string GizmoDrawApi = "Acacia.Editor.Viewports.EditorGizmos.InvokeDrawGizmos";

    private static readonly HashSet<string> ValidIconIds = new(StringComparer.Ordinal)
    {
        "select",
        "move",
        "rotate",
        "scale",
        "play",
        "stop",
        "pause",
        "step",
        "save",
        "undo",
        "redo",
        "chevron-right",
        "chevron-down",
        "chevron-up",
        "plus",
        "duplicate",
        "rename",
        "trash",
        "flag",
        "move-into",
        "folder",
        "import",
        "reimport",
        "open-external",
        "search",
        "grid",
        "list",
        "lock",
        "cancel",
        "info",
        "warn",
        "error",
        "circle-stack",
        "photo",
        "cube",
        "musical-note",
        "film",
        "swatch",
        "globe-alt",
        "document-text",
        "map",
        "rectangle-group",
        "document",
        "light-bulb",
    };

    private readonly Dictionary<string, CommandRegistration> commands = new(StringComparer.Ordinal);
    private readonly Dictionary<string, MenuItemDescriptor> menuItemsByPath = new(StringComparer.Ordinal);
    private readonly Dictionary<string, ShortcutBinding> shortcutsByCommand = new(StringComparer.Ordinal);
    private readonly Dictionary<string, ShortcutBinding> shortcutsByChord = new(StringComparer.Ordinal);
    private readonly Dictionary<string, NodeCreationDescriptor> createEntries = new(StringComparer.Ordinal);
    private readonly Dictionary<string, EditorToolDescriptor> tools = new(StringComparer.Ordinal);
    private readonly Dictionary<string, AssetActionRegistration> assetActions = new(StringComparer.Ordinal);
    private readonly Dictionary<string, AssetPreviewProviderRegistration> previewProviders = new(StringComparer.Ordinal);
    private readonly Dictionary<string, OverlayRegistration> overlays = new(StringComparer.Ordinal);
    private readonly Dictionary<string, GizmoRegistration> gizmosByComponent = new(StringComparer.Ordinal);

    public bool TryDispatch(EditorHostRequest request, out EditorHostResponse response)
    {
        try
        {
            response = request.Api switch
            {
                CommandRegisterApi => RegisterCommand(request),
                CommandExecuteStringApi => ExecuteCommand(request),
                CommandsApi => EditorHostResponse.Success(Commands()),
                CommandSearchApi => EditorHostResponse.Success(SearchCommands(RequiredString(request, "query"))),
                MenuRegisterApi => RegisterMenuItem(request),
                MenusApi => EditorHostResponse.Success(MenuItems()),
                ShortcutRegisterApi => RegisterShortcut(request),
                ShortcutsApi => EditorHostResponse.Success(Shortcuts()),
                CreateRegisterApi => RegisterCreateEntry(request),
                CreateEntriesApi => EditorHostResponse.Success(CreateEntries()),
                ToolRegisterApi => RegisterTool(request),
                ToolsApi => EditorHostResponse.Success(Tools()),
                AssetActionRegisterApi => RegisterAssetAction(request),
                AssetActionExecuteApi => ExecuteAssetAction(request),
                AssetActionsApi => EditorHostResponse.Success(AssetActions()),
                PreviewProviderRegisterApi => RegisterPreviewProvider(request),
                PreviewProvidersApi => EditorHostResponse.Success(PreviewProviders()),
                OverlayRegisterApi => RegisterOverlay(request),
                OverlaysApi => EditorHostResponse.Success(Overlays()),
                GizmoRegisterApi => RegisterGizmo(request),
                GizmoWorldGuiApi => InvokeGizmoWorldGui(request),
                GizmoDrawApi => InvokeGizmoDraw(request),
                _ => null,
            } ?? EditorHostResponse.Success();
        }
        catch (ArgumentException ex)
        {
            response = EditorHostResponse.Failure(EditorHostErrorKind.InvalidArguments, ex.Message);
            return true;
        }
        catch (InvalidOperationException ex)
        {
            response = EditorHostResponse.Failure(EditorHostErrorKind.HostFailure, ex.Message);
            return true;
        }

        return request.Api is CommandRegisterApi
            or CommandExecuteStringApi
            or CommandsApi
            or CommandSearchApi
            or MenuRegisterApi
            or MenusApi
            or ShortcutRegisterApi
            or ShortcutsApi
            or CreateRegisterApi
            or CreateEntriesApi
            or ToolRegisterApi
            or ToolsApi
            or AssetActionRegisterApi
            or AssetActionExecuteApi
            or AssetActionsApi
            or PreviewProviderRegisterApi
            or PreviewProvidersApi
            or OverlayRegisterApi
            or OverlaysApi
            or GizmoRegisterApi
            or GizmoWorldGuiApi
            or GizmoDrawApi;
    }

    private EditorHostResponse RegisterCommand(EditorHostRequest request)
    {
        var descriptor = RequiredArgument<CommandDescriptor>(request, "descriptor");
        var handler = RequiredArgument<Delegate>(request, "handler");
        ValidateCommand(descriptor);
        if (commands.ContainsKey(descriptor.Id))
        {
            return Duplicate("command", descriptor.Id);
        }

        commands[descriptor.Id] = new CommandRegistration(descriptor, handler);
        return EditorHostResponse.Success();
    }

    private EditorHostResponse ExecuteCommand(EditorHostRequest request)
    {
        var context = request.Arguments.TryGetValue("context", out var rawContext)
            && rawContext is CommandContext typedContext
                ? typedContext
                : new CommandContext(RequiredString(request, "commandId"), EmptyArguments.Value);
        if (!commands.TryGetValue(context.CommandId, out var registration))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.MissingRoute,
                $"No editor command is registered with id '{context.CommandId}'.");
        }

        InvokeAction<CommandContext>(registration.Handler, context, $"command '{context.CommandId}'");
        return EditorHostResponse.Success();
    }

    private IReadOnlyList<CommandDescriptor> Commands() =>
        commands.Values
            .Select(registration => registration.Descriptor)
            .OrderBy(descriptor => descriptor.Category, StringComparer.Ordinal)
            .ThenBy(descriptor => descriptor.DisplayName, StringComparer.Ordinal)
            .ThenBy(descriptor => descriptor.Id, StringComparer.Ordinal)
            .ToArray();

    private IReadOnlyList<CommandDescriptor> SearchCommands(string query)
    {
        var normalized = query.Trim();
        if (normalized.Length == 0)
        {
            return Commands();
        }

        return Commands()
            .Where(command => Contains(command.Id, normalized)
                || Contains(command.DisplayName, normalized)
                || Contains(command.Category, normalized)
                || Contains(command.Description, normalized))
            .ToArray();
    }

    private EditorHostResponse RegisterMenuItem(EditorHostRequest request)
    {
        var descriptor = RequiredArgument<MenuItemDescriptor>(request, "descriptor");
        ValidateMenuItem(descriptor);
        if (!commands.ContainsKey(descriptor.CommandId))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.InvalidArguments,
                $"Menu item '{descriptor.Path}' references unregistered command '{descriptor.CommandId}'.");
        }

        if (menuItemsByPath.ContainsKey(descriptor.Path))
        {
            return Duplicate("menu item", descriptor.Path);
        }

        menuItemsByPath[descriptor.Path] = descriptor;
        return EditorHostResponse.Success();
    }

    private IReadOnlyList<MenuItemDescriptor> MenuItems() =>
        menuItemsByPath.Values
            .OrderBy(item => item.Order)
            .ThenBy(item => item.Path, StringComparer.Ordinal)
            .ToArray();

    private EditorHostResponse RegisterShortcut(EditorHostRequest request)
    {
        var shortcut = RequiredArgument<ShortcutBinding>(request, "shortcut");
        ValidateShortcut(shortcut);
        if (!commands.ContainsKey(shortcut.CommandId))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.InvalidArguments,
                $"Shortcut '{shortcut.Shortcut}' references unregistered command '{shortcut.CommandId}'.");
        }

        if (shortcutsByCommand.ContainsKey(shortcut.CommandId))
        {
            return Duplicate("shortcut command", shortcut.CommandId);
        }

        if (shortcutsByChord.ContainsKey(shortcut.Shortcut))
        {
            return Duplicate("shortcut", shortcut.Shortcut);
        }

        shortcutsByCommand[shortcut.CommandId] = shortcut;
        shortcutsByChord[shortcut.Shortcut] = shortcut;
        return EditorHostResponse.Success();
    }

    private IReadOnlyList<ShortcutBinding> Shortcuts() =>
        shortcutsByCommand.Values
            .OrderBy(shortcut => shortcut.CommandId, StringComparer.Ordinal)
            .ToArray();

    private EditorHostResponse RegisterCreateEntry(EditorHostRequest request)
    {
        var descriptor = RequiredArgument<NodeCreationDescriptor>(request, "descriptor");
        ValidateCreateDescriptor(descriptor);
        if (createEntries.ContainsKey(descriptor.Id))
        {
            return Duplicate("node creation entry", descriptor.Id);
        }

        createEntries[descriptor.Id] = descriptor;
        return EditorHostResponse.Success();
    }

    private IReadOnlyList<NodeCreationDescriptor> CreateEntries() =>
        createEntries.Values
            .OrderBy(entry => entry.Order)
            .ThenBy(entry => entry.MenuPath, StringComparer.Ordinal)
            .ToArray();

    private EditorHostResponse RegisterTool(EditorHostRequest request)
    {
        var descriptor = RequiredArgument<EditorToolDescriptor>(request, "descriptor");
        ValidateToolDescriptor(descriptor);
        if (tools.ContainsKey(descriptor.Id))
        {
            return Duplicate("editor tool", descriptor.Id);
        }

        tools[descriptor.Id] = descriptor;
        return EditorHostResponse.Success();
    }

    private IReadOnlyList<EditorToolDescriptor> Tools() =>
        tools.Values
            .OrderBy(tool => tool.Order)
            .ThenBy(tool => tool.Id, StringComparer.Ordinal)
            .ToArray();

    private EditorHostResponse RegisterAssetAction(EditorHostRequest request)
    {
        var descriptor = RequiredArgument<AssetActionDescriptor>(request, "descriptor");
        var handler = RequiredArgument<Delegate>(request, "handler");
        ValidateAssetActionDescriptor(descriptor);
        if (assetActions.ContainsKey(descriptor.Id))
        {
            return Duplicate("asset action", descriptor.Id);
        }

        assetActions[descriptor.Id] = new AssetActionRegistration(descriptor, handler);
        return EditorHostResponse.Success();
    }

    private EditorHostResponse ExecuteAssetAction(EditorHostRequest request)
    {
        var context = RequiredArgument<AssetActionContext>(request, "context");
        if (!assetActions.TryGetValue(context.ActionId, out var registration))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.MissingRoute,
                $"No asset action is registered with id '{context.ActionId}'.");
        }

        InvokeAction<AssetActionContext>(registration.Handler, context, $"asset action '{context.ActionId}'");
        return EditorHostResponse.Success();
    }

    private IReadOnlyList<AssetActionDescriptor> AssetActions() =>
        assetActions.Values
            .Select(registration => registration.Descriptor)
            .OrderBy(action => action.Order)
            .ThenBy(action => action.MenuPath, StringComparer.Ordinal)
            .ToArray();
}
