using Acacia.Editor.Windows;

namespace Acacia.Editor;

internal sealed class ManagedEditorWindowHost
{
    private readonly Dictionary<string, ManagedWindowRegistration> registrations = new(StringComparer.Ordinal);
    private readonly Dictionary<string, EditorWindow> openWindows = new(StringComparer.Ordinal);

    public bool TryDispatch(EditorHostRequest request, out EditorHostResponse response)
    {
        try
        {
            response = request.Api switch
            {
                EditorRoutes.WINDOWS_EDITOR_WINDOW_REGISTRY_REGISTER => Register(request),
                EditorRoutes.WINDOWS_EDITOR_WINDOW_REGISTRY_GET_REGISTERED_WINDOWS => EditorHostResponse.Success(GetRegisteredWindows()),
                EditorRoutes.WINDOWS_EDITOR_WINDOW_REGISTRY_OPEN => Open(request),
                EditorRoutes.WINDOWS_EDITOR_WINDOW_REGISTRY_CLOSE => Close(request),
                EditorRoutes.WINDOWS_EDITOR_WINDOW_CLOSE => CloseInstance(request),
                EditorRoutes.WINDOWS_EDITOR_WINDOW_REGISTRY_GET_OPEN_WINDOWS => EditorHostResponse.Success(GetOpenWindows()),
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

        return request.Api is EditorRoutes.WINDOWS_EDITOR_WINDOW_REGISTRY_REGISTER
            or EditorRoutes.WINDOWS_EDITOR_WINDOW_REGISTRY_GET_REGISTERED_WINDOWS
            or EditorRoutes.WINDOWS_EDITOR_WINDOW_REGISTRY_OPEN
            or EditorRoutes.WINDOWS_EDITOR_WINDOW_REGISTRY_CLOSE
            or EditorRoutes.WINDOWS_EDITOR_WINDOW_CLOSE
            or EditorRoutes.WINDOWS_EDITOR_WINDOW_REGISTRY_GET_OPEN_WINDOWS;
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

        if (string.IsNullOrWhiteSpace(descriptor.Title))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.InvalidArguments,
                $"Editor window '{descriptor.Id}' must have a title.");
        }

        if (descriptor.Category is null)
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.InvalidArguments,
                $"Editor window '{descriptor.Id}' must have a category.");
        }

        if (!Enum.IsDefined(descriptor.DefaultDockArea))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.InvalidArguments,
                $"Editor window '{descriptor.Id}' has an unknown dock area {(int)descriptor.DefaultDockArea}.");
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

    /// <summary>The open window with <paramref name="id"/>, or null.</summary>
    internal EditorWindow? OpenWindow(string id) => openWindows.GetValueOrDefault(id);

    /// <summary>The ids of the windows registered with type <paramref name="windowType"/>.</summary>
    internal IEnumerable<string> WindowIds(Type windowType) =>
        registrations
            .Where(entry => entry.Value.WindowType == windowType)
            .Select(entry => entry.Key)
            .OrderBy(id => id, StringComparer.Ordinal);

    /// <summary>
    /// Close every open window for a reload or shutdown, in id order, and hand
    /// back the closed instances so their fields can be captured.
    /// </summary>
    internal IReadOnlyList<KeyValuePair<string, EditorWindow>> CloseAll()
    {
        var closed = openWindows.OrderBy(entry => entry.Key, StringComparer.Ordinal).ToArray();
        openWindows.Clear();
        foreach (var (id, window) in closed)
        {
            try
            {
                window.OnDisable();
            }
            catch (Exception error)
            {
                EditorReports.Error($"Acacia editor window '{id}' failed to disable: {error}");
            }
        }

        return closed;
    }

    /// <summary>
    /// Reopen a window that was open before a reload. A restored instance of
    /// the registered type is shown as is; otherwise the factory makes a new
    /// one. A window no longer registered stays closed.
    /// </summary>
    internal void Reopen(string id, EditorWindow? restored)
    {
        if (openWindows.ContainsKey(id) || !registrations.TryGetValue(id, out var registration))
        {
            return;
        }

        Show(id, registration.WindowType.IsInstanceOfType(restored) ? restored! : CreateWindow(registration));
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

        Show(id, CreateWindow(registration));
        return EditorHostResponse.Success();
    }

    // Enable the window, then build its UI unless OnEnable closed it. A
    // failure closes it again and is reported to the caller.
    private void Show(string id, EditorWindow window)
    {
        openWindows[id] = window;
        try
        {
            window.OnEnable();
            if (openWindows.TryGetValue(id, out var current) && ReferenceEquals(current, window))
                window.CreateGUI();
        }
        catch (Exception error)
        {
            if (openWindows.TryGetValue(id, out var current) && ReferenceEquals(current, window))
            {
                openWindows.Remove(id);
                try { window.OnDisable(); }
                catch (Exception cleanup) { EditorReports.Error("Acacia editor window cleanup failed: " + cleanup); }
            }
            throw new InvalidOperationException($"Editor window '{id}' failed to open: {error.Message}", error);
        }
    }

    private EditorHostResponse CloseInstance(EditorHostRequest request)
    {
        var window = RequiredArgument<EditorWindow>(request, "window");
        var id = openWindows.FirstOrDefault(entry => ReferenceEquals(entry.Value, window)).Key;
        if (id is not null && openWindows.Remove(id))
            window.OnDisable();
        return EditorHostResponse.Success();
    }

    private EditorHostResponse Close(EditorHostRequest request)
    {
        var id = RequiredArgument<string>(request, "id");
        if (!openWindows.Remove(id, out var window))
        {
            return EditorHostResponse.Success();
        }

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
