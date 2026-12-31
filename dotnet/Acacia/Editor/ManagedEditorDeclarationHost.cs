using Acacia.Editor.Authoring;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Shared;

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

    private readonly Action _onWrite;
    private readonly Dictionary<string, CommandRegistration> _commands = new(StringComparer.Ordinal);
    private readonly Dictionary<string, MenuItemDescriptor> _menuItemsByPath = new(StringComparer.Ordinal);
    private readonly Dictionary<(string CommandId, string? Context), ShortcutBinding> _shortcutsByCommand = new();

    // Keyed by window context and chord: one chord may mean one command
    // anywhere and another inside one window.
    private readonly Dictionary<(string? Context, string Chord), ShortcutBinding> _shortcutsByChord = new();
    private readonly Dictionary<string, NodeCreationDescriptor> _createEntries = new(StringComparer.Ordinal);
    private readonly Dictionary<string, EditorToolDescriptor> _tools = new(StringComparer.Ordinal);
    private readonly Dictionary<string, AssetActionRegistration> _assetActions = new(StringComparer.Ordinal);
    private readonly Dictionary<string, AssetPreviewProviderRegistration> _previewProviders = new(
        StringComparer.Ordinal
    );

    internal ManagedEditorDeclarationHost(Action onWrite) =>
        _onWrite = onWrite ?? throw new ArgumentNullException(nameof(onWrite));

    public bool TryDispatch(EditorHostRequest request, out EditorHostResponse response)
    {
        try
        {
            response = request.Api switch
            {
                RouteIds.EDITOR_WINDOW_COMMANDS_EXECUTE => ExecuteCommand(request),
                RouteIds.EDITOR_WINDOW_COMMANDS_GET_REGISTERED_COMMANDS => EditorHostResponse.Success(Commands()),
                RouteIds.EDITOR_WINDOW_COMMANDS_SEARCH => EditorHostResponse.Success(
                    SearchCommands(RequiredString(request, "query"))
                ),
                RouteIds.EDITOR_WINDOW_COMMANDS_GET_REGISTERED_MENU_ITEMS => EditorHostResponse.Success(MenuItems()),
                RouteIds.EDITOR_WINDOW_COMMANDS_GET_REGISTERED_SHORTCUTS => EditorHostResponse.Success(Shortcuts()),
                RouteIds.EDITOR_WINDOW_CREATE_MENU_GET_NODE_ENTRIES => EditorHostResponse.Success(CreateEntries()),
                RouteIds.EDITOR_WINDOW_TOOLS_GET_REGISTERED_TOOLS => EditorHostResponse.Success(Tools()),
                RouteIds.EDITOR_WINDOW_ASSET_ACTION_REGISTRY_EXECUTE => ExecuteAssetAction(request),
                RouteIds.EDITOR_WINDOW_ASSET_ACTION_REGISTRY_GET_REGISTERED_ACTIONS => EditorHostResponse.Success(
                    AssetActions()
                ),
                RouteIds.EDITOR_WINDOW_ASSET_PREVIEW_PROVIDER_REGISTRY_GET_REGISTERED_PROVIDERS =>
                    EditorHostResponse.Success(PreviewProviders()),
                _ => null,
            } ?? EditorHostResponse.Success();
        }
        catch (EditorBridgeUnavailableException ex)
        {
            response = EditorHostResponse.Failure(EditorHostErrorKind.MissingRoute, ex.Message);
            return true;
        }
        catch (EditorHostException ex)
        {
            response = EditorHostResponse.Failure(ex.Kind, ex.Message);
            return true;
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

        return Handles(request.Api);
    }

    internal static bool Handles(string api) =>
        api
            is RouteIds.EDITOR_WINDOW_COMMANDS_EXECUTE
                or RouteIds.EDITOR_WINDOW_COMMANDS_GET_REGISTERED_COMMANDS
                or RouteIds.EDITOR_WINDOW_COMMANDS_SEARCH
                or RouteIds.EDITOR_WINDOW_COMMANDS_GET_REGISTERED_MENU_ITEMS
                or RouteIds.EDITOR_WINDOW_COMMANDS_GET_REGISTERED_SHORTCUTS
                or RouteIds.EDITOR_WINDOW_CREATE_MENU_GET_NODE_ENTRIES
                or RouteIds.EDITOR_WINDOW_TOOLS_GET_REGISTERED_TOOLS
                or RouteIds.EDITOR_WINDOW_ASSET_ACTION_REGISTRY_EXECUTE
                or RouteIds.EDITOR_WINDOW_ASSET_ACTION_REGISTRY_GET_REGISTERED_ACTIONS
                or RouteIds.EDITOR_WINDOW_ASSET_PREVIEW_PROVIDER_REGISTRY_GET_REGISTERED_PROVIDERS;

    internal IDisposable RegisterCommand(CommandDescriptor descriptor, Action<CommandContext> handler)
    {
        ArgumentNullException.ThrowIfNull(descriptor);
        ArgumentNullException.ThrowIfNull(handler);
        ValidateCommand(descriptor);
        var registration = new CommandRegistration(descriptor, handler);
        if (!_commands.TryAdd(descriptor.Id, registration))
        {
            throw Duplicate("command", descriptor.Id);
        }

        _onWrite();
        return new EditorRegistrationHandle(() =>
        {
            if (_commands.TryGetValue(descriptor.Id, out var current) && ReferenceEquals(current, registration))
            {
                _commands.Remove(descriptor.Id);
                _onWrite();
            }
        });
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

        // A command a menu item runs is named by its menu path.
        var menuItem = _menuItemsByPath.Values.FirstOrDefault(item => item.CommandId == context.CommandId);
        var label = $"command '{context.CommandId}'";
        using (EditorSessionContext.Running(menuItem is null ? label : $"menu item '{menuItem.Path}'"))
            InvokeAction(registration.Handler, context, label);
        return EditorHostResponse.Success();
    }

    internal IReadOnlyList<CommandDescriptor> Commands() =>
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

    internal IDisposable RegisterMenuItem(MenuItemDescriptor descriptor)
    {
        ArgumentNullException.ThrowIfNull(descriptor);
        ValidateMenuItem(descriptor);
        if (!_commands.ContainsKey(descriptor.CommandId))
        {
            throw new ArgumentException(
                $"Menu item '{descriptor.Path}' references unregistered command '{descriptor.CommandId}'."
            );
        }

        if (!_menuItemsByPath.TryAdd(descriptor.Path, descriptor))
        {
            throw Duplicate("menu item", descriptor.Path);
        }

        _onWrite();
        return new EditorRegistrationHandle(() =>
        {
            if (_menuItemsByPath.TryGetValue(descriptor.Path, out var current) && ReferenceEquals(current, descriptor))
            {
                _menuItemsByPath.Remove(descriptor.Path);
                _onWrite();
            }
        });
    }

    internal IReadOnlyList<MenuItemDescriptor> MenuItems() =>
        _menuItemsByPath.Values.OrderBy(item => item.Order).ThenBy(item => item.Path, StringComparer.Ordinal).ToArray();

    internal IDisposable RegisterShortcut(ShortcutBinding shortcut)
    {
        ArgumentNullException.ThrowIfNull(shortcut);
        ValidateShortcut(shortcut);
        if (!_commands.ContainsKey(shortcut.CommandId))
        {
            throw new ArgumentException(
                $"Shortcut '{shortcut.Shortcut}' references unregistered command '{shortcut.CommandId}'."
            );
        }

        var commandKey = (shortcut.CommandId, shortcut.Context);
        if (_shortcutsByCommand.ContainsKey(commandKey))
        {
            throw Duplicate(
                "shortcut command",
                shortcut.Context is null ? shortcut.CommandId : $"{shortcut.CommandId} in {shortcut.Context}"
            );
        }

        var chordKey = (shortcut.Context, shortcut.Shortcut);
        if (_shortcutsByChord.ContainsKey(chordKey))
        {
            throw Duplicate(
                "shortcut",
                shortcut.Context is null ? shortcut.Shortcut : $"{shortcut.Shortcut} in {shortcut.Context}"
            );
        }

        _shortcutsByCommand[commandKey] = shortcut;
        _shortcutsByChord[chordKey] = shortcut;
        _onWrite();
        return new EditorRegistrationHandle(() =>
        {
            if (_shortcutsByCommand.TryGetValue(commandKey, out var current) && ReferenceEquals(current, shortcut))
            {
                _shortcutsByCommand.Remove(commandKey);
                if (
                    _shortcutsByChord.TryGetValue(chordKey, out var chordCurrent)
                    && ReferenceEquals(chordCurrent, shortcut)
                )
                {
                    _shortcutsByChord.Remove(chordKey);
                }

                _onWrite();
            }
        });
    }

    internal IReadOnlyList<ShortcutBinding> Shortcuts() =>
        _shortcutsByCommand
            .Values.OrderBy(shortcut => shortcut.CommandId, StringComparer.Ordinal)
            .ThenBy(shortcut => shortcut.Context, StringComparer.Ordinal)
            .ToArray();

    internal IDisposable RegisterCreateEntry(NodeCreationDescriptor descriptor)
    {
        ArgumentNullException.ThrowIfNull(descriptor);
        ValidateCreateDescriptor(descriptor);
        if (!_createEntries.TryAdd(descriptor.Id, descriptor))
        {
            throw Duplicate("node creation entry", descriptor.Id);
        }

        _onWrite();
        return new EditorRegistrationHandle(() =>
        {
            if (_createEntries.TryGetValue(descriptor.Id, out var current) && ReferenceEquals(current, descriptor))
            {
                _createEntries.Remove(descriptor.Id);
                _onWrite();
            }
        });
    }

    private IReadOnlyList<NodeCreationDescriptor> CreateEntries() =>
        _createEntries
            .Values.OrderBy(entry => entry.Order)
            .ThenBy(entry => entry.MenuPath, StringComparer.Ordinal)
            .ToArray();

    internal IDisposable RegisterTool(EditorToolDescriptor descriptor)
    {
        ArgumentNullException.ThrowIfNull(descriptor);
        ValidateToolDescriptor(descriptor);
        if (!_tools.TryAdd(descriptor.Id, descriptor))
        {
            throw Duplicate("editor tool", descriptor.Id);
        }

        _onWrite();
        return new EditorRegistrationHandle(() =>
        {
            if (_tools.TryGetValue(descriptor.Id, out var current) && ReferenceEquals(current, descriptor))
            {
                _tools.Remove(descriptor.Id);
                _onWrite();
            }
        });
    }

    private IReadOnlyList<EditorToolDescriptor> Tools() =>
        _tools.Values.OrderBy(tool => tool.Order).ThenBy(tool => tool.Id, StringComparer.Ordinal).ToArray();

    internal IDisposable RegisterAssetAction(AssetActionDescriptor descriptor, Action<AssetActionContext> handler)
    {
        ArgumentNullException.ThrowIfNull(descriptor);
        ArgumentNullException.ThrowIfNull(handler);
        ValidateAssetActionDescriptor(descriptor);
        var registration = new AssetActionRegistration(descriptor, handler);
        if (!_assetActions.TryAdd(descriptor.Id, registration))
        {
            throw Duplicate("asset action", descriptor.Id);
        }

        _onWrite();
        return new EditorRegistrationHandle(() =>
        {
            if (_assetActions.TryGetValue(descriptor.Id, out var current) && ReferenceEquals(current, registration))
            {
                _assetActions.Remove(descriptor.Id);
                _onWrite();
            }
        });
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

        var label = $"asset action '{context.ActionId}'";
        using (EditorSessionContext.Running(label))
            InvokeAction(registration.Handler, context, label);
        return EditorHostResponse.Success();
    }

    private IReadOnlyList<AssetActionDescriptor> AssetActions() =>
        _assetActions
            .Values.Select(registration => registration.Descriptor)
            .OrderBy(action => action.Order)
            .ThenBy(action => action.MenuPath, StringComparer.Ordinal)
            .ToArray();

    internal IDisposable RegisterPreviewProvider(Func<AssetPreviewProvider> factory)
    {
        ArgumentNullException.ThrowIfNull(factory);
        var provider = factory()
            ?? throw new InvalidOperationException("Asset preview provider factory returned null.");
        var descriptor = provider.Descriptor;
        ValidatePreviewProviderDescriptor(descriptor);
        var registration = new AssetPreviewProviderRegistration(descriptor, provider);
        if (!_previewProviders.TryAdd(descriptor.Id, registration))
        {
            throw Duplicate("asset preview provider", descriptor.Id);
        }

        _onWrite();
        return new EditorRegistrationHandle(() =>
        {
            if (_previewProviders.TryGetValue(descriptor.Id, out var current) && ReferenceEquals(current, registration))
            {
                _previewProviders.Remove(descriptor.Id);
                _onWrite();
            }
        });
    }

    internal AssetPreviewProvider? PreviewProvider(string id) =>
        _previewProviders.TryGetValue(id, out var registration) ? registration.Provider : null;

    private IReadOnlyList<AssetPreviewProviderDescriptor> PreviewProviders() =>
        _previewProviders
            .Values.Select(registration => registration.Descriptor)
            .OrderBy(provider => provider.Order)
            .ThenBy(provider => provider.Id, StringComparer.Ordinal)
            .ToArray();

    private static void ValidateCommand(CommandDescriptor descriptor)
    {
        RequireId(descriptor.Id, "command id");
        RequireText(descriptor.DisplayName, "command display name");
        RequireText(descriptor.Category, "command category");
        RequireNotNull(descriptor.Description, "command description");
    }

    private static void ValidateMenuItem(MenuItemDescriptor descriptor)
    {
        RequirePath(descriptor.Path, "menu item path");
        RequireId(descriptor.CommandId, "menu item command id");
    }

    private static void ValidateShortcut(ShortcutBinding shortcut)
    {
        RequireId(shortcut.CommandId, "shortcut command id");
        RequireText(shortcut.Shortcut, "shortcut");
        string? error = Acacia.Shared.EditorShortcutChord.Error(shortcut.Shortcut);
        if (error is not null)
        {
            throw new ArgumentException($"Invalid shortcut '{shortcut.Shortcut}': {error}.");
        }
        if (shortcut.Context is not null)
        {
            RequireId(shortcut.Context, "shortcut context window id");
        }
    }

    private static void ValidateCreateDescriptor(NodeCreationDescriptor descriptor)
    {
        RequireId(descriptor.Id, "node creation id");
        RequirePath(descriptor.MenuPath, "node creation menu path");
        RequireText(descriptor.DisplayName, "node creation display name");
        ValidateDimension(descriptor.Dimension);
        ValidateIcon(descriptor.IconId);
        ValidatePlacement(descriptor);
        ValidateComponents(descriptor.Components);
    }

    private static void ValidateToolDescriptor(EditorToolDescriptor descriptor)
    {
        RequireId(descriptor.Id, "editor tool id");
        RequireText(descriptor.DisplayName, "editor tool display name");
        if (EditorDeclarationValidation.IsBuiltinToolId(descriptor.Id))
        {
            throw new ArgumentException(
                $"Editor tool id '{descriptor.Id}' is a built-in tool id; built-in tools are not declared."
            );
        }

        ValidateDimensions(descriptor.Dimensions);
        if (!descriptor.Engine || !Acacia.Shared.EditorToolIcon.IsBuiltin(descriptor.Icon))
            ValidateProjectAssetPath(descriptor.Icon, "editor tool icon");
        if (descriptor.ComponentTarget is not null)
        {
            RequireText(descriptor.ComponentTarget, "editor tool component target");
        }
    }

    /// <summary>
    /// Requires <paramref name="path"/> to be a project asset path
    /// (<c>assets/</c> then one or more segments, forward slashes, no
    /// <c>.</c> or <c>..</c>), as a script icon is given. Whether the asset
    /// exists is checked when the editor loads the declarations.
    /// </summary>
    private static void ValidateProjectAssetPath(string path, string label)
    {
        RequireText(path, label);
        if (EditorDeclarationValidation.ProjectAssetPathError(path) is string reason)
        {
            throw new ArgumentException($"{label} '{path}' is not a project asset path: {reason}.");
        }
    }

    private static void ValidateAssetActionDescriptor(AssetActionDescriptor descriptor)
    {
        RequireId(descriptor.Id, "asset action id");
        RequirePath(descriptor.MenuPath, "asset action menu path");
        RequireText(descriptor.DisplayName, "asset action display name");
        ValidateIcon(descriptor.IconId);
        ValidateExtensions(descriptor.Extensions);
    }

    private static void ValidatePreviewProviderDescriptor(AssetPreviewProviderDescriptor descriptor)
    {
        RequireId(descriptor.Id, "asset preview provider id");
        RequireText(descriptor.DisplayName, "asset preview provider display name");
        ValidateExtensions(descriptor.Extensions);
        foreach (var dataType in descriptor.DataTypes ?? [])
        {
            RequireText(dataType, "asset preview provider data type");
        }
    }

    private static void ValidatePlacement(NodeCreationDescriptor descriptor)
    {
        switch (descriptor.Dimension)
        {
            case NodeDimension.General when descriptor.Placement != NodeCreationPlacement.None:
                throw new ArgumentException("General node creation entries must not declare transform placement.");
            case NodeDimension.D2 when descriptor.Placement == NodeCreationPlacement.Transform3D:
                throw new ArgumentException("2D node creation entries must not declare 3D placement.");
            case NodeDimension.D3 when descriptor.Placement == NodeCreationPlacement.Transform2D:
                throw new ArgumentException("3D node creation entries must not declare 2D placement.");
        }
    }

    private static void ValidateComponents(IReadOnlyList<ComponentTypeRef> components)
    {
        foreach (var component in components)
        {
            ValidateComponent(component, "node creation component");
            RequireNotNull(component.DisplayName, "node creation component display name");
        }
    }

    private static void ValidateComponent(ComponentTypeRef component, string label)
    {
        if (component.IsEmpty)
        {
            throw new ArgumentException($"{label} must not be empty.");
        }
    }

    private static void ValidateExtensions(IReadOnlyList<string> extensions)
    {
        foreach (var extension in extensions)
        {
            if (extension is null)
            {
                throw new ArgumentException("Asset extension entries must not be empty.");
            }

            string bare = extension.StartsWith(".", StringComparison.Ordinal) ? extension[1..] : extension;
            if (bare.Length == 0 || !IsAssetExtensionBody(bare))
            {
                throw new ArgumentException(
                    $"Asset extension '{extension}' must be ASCII letters, digits, '-' or '_' after an optional "
                        + "leading '.'."
                );
            }
        }
    }

    private static bool IsAssetExtensionBody(string bare)
    {
        foreach (char c in bare)
        {
            if (!((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '-' || c == '_'))
            {
                return false;
            }
        }

        return true;
    }

    private static void ValidateDimension(NodeDimension dimension) => ValidateEnum(dimension, "node dimension");

    private static void ValidateDimensions(EditorTargetDimensions dimensions)
    {
        const EditorTargetDimensions valid =
            EditorTargetDimensions.General | EditorTargetDimensions.D2 | EditorTargetDimensions.D3;
        if (dimensions == EditorTargetDimensions.None || (dimensions & ~valid) != 0)
        {
            throw new ArgumentException("Editor target dimensions must contain General, D2, or D3 flags.");
        }
    }

    private static void ValidateIcon(string iconId)
    {
        RequireId(iconId, "icon id");
        if (!ValidIconIds.Contains(iconId))
        {
            throw new ArgumentException($"Unknown Heroicons editor icon id '{iconId}'.");
        }
    }

    private static void ValidateEnum<TEnum>(TEnum value, string label)
        where TEnum : struct, Enum
    {
        if (!EnumGuards.IsDefined(value))
        {
            throw new ArgumentException($"{label} value '{value}' is not defined.");
        }
    }

    internal static void RequireId(string value, string label)
    {
        if (string.IsNullOrWhiteSpace(value))
        {
            throw new ArgumentException($"{label} must not be empty.");
        }

        if (value.Trim() != value)
        {
            throw new ArgumentException($"{label} must not contain leading or trailing whitespace.");
        }
    }

    // Hooks register after the old code has stopped, so a value the
    // declaration document cannot carry is refused here, where it fails only
    // the registration that made it.
    private static void RequireNotNull(string? value, string label)
    {
        if (value is null)
        {
            throw new ArgumentException($"{label} must not be null.");
        }
    }

    internal static void RequireText(string value, string label)
    {
        if (string.IsNullOrWhiteSpace(value))
        {
            throw new ArgumentException($"{label} must not be empty.");
        }
    }

    private static void RequirePath(string path, string label)
    {
        RequireId(path, label);
        if (EditorDeclarationValidation.HasEmptyPathSegment(path))
        {
            throw new ArgumentException($"{label} must not contain empty path segments.");
        }
    }

    private static bool Contains(string haystack, string needle) =>
        haystack.Contains(needle, StringComparison.OrdinalIgnoreCase);

    // The editor Console gets the failure with its stack trace; the caller's
    // response carries its message.
    private static void InvokeAction<T>(Action<T> action, T value, string label)
    {
        try
        {
            action(value);
        }
        catch (EditorHostException ex)
        {
            EditorReports.Error($"Acacia editor {label} failed: {ex}");
            throw new EditorHostException(ex.Kind, $"{label} failed: {ex.Message}", ex);
        }
        catch (EditorBridgeUnavailableException ex)
        {
            EditorReports.Error($"Acacia editor {label} failed: {ex}");
            throw new EditorBridgeUnavailableException($"{label} failed: {ex.Message}");
        }
        catch (Exception ex)
        {
            EditorReports.Error($"Acacia editor {label} failed: {ex}");
            throw new InvalidOperationException($"{label} failed: {ex.Message}", ex);
        }
    }

    private static string RequiredString(EditorHostRequest request, string name) =>
        request.RequiredArgument<string>(name);

    private static ArgumentException Duplicate(string kind, string id) =>
        new($"A {kind} is already registered with id '{id}'.");

    private sealed record CommandRegistration(CommandDescriptor Descriptor, Action<CommandContext> Handler);

    private sealed record AssetActionRegistration(AssetActionDescriptor Descriptor, Action<AssetActionContext> Handler);

    private sealed record AssetPreviewProviderRegistration(
        AssetPreviewProviderDescriptor Descriptor,
        AssetPreviewProvider Provider
    );

    private static class EmptyArguments
    {
        internal static readonly IReadOnlyDictionary<string, string> Value = new Dictionary<string, string>();
    }
}
