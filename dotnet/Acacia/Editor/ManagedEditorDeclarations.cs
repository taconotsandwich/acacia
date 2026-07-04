using Acacia.Editor.Authoring;
using Acacia.Editor.Assets;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor;

internal sealed class ManagedEditorDeclarationHost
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
    private const string OverlayCreateApi = "Acacia.Editor.Viewports.EditorOverlayRegistry.CreateOverlay";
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
                OverlayCreateApi => CreateOverlay(request),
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
            or OverlayCreateApi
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

    private EditorHostResponse RegisterPreviewProvider(EditorHostRequest request)
    {
        var providerType = RequiredArgument<Type>(request, "providerType");
        var factory = RequiredArgument<Delegate>(request, "factory");
        if (!typeof(AssetPreviewProvider).IsAssignableFrom(providerType))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.InvalidArguments,
                $"Preview provider type '{providerType.FullName}' does not inherit AssetPreviewProvider.");
        }

        var provider = CreateProvider(factory);
        var descriptor = provider.Descriptor;
        ValidatePreviewProviderDescriptor(descriptor);
        if (previewProviders.ContainsKey(descriptor.Id))
        {
            return Duplicate("asset preview provider", descriptor.Id);
        }

        previewProviders[descriptor.Id] = new AssetPreviewProviderRegistration(providerType, descriptor, factory);
        return EditorHostResponse.Success();
    }

    private IReadOnlyList<AssetPreviewProviderDescriptor> PreviewProviders() =>
        previewProviders.Values
            .Select(registration => registration.Descriptor)
            .OrderBy(provider => provider.Order)
            .ThenBy(provider => provider.Id, StringComparer.Ordinal)
            .ToArray();

    private EditorHostResponse RegisterOverlay(EditorHostRequest request)
    {
        var overlayType = RequiredArgument<Type>(request, "overlayType");
        var descriptor = RequiredArgument<EditorOverlayDescriptor>(request, "descriptor");
        var factory = RequiredArgument<Delegate>(request, "factory");
        if (!typeof(EditorOverlay).IsAssignableFrom(overlayType))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.InvalidArguments,
                $"Overlay type '{overlayType.FullName}' does not inherit EditorOverlay.");
        }

        ValidateOverlayDescriptor(descriptor);
        if (overlays.ContainsKey(descriptor.Id))
        {
            return Duplicate("editor overlay", descriptor.Id);
        }

        overlays[descriptor.Id] = new OverlayRegistration(overlayType, descriptor, factory);
        return EditorHostResponse.Success();
    }

    private IReadOnlyList<EditorOverlayDescriptor> Overlays() =>
        overlays.Values
            .Select(registration => registration.Descriptor)
            .OrderBy(overlay => overlay.Order)
            .ThenBy(overlay => overlay.Id, StringComparer.Ordinal)
            .ToArray();

    private EditorHostResponse CreateOverlay(EditorHostRequest request)
    {
        var id = RequiredString(request, "id");
        var context = RequiredArgument<WorldGuiContext>(request, "context");
        if (!overlays.TryGetValue(id, out var registration))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.MissingRoute,
                $"No editor overlay is registered with id '{id}'.");
        }

        var overlay = CreateOverlayInstance(registration.Factory, id);
        return EditorHostResponse.Success(overlay.CreateOverlay(context));
    }

    private EditorHostResponse RegisterGizmo(EditorHostRequest request)
    {
        var gizmoType = RequiredArgument<Type>(request, "gizmoType");
        var componentType = RequiredArgument<ComponentTypeRef>(request, "componentType");
        var factory = RequiredArgument<Delegate>(request, "factory");
        if (!typeof(EditorGizmo).IsAssignableFrom(gizmoType))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.InvalidArguments,
                $"Gizmo type '{gizmoType.FullName}' does not inherit EditorGizmo.");
        }

        ValidateComponent(componentType, "gizmo component type");
        if (gizmosByComponent.ContainsKey(componentType.StableId))
        {
            return Duplicate("editor gizmo component", componentType.StableId);
        }

        gizmosByComponent[componentType.StableId] = new GizmoRegistration(gizmoType, componentType, factory);
        return EditorHostResponse.Success();
    }

    private EditorHostResponse InvokeGizmoWorldGui(EditorHostRequest request)
    {
        var componentType = RequiredArgument<ComponentTypeRef>(request, "componentType");
        var context = RequiredArgument<WorldGuiContext>(request, "context");
        if (!gizmosByComponent.TryGetValue(componentType.StableId, out var registration))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.MissingRoute,
                $"No editor gizmo is registered for component '{componentType.StableId}'.");
        }

        CreateGizmo(registration.Factory, componentType.StableId).OnWorldGUI(context);
        return EditorHostResponse.Success();
    }

    private EditorHostResponse InvokeGizmoDraw(EditorHostRequest request)
    {
        var componentType = RequiredArgument<ComponentTypeRef>(request, "componentType");
        var viewport = RequiredArgument<Viewport>(request, "viewport");
        if (!gizmosByComponent.TryGetValue(componentType.StableId, out var registration))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.MissingRoute,
                $"No editor gizmo is registered for component '{componentType.StableId}'.");
        }

        CreateGizmo(registration.Factory, componentType.StableId).OnDrawGizmos(viewport);
        return EditorHostResponse.Success();
    }

    private static void ValidateCommand(CommandDescriptor descriptor)
    {
        RequireId(descriptor.Id, "command id");
        RequireText(descriptor.DisplayName, "command display name");
        RequireText(descriptor.Category, "command category");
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
        ValidateEnum(descriptor.Tool, "editor tool kind");
        ValidateDimensions(descriptor.Dimensions);
        ValidateIcon(descriptor.IconId);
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
    }

    private static void ValidateOverlayDescriptor(EditorOverlayDescriptor descriptor)
    {
        RequireId(descriptor.Id, "editor overlay id");
        RequireText(descriptor.Title, "editor overlay title");
        ValidateEnum(descriptor.Mode, "editor overlay mode");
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
            if (string.IsNullOrWhiteSpace(extension))
            {
                throw new ArgumentException("Asset extension entries must not be empty.");
            }

            if (!extension.StartsWith(".", StringComparison.Ordinal))
            {
                throw new ArgumentException($"Asset extension '{extension}' must start with '.'.");
            }
        }
    }

    private static void ValidateDimension(NodeDimension dimension) =>
        ValidateEnum(dimension, "node dimension");

    private static void ValidateDimensions(EditorTargetDimensions dimensions)
    {
        const EditorTargetDimensions Valid =
            EditorTargetDimensions.General | EditorTargetDimensions.D2 | EditorTargetDimensions.D3;
        if (dimensions == EditorTargetDimensions.None || (dimensions & ~Valid) != 0)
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
        if (!Enum.IsDefined(value))
        {
            throw new ArgumentException($"{label} value '{value}' is not defined.");
        }
    }

    private static void RequireId(string value, string label)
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

    private static void RequireText(string value, string label)
    {
        if (string.IsNullOrWhiteSpace(value))
        {
            throw new ArgumentException($"{label} must not be empty.");
        }
    }

    private static void RequirePath(string path, string label)
    {
        RequireId(path, label);
        if (path.Split('/').Any(segment => string.IsNullOrWhiteSpace(segment)))
        {
            throw new ArgumentException($"{label} must not contain empty path segments.");
        }
    }

    private static bool Contains(string haystack, string needle) =>
        haystack.Contains(needle, StringComparison.OrdinalIgnoreCase);

    private static AssetPreviewProvider CreateProvider(Delegate factory)
    {
        var value = factory.Method.Invoke(factory.Target, Array.Empty<object>());
        return value as AssetPreviewProvider
            ?? throw new InvalidOperationException(
                $"Asset preview provider factory returned {value?.GetType().FullName ?? "null"}.");
    }

    private static EditorOverlay CreateOverlayInstance(Delegate factory, string id)
    {
        var value = factory.Method.Invoke(factory.Target, Array.Empty<object>());
        return value as EditorOverlay
            ?? throw new InvalidOperationException(
                $"Editor overlay factory for '{id}' returned {value?.GetType().FullName ?? "null"}.");
    }

    private static EditorGizmo CreateGizmo(Delegate factory, string id)
    {
        var value = factory.Method.Invoke(factory.Target, Array.Empty<object>());
        return value as EditorGizmo
            ?? throw new InvalidOperationException(
                $"Editor gizmo factory for '{id}' returned {value?.GetType().FullName ?? "null"}.");
    }

    private static void InvokeAction<T>(Delegate action, T value, string label)
    {
        try
        {
            action.DynamicInvoke(value);
        }
        catch (Exception ex) when (ex is System.Reflection.TargetInvocationException)
        {
            throw new InvalidOperationException($"{label} failed: {ex.InnerException?.Message ?? ex.Message}");
        }
    }

    private static T RequiredArgument<T>(EditorHostRequest request, string name)
    {
        if (!request.Arguments.TryGetValue(name, out var value))
        {
            throw new ArgumentException($"Editor host route '{request.Api}' requires argument '{name}'.");
        }

        if (value is T typed)
        {
            return typed;
        }

        throw new ArgumentException(
            $"Editor host route '{request.Api}' expected argument '{name}' to be {typeof(T).FullName}.");
    }

    private static string RequiredString(EditorHostRequest request, string name) =>
        RequiredArgument<string>(request, name);

    private static EditorHostResponse Duplicate(string kind, string id) =>
        EditorHostResponse.Failure(
            EditorHostErrorKind.InvalidArguments,
            $"A {kind} is already registered with id '{id}'.");

    private sealed record CommandRegistration(CommandDescriptor Descriptor, Delegate Handler);

    private sealed record AssetActionRegistration(AssetActionDescriptor Descriptor, Delegate Handler);

    private sealed record AssetPreviewProviderRegistration(
        Type ProviderType,
        AssetPreviewProviderDescriptor Descriptor,
        Delegate Factory);

    private sealed record OverlayRegistration(
        Type OverlayType,
        EditorOverlayDescriptor Descriptor,
        Delegate Factory);

    private sealed record GizmoRegistration(
        Type GizmoType,
        ComponentTypeRef ComponentType,
        Delegate Factory);

    private static class EmptyArguments
    {
        internal static readonly IReadOnlyDictionary<string, string> Value =
            new Dictionary<string, string>();
    }
}
