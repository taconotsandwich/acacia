using Acacia.Editor.Authoring;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor;

internal sealed partial class ManagedEditorDeclarationHost
{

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

        previewProviders[descriptor.Id] = new AssetPreviewProviderRegistration(providerType, descriptor, provider);
        return EditorHostResponse.Success();
    }

    internal AssetPreviewProvider? PreviewProvider(string id) =>
        previewProviders.TryGetValue(id, out var registration) ? registration.Provider : null;

    private IReadOnlyList<AssetPreviewProviderDescriptor> PreviewProviders() =>
        previewProviders.Values
            .Select(registration => registration.Descriptor)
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
        if (BuiltinToolIds.Contains(descriptor.Id))
        {
            throw new ArgumentException(
                $"Editor tool id '{descriptor.Id}' is a built-in tool id; built-in tools are not declared.");
        }

        ValidateDimensions(descriptor.Dimensions);
        if (!descriptor.Engine || !Acacia.Shared.EditorToolIcon.IsBuiltin(descriptor.Icon))
            ValidateProjectAssetPath(descriptor.Icon, "editor tool icon");
        if (descriptor.ComponentTarget is not null)
        {
            RequireText(descriptor.ComponentTarget, "editor tool component target");
        }
    }

    private static readonly string[] BuiltinToolIds =
    {
        ViewportTool.Select.Id,
        ViewportTool.Move.Id,
        ViewportTool.Rotate.Id,
        ViewportTool.Scale.Id,
    };

    /// <summary>
    /// Requires <paramref name="path"/> to be a project asset path
    /// (<c>assets/</c> then one or more segments, forward slashes, no
    /// <c>.</c> or <c>..</c>), as a script icon is given. Whether the asset
    /// exists is checked when the editor loads the declarations.
    /// </summary>
    private static void ValidateProjectAssetPath(string path, string label)
    {
        RequireText(path, label);
        string? reason = null;
        if (path.Any(c => (char.IsWhiteSpace(c) && c != ' ') || char.IsControl(c)) || path.Trim() != path)
        {
            reason = "it has padding or control characters";
        }
        else if (path.Contains('\\'))
        {
            reason = "it must use forward slashes";
        }
        else if (!path.StartsWith("assets/", StringComparison.Ordinal))
        {
            reason = "it must start with assets/";
        }
        else if (path.Substring("assets/".Length).Split('/')
            .Any(segment => segment.Length == 0 || segment == "." || segment == ".."))
        {
            reason = "it must name a file without empty, . or .. segments";
        }

        if (reason != null)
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
        AssetPreviewProvider Provider);

    private static class EmptyArguments
    {
        internal static readonly IReadOnlyDictionary<string, string> Value =
            new Dictionary<string, string>();
    }
}
