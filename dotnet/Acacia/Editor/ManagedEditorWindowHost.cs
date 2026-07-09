using Acacia.Editor.Windows;

namespace Acacia.Editor;

internal sealed class ManagedEditorWindowHost
{
    private const string RegisterApi = "Acacia.Editor.Windows.EditorWindowRegistry.Register";
    private const string GetRegisteredWindowsApi = "Acacia.Editor.Windows.EditorWindowRegistry.GetRegisteredWindows";
    private const string OpenApi = "Acacia.Editor.Windows.EditorWindowRegistry.Open";
    private const string CloseApi = "Acacia.Editor.Windows.EditorWindowRegistry.Close";
    private const string GetOpenWindowsApi = "Acacia.Editor.Windows.EditorWindowRegistry.GetOpenWindows";

    private readonly Dictionary<string, ManagedWindowRegistration> registrations = new(StringComparer.Ordinal);
    private readonly Dictionary<string, EditorWindow> openWindows = new(StringComparer.Ordinal);

    public bool TryDispatch(EditorHostRequest request, out EditorHostResponse response)
    {
        try
        {
            response = request.Api switch
            {
                RegisterApi => Register(request),
                GetRegisteredWindowsApi => EditorHostResponse.Success(GetRegisteredWindows()),
                OpenApi => Open(request),
                CloseApi => Close(request),
                GetOpenWindowsApi => EditorHostResponse.Success(GetOpenWindows()),
                _ => EditorHostResponse.Success(),
            };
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

        return request.Api is RegisterApi
            or GetRegisteredWindowsApi
            or OpenApi
            or CloseApi
            or GetOpenWindowsApi;
    }

    private IReadOnlyList<EditorWindowDescriptor> GetRegisteredWindows() =>
        registrations
            .Values
            .Select(registration => registration.Descriptor)
            .OrderBy(descriptor => descriptor.Category, StringComparer.Ordinal)
            .ThenBy(descriptor => descriptor.Title, StringComparer.Ordinal)
            .ThenBy(descriptor => descriptor.Id, StringComparer.Ordinal)
            .ToArray();

    private IReadOnlyList<string> GetOpenWindows() =>
        openWindows.Keys.OrderBy(id => id, StringComparer.Ordinal).ToArray();

    private EditorHostResponse Register(EditorHostRequest request)
    {
        var windowType = RequiredArgument<Type>(request, "windowType");
        var descriptor = RequiredArgument<EditorWindowDescriptor>(request, "descriptor");
        var factory = RequiredArgument<Delegate>(request, "factory");
        if (!typeof(EditorWindow).IsAssignableFrom(windowType))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.InvalidArguments,
                $"Editor window type '{windowType.FullName}' does not inherit EditorWindow.");
        }

        if (string.IsNullOrWhiteSpace(descriptor.Id))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.InvalidArguments,
                "Editor window descriptor id must not be empty.");
        }

        if (registrations.ContainsKey(descriptor.Id))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.InvalidArguments,
                $"An editor window is already registered with id '{descriptor.Id}'.");
        }

        registrations[descriptor.Id] = new ManagedWindowRegistration(windowType, descriptor, factory);
        return EditorHostResponse.Success();
    }

    private EditorHostResponse Open(EditorHostRequest request)
    {
        var id = RequiredArgument<string>(request, "id");
        if (openWindows.ContainsKey(id))
        {
            return EditorHostResponse.Success();
        }

        if (!registrations.TryGetValue(id, out var registration))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.MissingRoute,
                $"No editor window is registered with id '{id}'.");
        }

        var window = CreateWindow(registration);
        openWindows[id] = window;
        window.OnEnable();
        window.CreateGUI();
        return EditorHostResponse.Success();
    }

    private EditorHostResponse Close(EditorHostRequest request)
    {
        var id = RequiredArgument<string>(request, "id");
        if (!openWindows.Remove(id, out var window))
        {
            return EditorHostResponse.Success();
        }

        window.Panel.Document.Root.DetachFromPanel();
        window.OnDisable();
        return EditorHostResponse.Success();
    }

    private static EditorWindow CreateWindow(ManagedWindowRegistration registration)
    {
        var value = registration.Factory.Method.Invoke(
            registration.Factory.Target,
            Array.Empty<object>());
        if (value is EditorWindow window)
        {
            return window;
        }

        throw new InvalidOperationException(
            $"Editor window factory for '{registration.Descriptor.Id}' returned {value?.GetType().FullName ?? "null"}.");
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

    private sealed record ManagedWindowRegistration(
        Type WindowType,
        EditorWindowDescriptor Descriptor,
        Delegate Factory);
}
