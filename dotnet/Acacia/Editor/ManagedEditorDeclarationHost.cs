using Acacia.Editor.Authoring;
using Acacia.Editor.Windows;

namespace Acacia.Editor;

internal sealed partial class ManagedEditorDeclarationHost
{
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

    private readonly Dictionary<string, CommandRegistration> _commands = new(StringComparer.Ordinal);
    private readonly Dictionary<string, MenuItemDescriptor> _menuItemsByPath = new(StringComparer.Ordinal);
    private readonly Dictionary<string, ShortcutBinding> _shortcutsByCommand = new(StringComparer.Ordinal);

    // Keyed by window context and chord: one chord may mean one command
    // anywhere and another inside one window.
    private readonly Dictionary<(string? Context, string Chord), ShortcutBinding> _shortcutsByChord = new();
    private readonly Dictionary<string, NodeCreationDescriptor> _createEntries = new(StringComparer.Ordinal);
    private readonly Dictionary<string, EditorToolDescriptor> _tools = new(StringComparer.Ordinal);
    private readonly Dictionary<string, AssetActionRegistration> _assetActions = new(StringComparer.Ordinal);
    private readonly Dictionary<string, AssetPreviewProviderRegistration> _previewProviders = new(
        StringComparer.Ordinal
    );

    public bool TryDispatch(EditorHostRequest request, out EditorHostResponse response)
    {
        try
        {
            response = request.Api switch
            {
                EditorRoutes.WINDOWS_EDITOR_COMMANDS_REGISTER => RegisterCommand(request),
                EditorRoutes.WINDOWS_EDITOR_COMMANDS_EXECUTE => ExecuteCommand(request),
                EditorRoutes.WINDOWS_EDITOR_COMMANDS_GET_REGISTERED_COMMANDS => EditorHostResponse.Success(Commands()),
                EditorRoutes.WINDOWS_EDITOR_COMMANDS_SEARCH => EditorHostResponse.Success(
                    SearchCommands(RequiredString(request, "query"))
                ),
                EditorRoutes.WINDOWS_EDITOR_COMMANDS_REGISTER_MENU_ITEM => RegisterMenuItem(request),
                EditorRoutes.WINDOWS_EDITOR_COMMANDS_GET_REGISTERED_MENU_ITEMS => EditorHostResponse.Success(
                    MenuItems()
                ),
                EditorRoutes.WINDOWS_EDITOR_COMMANDS_REGISTER_SHORTCUT => RegisterShortcut(request),
                EditorRoutes.WINDOWS_EDITOR_COMMANDS_GET_REGISTERED_SHORTCUTS => EditorHostResponse.Success(
                    Shortcuts()
                ),
                EditorRoutes.AUTHORING_EDITOR_CREATE_MENU_REGISTER => RegisterCreateEntry(request),
                EditorRoutes.AUTHORING_EDITOR_CREATE_MENU_GET_NODE_ENTRIES => EditorHostResponse.Success(
                    CreateEntries()
                ),
                EditorRoutes.AUTHORING_EDITOR_TOOLS_REGISTER => RegisterTool(request),
                EditorRoutes.AUTHORING_EDITOR_TOOLS_GET_REGISTERED_TOOLS => EditorHostResponse.Success(Tools()),
                EditorRoutes.AUTHORING_ASSET_ACTION_REGISTRY_REGISTER => RegisterAssetAction(request),
                EditorRoutes.AUTHORING_ASSET_ACTION_REGISTRY_EXECUTE => ExecuteAssetAction(request),
                EditorRoutes.AUTHORING_ASSET_ACTION_REGISTRY_GET_REGISTERED_ACTIONS => EditorHostResponse.Success(
                    AssetActions()
                ),
                EditorRoutes.AUTHORING_ASSET_PREVIEW_PROVIDER_REGISTRY_REGISTER => RegisterPreviewProvider(request),
                EditorRoutes.AUTHORING_ASSET_PREVIEW_PROVIDER_REGISTRY_GET_REGISTERED_PROVIDERS =>
                    EditorHostResponse.Success(PreviewProviders()),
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

        return request.Api
            is EditorRoutes.WINDOWS_EDITOR_COMMANDS_REGISTER
                or EditorRoutes.WINDOWS_EDITOR_COMMANDS_EXECUTE
                or EditorRoutes.WINDOWS_EDITOR_COMMANDS_GET_REGISTERED_COMMANDS
                or EditorRoutes.WINDOWS_EDITOR_COMMANDS_SEARCH
                or EditorRoutes.WINDOWS_EDITOR_COMMANDS_REGISTER_MENU_ITEM
                or EditorRoutes.WINDOWS_EDITOR_COMMANDS_GET_REGISTERED_MENU_ITEMS
                or EditorRoutes.WINDOWS_EDITOR_COMMANDS_REGISTER_SHORTCUT
                or EditorRoutes.WINDOWS_EDITOR_COMMANDS_GET_REGISTERED_SHORTCUTS
                or EditorRoutes.AUTHORING_EDITOR_CREATE_MENU_REGISTER
                or EditorRoutes.AUTHORING_EDITOR_CREATE_MENU_GET_NODE_ENTRIES
                or EditorRoutes.AUTHORING_EDITOR_TOOLS_REGISTER
                or EditorRoutes.AUTHORING_EDITOR_TOOLS_GET_REGISTERED_TOOLS
                or EditorRoutes.AUTHORING_ASSET_ACTION_REGISTRY_REGISTER
                or EditorRoutes.AUTHORING_ASSET_ACTION_REGISTRY_EXECUTE
                or EditorRoutes.AUTHORING_ASSET_ACTION_REGISTRY_GET_REGISTERED_ACTIONS
                or EditorRoutes.AUTHORING_ASSET_PREVIEW_PROVIDER_REGISTRY_REGISTER
                or EditorRoutes.AUTHORING_ASSET_PREVIEW_PROVIDER_REGISTRY_GET_REGISTERED_PROVIDERS;
    }

    private EditorHostResponse RegisterCommand(EditorHostRequest request)
    {
        var descriptor = request.RequiredArgument<CommandDescriptor>("descriptor");
        var handler = request.RequiredArgument<Delegate>("handler");
        ValidateCommand(descriptor);
        if (_commands.ContainsKey(descriptor.Id))
        {
            return Duplicate("command", descriptor.Id);
        }

        _commands[descriptor.Id] = new CommandRegistration(descriptor, handler);
        return EditorHostResponse.Success();
    }

    private EditorHostResponse ExecuteCommand(EditorHostRequest request)
    {
        var context =
            request.Arguments.TryGetValue("context", out var rawContext) && rawContext is CommandContext typedContext
                ? typedContext
                : new CommandContext(RequiredString(request, "commandId"), EmptyArguments.Value);
        if (!_commands.TryGetValue(context.CommandId, out var registration))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.MissingRoute,
                $"No editor command is registered with id '{context.CommandId}'."
            );
        }

        InvokeAction<CommandContext>(registration.Handler, context, $"command '{context.CommandId}'");
        return EditorHostResponse.Success();
    }

