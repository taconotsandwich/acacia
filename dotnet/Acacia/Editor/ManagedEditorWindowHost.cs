using Acacia.Editor.Windows;
using Acacia.Engine.UI;

namespace Acacia.Editor;

internal sealed partial class ManagedEditorWindowHost
{
    private static long nextInstance;
    private static long nextCloseRequest;
    private readonly Dictionary<string, ManagedWindowRegistration> registrations = new(StringComparer.Ordinal);
    private readonly Dictionary<string, OpenWindowState> openWindows = new(StringComparer.Ordinal);
    private readonly Dictionary<string, ClosedEditorWindow> retirementWindows = new(StringComparer.Ordinal);
    private readonly Dictionary<Type, bool> updateOverrides = new();
    private string? focusedWindow;
    private bool retiring;

    internal void BeginRetirement()
    {
        retiring = true;
        retirementWindows.Clear();
    }

    public bool TryDispatch(EditorHostRequest request, out EditorHostResponse response)
    {
        try
        {
            response = request.Api switch
            {
                EditorRoutes.WINDOWS_EDITOR_WINDOW_REGISTRY_REGISTER => Register(request),
                EditorRoutes.WINDOWS_EDITOR_WINDOW_REGISTRY_GET_REGISTERED_WINDOWS => EditorHostResponse.Success(GetRegisteredWindows()),
                EditorRoutes.WINDOWS_EDITOR_WINDOWS_OPEN => OpenType(request, createNew: false),
                EditorRoutes.WINDOWS_EDITOR_WINDOWS_OPEN_NEW => OpenType(request, createNew: true),
                EditorRoutes.WINDOWS_EDITOR_WINDOWS_TRY_FIND => EditorHostResponse.Success(Find(RequiredArgument<Type>(request, "windowType"))),
                EditorRoutes.WINDOWS_EDITOR_WINDOW_REGISTRY_CLOSE => Close(request),
                EditorRoutes.WINDOWS_EDITOR_WINDOW_CLOSE => CloseInstance(request),
                EditorRoutes.WINDOWS_EDITOR_WINDOW_REPAINT => Repaint(request),
                EditorRoutes.WINDOWS_EDITOR_WINDOW_REGISTRY_GET_OPEN_WINDOWS => EditorHostResponse.Success(GetOpenWindows()),
                _ => EditorHostResponse.Failure(EditorHostErrorKind.MissingRoute,
                    $"Editor window host does not handle route '{request.Api}'."),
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
            or EditorRoutes.WINDOWS_EDITOR_WINDOWS_OPEN
            or EditorRoutes.WINDOWS_EDITOR_WINDOWS_OPEN_NEW
            or EditorRoutes.WINDOWS_EDITOR_WINDOWS_TRY_FIND
            or EditorRoutes.WINDOWS_EDITOR_WINDOW_REGISTRY_CLOSE
            or EditorRoutes.WINDOWS_EDITOR_WINDOW_CLOSE
            or EditorRoutes.WINDOWS_EDITOR_WINDOW_REPAINT
            or EditorRoutes.WINDOWS_EDITOR_WINDOW_REGISTRY_GET_OPEN_WINDOWS;
    }

    /// <summary>What each open window presents: its document and how many repaints it asked for.</summary>
    public IReadOnlyDictionary<string, EditorWindowContent> GetOpenWindowContents() =>
        openWindows
            .OrderBy(entry => entry.Key, StringComparer.Ordinal)
            .ToDictionary(
                entry => entry.Key,
                entry => new EditorWindowContent(entry.Value.DeclarationId, entry.Value.Gui.DocumentPath, entry.Value.Repaints, entry.Value.Instance),
                StringComparer.Ordinal);

    internal EditorWindowSnapshot Snapshot() => new(
        GetRegisteredWindows().Select(descriptor => new EditorWindowDeclaration(
            descriptor.Id, descriptor.Title, descriptor.Category,
            descriptor.DefaultDockArea.ToString(), descriptor.Instances.ToString(), descriptor.Opens ?? [])).ToArray(),
        GetOpenWindowContents(),
        openWindows.Values.Select(open => open.PendingClose).OfType<EditorWindowClosePrompt>()
            .OrderBy(prompt => prompt.Request).ToArray());

    /// <summary>Runs the open window's handlers for <paramref name="action"/>; false when the window is not open.</summary>
    public bool DispatchAction(string id, UiActionEvent action)
    {
        if (!openWindows.TryGetValue(id, out var open))
        {
            return false;
        }

        open.Gui.Dispatch(action);
        return true;
    }

    internal void Present(IReadOnlyDictionary<string, ulong> canvases)
    {
        foreach (var (id, canvas) in canvases)
        {
            if (!openWindows.TryGetValue(id, out var open))
                continue;
            try
            {
                if (open.Canvas != canvas)
                {
                    open.Canvas = canvas;
                    open.Cursor = null;
                    open.Gui.Present(new UiPresentation(new Acacia.Engine.EntityRef(new Acacia.Engine.Entity { Bits = canvas })));
                }
                var actions = EditorActionReads.Unread(
                    open.Gui.Presentation.ReadActions,
                    open.Cursor,
                    failure => EditorReports.Error($"Acacia editor window '{id}': {failure}"));
                open.Cursor = actions.NextCursor;
                foreach (var action in actions.Events)
                {
                    if (!openWindows.TryGetValue(id, out var current) || !ReferenceEquals(current, open))
                        break;
                    open.Gui.Dispatch(action);
                }
            }
            catch (Exception error)
            {
                EditorReports.Error($"Acacia editor window '{id}' presentation failed: {error}");
            }
        }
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
        var factory = RequiredArgument<Func<EditorWindow>>(request, "factory");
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

        if (!Enum.IsDefined(descriptor.Instances))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.InvalidArguments,
                $"Editor window '{descriptor.Id}' has an unknown instance policy {(int)descriptor.Instances}.");
        }

        if (registrations.ContainsKey(descriptor.Id))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.InvalidArguments,
                $"An editor window is already registered with id '{descriptor.Id}'.");
        }

        registrations[descriptor.Id] = new ManagedWindowRegistration(windowType, descriptor, factory);
        NormalizeInitialization(registrations[descriptor.Id]);
        return EditorHostResponse.Success();
    }

    /// <summary>The open window with <paramref name="id"/>, or null.</summary>
    internal EditorWindow? OpenWindow(string id) => openWindows.GetValueOrDefault(id)?.Window;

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
    internal IReadOnlyList<ClosedEditorWindow> CloseAll()
    {
        var closed = openWindows.OrderBy(entry => entry.Key, StringComparer.Ordinal)
            .Select(entry => new ClosedEditorWindow(entry.Key, entry.Value.DeclarationId, entry.Value.Window)).ToArray();
        foreach (var entry in closed) retirementWindows[entry.Id] = entry;
        var captured = retirementWindows.Values.OrderBy(entry => entry.Id, StringComparer.Ordinal).ToArray();
        retirementWindows.Clear();
        var enabled = openWindows.Values.Where(open => open.Enabled).Select(open => open.Window)
            .ToHashSet(ReferenceEqualityComparer.Instance);
        openWindows.Clear();
        updateOverrides.Clear();
        focusedWindow = null;
        foreach (var (id, _, window) in closed)
        {
            if (!enabled.Contains(window)) continue;
            try
            {
                window.OnDisable();
            }
            catch (Exception error)
            {
                EditorReports.Error($"Acacia editor window '{id}' failed to disable: {error}");
            }
        }

        return captured;
    }

    /// <summary>
    /// Reopen a window that was open before a reload. A restored instance of
    /// the registered type is shown as is; otherwise the factory makes a new
    /// one. A window no longer registered stays closed.
    /// </summary>
    internal void Reopen(string id, string declarationId, EditorWindow? restored)
    {
        if (!registrations.TryGetValue(declarationId, out var registration))
        {
            return;
        }
        if (initializing && (closedDuringInitialization.Contains(id) ||
            (registration.Descriptor.Instances == EditorWindowInstances.Single && closedDuringInitialization.Contains(declarationId))))
            return;
        if (registration.Descriptor.Instances == EditorWindowInstances.Single)
        {
            if (openWindows.Values.Any(open => open.DeclarationId == declarationId))
                return;
            id = declarationId;
        }
        if (openWindows.ContainsKey(id))
            return;

        Show(id, declarationId, registration.WindowType.IsInstanceOfType(restored) ? restored! : CreateWindow(registration));
    }

    internal EditorWindow OpenById(string id)
    {
        if (openWindows.TryGetValue(id, out var open))
        {
            return RecordInitializationOpen(open.Window);
        }

        if (!registrations.TryGetValue(id, out var registration))
        {
            throw new ArgumentException($"No editor window is registered with id '{id}'.");
        }

        var window = CreateWindow(registration);
        Show(id, id, window);
        return RecordInitializationOpen(window);
    }

    private EditorWindow? Find(Type windowType) =>
        openWindows.Values
            .Where(open => registrations.TryGetValue(open.DeclarationId, out var registration) && registration.WindowType == windowType)
            .MinBy(open => open.Instance)?.Window;

    private EditorHostResponse OpenType(EditorHostRequest request, bool createNew)
    {
        var type = RequiredArgument<Type>(request, "windowType");
        var existing = Find(type);
        if (!createNew && existing is not null)
            return EditorHostResponse.Success(RecordInitializationOpen(existing));
        var matching = registrations.Values.Where(entry => entry.WindowType == type).ToArray();
        if (matching.Length != 1)
            throw new InvalidOperationException($"Editor window type '{type.FullName}' must have exactly one registration; found {matching.Length}.");
        var registration = matching[0];
        if (existing is not null && registration.Descriptor.Instances == EditorWindowInstances.Single)
            throw new InvalidOperationException($"Editor window '{registration.Descriptor.Id}' allows only one open instance.");

        var id = registration.Descriptor.Id;
        if (openWindows.ContainsKey(id))
        {
            do { id = registration.Descriptor.Id + ":" + Guid.NewGuid().ToString("N"); }
            while (openWindows.ContainsKey(id) || registrations.ContainsKey(id));
        }
        var window = CreateWindow(registration);
        Show(id, registration.Descriptor.Id, window);
        return EditorHostResponse.Success(RecordInitializationOpen(window));
    }

    // Enable the window, then build its UI unless OnEnable closed it. A
    // failure closes it again and is reported to the caller.
    private void Show(string id, string declarationId, EditorWindow window)
    {
        var open = new OpenWindowState(declarationId, window, OverridesUpdate(window.GetType()));
        openWindows[id] = open;
        if (!initializing) Enable(id, open);
    }

    private void Enable(string id, OpenWindowState open)
    {
        var window = open.Window;
        open.Enabled = true;
        try
        {
            window.OnEnable();
            if (openWindows.TryGetValue(id, out var current) && ReferenceEquals(current, open))
                window.BuildGUI(open.Gui);
        }
        catch (Exception error)
        {
            if (openWindows.TryGetValue(id, out var current) && ReferenceEquals(current, open))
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
        var id = openWindows.FirstOrDefault(entry => ReferenceEquals(entry.Value.Window, window)).Key;
        if (id is not null)
            RequestClose(id);
        return EditorHostResponse.Success();
    }

    private EditorHostResponse Repaint(EditorHostRequest request)
    {
        var window = RequiredArgument<EditorWindow>(request, "window");
        foreach (var open in openWindows.Values)
        {
            if (ReferenceEquals(open.Window, window))
                open.Repaints++;
        }
        return EditorHostResponse.Success();
    }

    private EditorHostResponse Close(EditorHostRequest request)
    {
        var id = RequiredArgument<string>(request, "id");
        RequestClose(id);
        return EditorHostResponse.Success();
    }

    private void RequestClose(string id)
    {
        if (!openWindows.TryGetValue(id, out var open))
            return;
        if (retiring)
        {
            CloseOpen(id, userClose: false);
            return;
        }
        if (open.PendingClose is not null)
            return;
        if (!open.Window.HasUnsavedChanges)
        {
            CloseOpen(id);
            return;
        }
        var title = string.IsNullOrWhiteSpace(open.Window.Title)
            ? registrations[open.DeclarationId].Descriptor.Title
            : open.Window.Title;
        var message = open.Window.CloseMessage;
        open.PendingClose = new EditorWindowClosePrompt(id, open.Instance,
            (ulong)Interlocked.Increment(ref nextCloseRequest), title,
            string.IsNullOrWhiteSpace(message) ? "Save your changes before closing?" : message);
    }

    internal void CompleteClose(string id, ulong instance, ulong request, string decision)
    {
        if (decision is not ("save" or "discard" or "cancel"))
            throw new ArgumentException($"Unknown window close decision '{decision}'.");
        if (retiring || !openWindows.TryGetValue(id, out var open) || open.Instance != instance || open.PendingClose?.Request != request)
            return;
        if (decision == "cancel")
        {
            open.PendingClose = null;
            return;
        }
        try
        {
            if (decision == "save") open.Window.Save();
            else open.Window.Discard();
        }
        catch
        {
            open.Window.MarkUnsaved();
            throw;
        }
        finally
        {
            open.PendingClose = null;
        }
        if (openWindows.TryGetValue(id, out var current) && ReferenceEquals(open, current))
            CloseOpen(id);
    }

    internal void Retire(string id) => CloseOpen(id, userClose: false);

    private void CloseOpen(string id, bool userClose = true)
    {
        if (!openWindows.Remove(id, out var open))
            return;
        if (retiring) retirementWindows[id] = new ClosedEditorWindow(id, open.DeclarationId, open.Window);
        if (initializing) closedDuringInitialization.Add(id);
        if (focusedWindow == id)
        {
            focusedWindow = null;
            RunCallback(id, open.Window, window => window.OnLostFocus());
        }
        if (open.Visible)
            RunCallback(id, open.Window, window => window.BecameInvisible());
        if (open.Enabled) RunCallback(id, open.Window, window => window.OnDisable());
        if (userClose)
            RunCallback(id, open.Window, window => window.Closed());
    }

    private static EditorWindow CreateWindow(ManagedWindowRegistration registration)
    {
        EditorWindow? value;
        try { value = registration.Factory(); }
        catch (Exception error)
        {
            throw new InvalidOperationException($"Editor window factory for '{registration.Descriptor.Id}' failed: {error.Message}", error);
        }
        if (value is EditorWindow window && registration.WindowType.IsInstanceOfType(window))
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

    private sealed class OpenWindowState(string declarationId, EditorWindow window, bool hasUpdate)
    {
        public bool Enabled { get; set; }
        public EditorWindowClosePrompt? PendingClose { get; set; }
        public bool HasUpdate { get; } = hasUpdate;
        public double? NextUpdate { get; set; }
        public bool Visible { get; set; }
        public string DeclarationId { get; } = declarationId;
        public ulong Instance { get; } = (ulong)Interlocked.Increment(ref nextInstance);
        public ulong Canvas { get; set; }

        /// <summary>Where the window stopped reading its canvas's actions; null before its first read.</summary>
        public UiActionCursor? Cursor { get; set; }
        public EditorWindow Window { get; } = window;

        public EditorGui Gui { get; } = new(window.Repaint);

        public ulong Repaints { get; set; }
    }

    private sealed record ManagedWindowRegistration(
        Type WindowType,
        EditorWindowDescriptor Descriptor,
        Func<EditorWindow> Factory);
}

/// <summary>The document an open editor window presents, and the number of repaints it requested.</summary>
internal sealed record EditorWindowContent(string DeclarationId, string? Document, ulong Repaints, ulong Instance);

internal sealed record ClosedEditorWindow(string Id, string DeclarationId, EditorWindow Window);

internal sealed record EditorWindowSnapshot(
    IReadOnlyList<EditorWindowDeclaration> Registered,
    IReadOnlyDictionary<string, EditorWindowContent> Open,
    IReadOnlyList<EditorWindowClosePrompt> ClosePrompts);

internal sealed record EditorWindowClosePrompt(string Id, ulong Instance, ulong Request, string Title, string Message);