    private IReadOnlyList<CommandDescriptor> Commands() =>
        _commands
            .Values.Select(registration => registration.Descriptor)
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
            .Where(command =>
                Contains(command.Id, normalized)
                || Contains(command.DisplayName, normalized)
                || Contains(command.Category, normalized)
                || Contains(command.Description, normalized)
            )
            .ToArray();
    }

    private EditorHostResponse RegisterMenuItem(EditorHostRequest request)
    {
        var descriptor = request.RequiredArgument<MenuItemDescriptor>("descriptor");
        ValidateMenuItem(descriptor);
        if (!_commands.ContainsKey(descriptor.CommandId))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.InvalidArguments,
                $"Menu item '{descriptor.Path}' references unregistered command '{descriptor.CommandId}'."
            );
        }

        if (_menuItemsByPath.ContainsKey(descriptor.Path))
        {
            return Duplicate("menu item", descriptor.Path);
        }

        _menuItemsByPath[descriptor.Path] = descriptor;
        return EditorHostResponse.Success();
    }

    private IReadOnlyList<MenuItemDescriptor> MenuItems() =>
        _menuItemsByPath.Values.OrderBy(item => item.Order).ThenBy(item => item.Path, StringComparer.Ordinal).ToArray();

    private EditorHostResponse RegisterShortcut(EditorHostRequest request)
    {
        var shortcut = request.RequiredArgument<ShortcutBinding>("shortcut");
        ValidateShortcut(shortcut);
        if (!_commands.ContainsKey(shortcut.CommandId))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.InvalidArguments,
                $"Shortcut '{shortcut.Shortcut}' references unregistered command '{shortcut.CommandId}'."
            );
        }

        if (_shortcutsByCommand.ContainsKey(shortcut.CommandId))
        {
            return Duplicate("shortcut command", shortcut.CommandId);
        }

        if (_shortcutsByChord.ContainsKey((shortcut.Context, shortcut.Shortcut)))
        {
            return Duplicate(
                "shortcut",
                shortcut.Context is null ? shortcut.Shortcut : $"{shortcut.Shortcut} in {shortcut.Context}"
            );
        }

        _shortcutsByCommand[shortcut.CommandId] = shortcut;
        _shortcutsByChord[(shortcut.Context, shortcut.Shortcut)] = shortcut;
        return EditorHostResponse.Success();
    }

    private IReadOnlyList<ShortcutBinding> Shortcuts() =>
        _shortcutsByCommand.Values.OrderBy(shortcut => shortcut.CommandId, StringComparer.Ordinal).ToArray();

    private EditorHostResponse RegisterCreateEntry(EditorHostRequest request)
    {
        var descriptor = request.RequiredArgument<NodeCreationDescriptor>("descriptor");
        ValidateCreateDescriptor(descriptor);
        if (_createEntries.ContainsKey(descriptor.Id))
        {
            return Duplicate("node creation entry", descriptor.Id);
        }

        _createEntries[descriptor.Id] = descriptor;
        return EditorHostResponse.Success();
    }

    private IReadOnlyList<NodeCreationDescriptor> CreateEntries() =>
        _createEntries
            .Values.OrderBy(entry => entry.Order)
            .ThenBy(entry => entry.MenuPath, StringComparer.Ordinal)
            .ToArray();

    private EditorHostResponse RegisterTool(EditorHostRequest request)
    {
        var descriptor = request.RequiredArgument<EditorToolDescriptor>("descriptor");
        ValidateToolDescriptor(descriptor);
        if (_tools.ContainsKey(descriptor.Id))
        {
            return Duplicate("editor tool", descriptor.Id);
        }

        _tools[descriptor.Id] = descriptor;
        return EditorHostResponse.Success();
    }

    private IReadOnlyList<EditorToolDescriptor> Tools() =>
        _tools.Values.OrderBy(tool => tool.Order).ThenBy(tool => tool.Id, StringComparer.Ordinal).ToArray();

    private EditorHostResponse RegisterAssetAction(EditorHostRequest request)
    {
        var descriptor = request.RequiredArgument<AssetActionDescriptor>("descriptor");
        var handler = request.RequiredArgument<Delegate>("handler");
        ValidateAssetActionDescriptor(descriptor);
        if (_assetActions.ContainsKey(descriptor.Id))
        {
            return Duplicate("asset action", descriptor.Id);
        }

        _assetActions[descriptor.Id] = new AssetActionRegistration(descriptor, handler);
        return EditorHostResponse.Success();
    }

    private EditorHostResponse ExecuteAssetAction(EditorHostRequest request)
    {
        var context = request.RequiredArgument<AssetActionContext>("context");
        if (!_assetActions.TryGetValue(context.ActionId, out var registration))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.MissingRoute,
                $"No asset action is registered with id '{context.ActionId}'."
            );
        }

        InvokeAction<AssetActionContext>(registration.Handler, context, $"asset action '{context.ActionId}'");
        return EditorHostResponse.Success();
    }

    private IReadOnlyList<AssetActionDescriptor> AssetActions() =>
        _assetActions
            .Values.Select(registration => registration.Descriptor)
            .OrderBy(action => action.Order)
            .ThenBy(action => action.MenuPath, StringComparer.Ordinal)
            .ToArray();
}
