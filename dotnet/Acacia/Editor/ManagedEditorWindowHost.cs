using System.Globalization;
using Acacia.Editor.CompilerServices;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.UI;
using Acacia.Engine.Window;

namespace Acacia.Editor;

internal sealed partial class ManagedEditorWindowHost
{
    private static long _nextCloseRequest;
    private readonly Action _onWrite;
    private readonly Action _onDeclarationChanged;
    private readonly Action? _onWindowPresenceChanged;
    private readonly Dictionary<string, ManagedWindowRegistration> _registrations = new(StringComparer.Ordinal);
    private readonly Dictionary<string, OpenWindowState> _openWindows = new(StringComparer.Ordinal);
    private readonly Dictionary<string, ClosedEditorWindow> _retirementWindows = new(StringComparer.Ordinal);
    private readonly Dictionary<Type, bool> _updateOverrides = new();
    private string? _focusedWindow;
    private bool _hadOpenWindows;
    private bool _retiring;

    internal ManagedEditorWindowHost(
        Action onWrite,
        Action? onDeclarationChanged = null,
        Action? onWindowPresenceChanged = null
    )
    {
        _onWrite = onWrite ?? throw new ArgumentNullException(nameof(onWrite));
        _onDeclarationChanged = onDeclarationChanged ?? _onWrite;
        _onWindowPresenceChanged = onWindowPresenceChanged;
    }

    internal bool HasOpenWindows => _openWindows.Count > 0;

    private void NotifyWindowPresenceChanged()
    {
        var hasOpen = _openWindows.Count > 0;
        if (hasOpen == _hadOpenWindows)
            return;
        _hadOpenWindows = hasOpen;
        _onWindowPresenceChanged?.Invoke();
    }

    internal void BeginRetirement()
    {
        _retiring = true;
        _retirementWindows.Clear();
    }

    public bool TryDispatch(EditorHostRequest request, out EditorHostResponse response)
    {
        try
        {
            response = request.Api switch
            {
                RouteIds.EDITOR_WINDOW_WINDOW_REGISTRY_GET_REGISTERED_WINDOWS => EditorHostResponse.Success(
                    GetRegisteredWindows()
                ),
                RouteIds.EDITOR_WINDOW_WINDOWS_OPEN => OpenType(request, createNew: false),
                RouteIds.EDITOR_WINDOW_WINDOWS_OPEN_NEW => OpenType(request, createNew: true),
                RouteIds.EDITOR_WINDOW_WINDOWS_TRY_FIND => EditorHostResponse.Success(
                    Find(request.RequiredArgument<Type>("windowType"))
                ),
                RouteIds.EDITOR_WINDOW_WINDOW_REGISTRY_CLOSE => Close(request),
                RouteIds.EDITOR_WINDOW_WINDOWS_CLOSE => CloseInstance(request),
                RouteIds.EDITOR_WINDOW_WINDOWS_REPAINT => Repaint(request),
                RouteIds.EDITOR_WINDOW_WINDOW_REGISTRY_GET_OPEN_WINDOWS => EditorHostResponse.Success(GetOpenWindows()),
                _ => EditorHostResponse.Failure(
                    EditorHostErrorKind.MissingRoute,
                    $"Editor window host does not handle route '{request.Api}'."
                ),
            };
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
            is RouteIds.EDITOR_WINDOW_WINDOW_REGISTRY_GET_REGISTERED_WINDOWS
                or RouteIds.EDITOR_WINDOW_WINDOWS_OPEN
                or RouteIds.EDITOR_WINDOW_WINDOWS_OPEN_NEW
                or RouteIds.EDITOR_WINDOW_WINDOWS_TRY_FIND
                or RouteIds.EDITOR_WINDOW_WINDOW_REGISTRY_CLOSE
                or RouteIds.EDITOR_WINDOW_WINDOWS_CLOSE
                or RouteIds.EDITOR_WINDOW_WINDOWS_REPAINT
                or RouteIds.EDITOR_WINDOW_WINDOW_REGISTRY_GET_OPEN_WINDOWS;

    /// <summary>What each open window presents: document, repaint count, title and size bounds.</summary>
    public IReadOnlyDictionary<string, EditorWindowContent> GetOpenWindowContents() =>
        _openWindows
            .OrderBy(entry => entry.Key, StringComparer.Ordinal)
            .ToDictionary(
                entry => entry.Key,
                entry =>
                {
                    EditorWindow window = entry.Value.Window;
                    return new EditorWindowContent(
                        entry.Value.DeclarationId,
                        entry.Value.Gui.DocumentPath,
                        entry.Value.Repaints,
                        entry.Value.Instance,
                        window.Title,
                        SanitizeMinSize(window.MinSize),
                        SanitizeMaxSize(window.MaxSize)
                    );
                },
                StringComparer.Ordinal
            );

    private static float[]? SanitizeMinSize(System.Numerics.Vector2 minSize) =>
        float.IsFinite(minSize.X) && float.IsFinite(minSize.Y) && (minSize.X > 0.0f || minSize.Y > 0.0f)
            ? new[] { MathF.Max(0.0f, minSize.X), MathF.Max(0.0f, minSize.Y) }
            : null;

    private static float?[]? SanitizeMaxSize(System.Numerics.Vector2 maxSize)
    {
        float? width = float.IsFinite(maxSize.X) && maxSize.X > 0.0f ? maxSize.X : null;
        float? height = float.IsFinite(maxSize.Y) && maxSize.Y > 0.0f ? maxSize.Y : null;
        return width is null && height is null ? null : new[] { width, height };
    }

    internal EditorWindowSnapshot Snapshot(ulong declarationRevision = 0) =>
        new(
            GetRegisteredWindows()
                .Select(descriptor => new EditorWindowDeclaration(
                    descriptor.Id,
                    descriptor.DisplayName,
                    descriptor.Category,
                    descriptor.DefaultDockArea.ToString(),
                    descriptor.Instances.ToString(),
                    descriptor.Opens ?? []
                ))
                .ToArray(),
            GetOpenWindowContents(),
            _openWindows
                .Values.Select(open => open.PendingClose)
                .OfType<EditorWindowClosePrompt>()
                .OrderBy(prompt => prompt.Request)
                .ToArray(),
            declarationRevision
        );

    /// <summary>
    /// Runs the open window's handlers for <paramref name="uiEvent"/>; false when the window is not open.
    /// </summary>
    public bool DispatchAction(string id, UIEvent uiEvent)
    {
        if (!_openWindows.TryGetValue(id, out var open))
        {
            return false;
        }

        using (EditorSessionContext.Running(open.Callback))
            open.Gui.Dispatch(uiEvent, Owner(id, open));
        return true;
    }

    private static string Owner(string id, OpenWindowState open) =>
        EditorSurfaceSession.Owner($"Acacia editor window '{id}'", open.Window.GetType());

    internal void Present(
        IReadOnlyDictionary<string, ulong> canvases,
        IReadOnlyDictionary<string, WireUIEvent[]>? events,
        IReadOnlyDictionary<string, ulong> instances
    )
    {
        ArgumentNullException.ThrowIfNull(canvases);
        ArgumentNullException.ThrowIfNull(instances);
        foreach (var (id, open) in _openWindows.ToArray())
        {
            if (!_openWindows.TryGetValue(id, out var current) || !ReferenceEquals(current, open))
                continue;
            if (!canvases.TryGetValue(id, out var canvas))
            {
                open.Session.Unmount();
                continue;
            }
            string key = canvas.ToString(CultureInfo.InvariantCulture);
            WireUIEvent[]? canvasEvents = null;
            events?.TryGetValue(key, out canvasEvents);
            ulong documentInstance = 0;
            instances.TryGetValue(key, out documentInstance);
            using var callback = EditorSessionContext.Running(open.Callback);
            open.Session.PresentAndDispatch(
                canvas,
                canvasEvents,
                Owner(id, open),
                () => _openWindows.TryGetValue(id, out var latest) && ReferenceEquals(latest, open),
                documentInstance
            );
        }
    }

    private IReadOnlyList<EditorWindowDescriptor> GetRegisteredWindows() =>
        _registrations
            .Values.Select(registration => registration.Descriptor)
            .OrderBy(descriptor => descriptor.Category, StringComparer.Ordinal)
            .ThenBy(descriptor => descriptor.DisplayName, StringComparer.Ordinal)
            .ThenBy(descriptor => descriptor.Id, StringComparer.Ordinal)
            .ToArray();

    private IReadOnlyList<string> GetOpenWindows() =>
        _openWindows.Keys.OrderBy(id => id, StringComparer.Ordinal).ToArray();

    internal IDisposable Register(Type windowType, EditorWindowDescriptor descriptor, Func<EditorWindow> factory)
    {
        ArgumentNullException.ThrowIfNull(windowType);
        ArgumentNullException.ThrowIfNull(descriptor);
        ArgumentNullException.ThrowIfNull(factory);
        if (!typeof(EditorWindow).IsAssignableFrom(windowType))
        {
            throw new ArgumentException($"Editor window type '{windowType.FullName}' does not inherit EditorWindow.");
        }

        if (string.IsNullOrWhiteSpace(descriptor.Id))
        {
            throw new ArgumentException("Editor window descriptor id must not be empty.");
        }

        if (string.IsNullOrWhiteSpace(descriptor.DisplayName))
        {
            throw new ArgumentException($"Editor window '{descriptor.Id}' must have a title.");
        }

        if (descriptor.Category is null)
        {
            throw new ArgumentException($"Editor window '{descriptor.Id}' must have a category.");
        }

        if (!EnumGuards.IsDefined(descriptor.DefaultDockArea))
        {
            throw new ArgumentException(
                $"Editor window '{descriptor.Id}' has an unknown dock area {(int)descriptor.DefaultDockArea}."
            );
        }

        if (!EnumGuards.IsDefined(descriptor.Instances))
        {
            throw new ArgumentException(
                $"Editor window '{descriptor.Id}' has an unknown instance policy {(int)descriptor.Instances}."
            );
        }

        if (_registrations.ContainsKey(descriptor.Id))
        {
            throw new ArgumentException($"An editor window is already registered with id '{descriptor.Id}'.");
        }

        var registration = new ManagedWindowRegistration(windowType, descriptor, factory);
        _registrations[descriptor.Id] = registration;
        NormalizeInitialization(registration);
        _onDeclarationChanged();
        return new EditorRegistrationHandle(() => Unregister(descriptor.Id, registration));
    }

    private void Unregister(string id, ManagedWindowRegistration registration)
    {
        if (!_registrations.TryGetValue(id, out var current) || !ReferenceEquals(current, registration))
        {
            return;
        }

        foreach (
            var openId in _openWindows
                .Where(entry => entry.Value.DeclarationId == id)
                .Select(entry => entry.Key)
                .ToArray()
        )
        {
            CloseOpen(openId, userClose: false);
        }

        _registrations.Remove(id);
        _onDeclarationChanged();
    }

    /// <summary>The open window with <paramref name="id"/>, or null.</summary>
    internal EditorWindow? OpenWindow(string id) => _openWindows.GetValueOrDefault(id)?.Window;

    /// <summary>The id <paramref name="window"/> is open under, or null when it is not open.</summary>
    internal string? OpenId(EditorWindow window) =>
        _openWindows.FirstOrDefault(entry => ReferenceEquals(entry.Value.Window, window)).Key;

    /// <summary>The registered window type with the full name <paramref name="fullName"/>, or null.</summary>
    internal Type? RegisteredType(string fullName) =>
        _registrations
            .Values.Select(registration => registration.WindowType)
            .FirstOrDefault(type => type.FullName == fullName);

    /// <summary>The ids of the windows registered with type <paramref name="windowType"/>.</summary>
    internal IEnumerable<string> WindowIds(Type windowType) =>
        _registrations
            .Where(entry => entry.Value.WindowType == windowType)
            .Select(entry => entry.Key)
            .OrderBy(id => id, StringComparer.Ordinal);

    /// <summary>
    /// Close every open window for a reload or shutdown, in id order, and hand
    /// back the closed instances so their fields can be captured.
    /// </summary>
    internal IReadOnlyList<ClosedEditorWindow> CloseAll()
    {
        var closed = _openWindows
            .OrderBy(entry => entry.Key, StringComparer.Ordinal)
            .Select(entry => new ClosedEditorWindow(entry.Key, entry.Value.DeclarationId, entry.Value.Window))
            .ToArray();
        foreach (var entry in closed)
            _retirementWindows[entry.Id] = entry;
        var captured = _retirementWindows.Values.OrderBy(entry => entry.Id, StringComparer.Ordinal).ToArray();
        _retirementWindows.Clear();
        var enabled = _openWindows
            .Values.Where(open => open.Enabled)
            .Select(open => open.Window)
            .ToHashSet(ReferenceEqualityComparer.Instance);
        _openWindows.Clear();
        NotifyWindowPresenceChanged();
        _updateOverrides.Clear();
        _focusedWindow = null;
        foreach (var (id, _, window) in closed)
        {
            window.BindWriteNotification(null);
            if (!enabled.Contains(window))
                continue;
            using var callback = EditorSessionContext.Running(CallbackName(window));
            try
            {
                window.CallDisable();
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
        if (!_registrations.TryGetValue(declarationId, out var registration))
        {
            return;
        }
        if (
            _initializing
            && (
                _closedDuringInitialization.Contains(id)
                || (
                    registration.Descriptor.Instances == EditorWindowInstances.Single
                    && _closedDuringInitialization.Contains(declarationId)
                )
            )
        )
            return;
        if (registration.Descriptor.Instances == EditorWindowInstances.Single)
        {
            if (_openWindows.Values.Any(open => open.DeclarationId == declarationId))
                return;
            id = declarationId;
        }
        if (_openWindows.ContainsKey(id))
            return;

        Show(
            id,
            declarationId,
            registration.WindowType.IsInstanceOfType(restored) ? restored! : CreateWindow(registration)
        );
    }

    internal EditorWindow OpenById(string id)
    {
        if (_openWindows.TryGetValue(id, out var open))
        {
            return RecordInitializationOpen(open.Window);
        }

        if (!_registrations.TryGetValue(id, out var registration))
        {
            throw new ArgumentException($"No editor window is registered with id '{id}'.");
        }

        var window = CreateWindow(registration);
        Show(id, id, window);
        return RecordInitializationOpen(window);
    }

    private EditorWindow? Find(Type windowType) =>
        _openWindows
            .Values.Where(open =>
                _registrations.TryGetValue(open.DeclarationId, out var registration)
                && registration.WindowType == windowType
            )
            .MinBy(open => open.Instance)
            ?.Window;

    private EditorHostResponse OpenType(EditorHostRequest request, bool createNew)
    {
        var type = request.RequiredArgument<Type>("windowType");
        var existing = Find(type);
        if (!createNew && existing is not null)
            return EditorHostResponse.Success(RecordInitializationOpen(existing));
        var matching = _registrations.Values.Where(entry => entry.WindowType == type).ToArray();
        if (matching.Length != 1)
            throw new InvalidOperationException(
                $"Editor window type '{type.FullName}' must have exactly one registration; found {matching.Length}."
            );
        var registration = matching[0];
        if (existing is not null && registration.Descriptor.Instances == EditorWindowInstances.Single)
            throw new InvalidOperationException(
                $"Editor window '{registration.Descriptor.Id}' allows only one open instance."
            );

        var id = registration.Descriptor.Id;
        if (_openWindows.ContainsKey(id))
        {
            do
            {
                id = registration.Descriptor.Id + ":" + Guid.NewGuid().ToString("N");
            } while (_openWindows.ContainsKey(id) || _registrations.ContainsKey(id));
        }
        var window = CreateWindow(registration);
        Show(id, registration.Descriptor.Id, window);
        return EditorHostResponse.Success(RecordInitializationOpen(window));
    }

    // Enable the window, then build its UI unless OnEnable closed it. A
    // failure closes it again and is reported to the caller.
    private void Show(string id, string declarationId, EditorWindow window)
    {
        window.BindWriteNotification(_onWrite);
        var open = new OpenWindowState(declarationId, window, OverridesUpdate(window.GetType()), _onWrite);
        _openWindows[id] = open;
        NotifyWindowPresenceChanged();
        _onWrite();
        if (!_initializing)
            Enable(id, open);
    }

    private void Enable(string id, OpenWindowState open)
    {
        var window = open.Window;
        open.Enabled = true;
        using var callback = EditorSessionContext.Running(open.Callback);
        try
        {
            window.CallEnable();
            if (_openWindows.TryGetValue(id, out var current) && ReferenceEquals(current, open))
                window.BuildGui(open.Gui);
        }
        catch (Exception error)
        {
            if (_openWindows.TryGetValue(id, out var current) && ReferenceEquals(current, open))
            {
                _openWindows.Remove(id);
                window.BindWriteNotification(null);
                NotifyWindowPresenceChanged();
                try
                {
                    window.CallDisable();
                }
                catch (Exception cleanup)
                {
                    EditorReports.Error("Acacia editor window cleanup failed: " + cleanup);
                }
            }
            var message = $"Editor window '{id}' failed to open: {error.Message}";
            if (error is EditorBridgeUnavailableException)
                throw new EditorBridgeUnavailableException(message);
            if (error is EditorHostException hostError)
                throw new EditorHostException(hostError.Kind, message, hostError);
            throw new InvalidOperationException(message, error);
        }
    }

    private EditorHostResponse CloseInstance(EditorHostRequest request)
    {
        if (OpenId(request.RequiredArgument<EditorWindow>("window")) is { } id)
            RequestClose(id);
        return EditorHostResponse.Success();
    }

    private EditorHostResponse Repaint(EditorHostRequest request)
    {
        var window = request.RequiredArgument<EditorWindow>("window");
        foreach (var open in _openWindows.Values)
        {
            if (ReferenceEquals(open.Window, window))
            {
                open.Repaints++;
                _onWrite();
            }
        }
        return EditorHostResponse.Success();
    }

    private EditorHostResponse Close(EditorHostRequest request)
    {
        var id = request.RequiredArgument<string>("id");
        RequestClose(id);
        return EditorHostResponse.Success();
    }

    private void RequestClose(string id)
    {
        if (!_openWindows.TryGetValue(id, out var open))
            return;
        if (_retiring)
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
            ? _registrations[open.DeclarationId].Descriptor.DisplayName
            : open.Window.Title;
        var message = open.Window.CloseMessage;
        open.PendingClose = new EditorWindowClosePrompt(
            id,
            open.Instance,
            (ulong)Interlocked.Increment(ref _nextCloseRequest),
            title,
            string.IsNullOrWhiteSpace(message) ? "Save your changes before closing?" : message
        );
        _onWrite();
    }

    internal void CompleteClose(string id, ulong instance, ulong request, string decision)
    {
        if (decision is not ("save" or "discard" or "cancel"))
            throw new ArgumentException($"Unknown window close decision '{decision}'.");
        if (
            _retiring
            || !_openWindows.TryGetValue(id, out var open)
            || open.Instance != instance
            || open.PendingClose?.Request != request
        )
            return;
        if (decision == "cancel")
        {
            open.PendingClose = null;
            _onWrite();
            return;
        }
        try
        {
            if (decision == "save")
                open.Window.Save();
            else
                open.Window.Discard();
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
        if (_openWindows.TryGetValue(id, out var current) && ReferenceEquals(open, current))
            CloseOpen(id);
    }

    internal void Retire(string id) => CloseOpen(id, userClose: false);

    private void CloseOpen(string id, bool userClose = true)
    {
        if (!_openWindows.Remove(id, out var open))
            return;
        open.Window.BindWriteNotification(null);
        NotifyWindowPresenceChanged();
        _onWrite();
        if (_retiring)
            _retirementWindows[id] = new ClosedEditorWindow(id, open.DeclarationId, open.Window);
        if (_initializing)
            _closedDuringInitialization.Add(id);
        if (_focusedWindow == id)
        {
            _focusedWindow = null;
            RunCallback(id, open, window => window.CallLostFocus());
        }
        if (open.Visible)
            RunCallback(id, open, window => window.BecameInvisible());
        if (open.Enabled)
            RunCallback(id, open, window => window.CallDisable());
        if (userClose)
            RunCallback(id, open, window => window.Closed());
    }

    private static EditorWindow CreateWindow(ManagedWindowRegistration registration)
    {
        EditorWindow? value;
        try
        {
            value = registration.Factory();
        }
        catch (EditorBridgeUnavailableException error)
        {
            throw new EditorBridgeUnavailableException(
                $"Editor window factory for '{registration.Descriptor.Id}' failed: {error.Message}"
            );
        }
        catch (EditorHostException error)
        {
            throw new EditorHostException(
                error.Kind,
                $"Editor window factory for '{registration.Descriptor.Id}' failed: {error.Message}",
                error
            );
        }
        catch (Exception error)
        {
            throw new InvalidOperationException(
                $"Editor window factory for '{registration.Descriptor.Id}' failed: {error.Message}",
                error
            );
        }
        if (value is EditorWindow window && registration.WindowType.IsInstanceOfType(window))
        {
            window.RecordConstructedBaseline();
            return window;
        }

        throw new InvalidOperationException(
            $"Editor window factory for '{registration.Descriptor.Id}' returned {value?.GetType().FullName ?? "null"}."
        );
    }

    private sealed class OpenWindowState(string declarationId, EditorWindow window, bool hasUpdate, Action onWrite)
    {
        public bool Enabled { get; set; }
        public EditorWindowClosePrompt? PendingClose { get; set; }
        public bool HasUpdate { get; } = hasUpdate;
        public double? NextUpdate { get; set; }
        public bool Visible { get; set; }
        public string DeclarationId { get; } = declarationId;
        public string Callback { get; } = CallbackName(window);
        public EditorSurfaceSession Session { get; } = new(new EditorGui(window.Repaint, onWrite));
        public ulong Instance => Session.Instance;
        public EditorWindow Window { get; } = window;
        public EditorGui Gui => Session.Gui;
        public ulong Repaints { get; set; }
    }

    private sealed record ManagedWindowRegistration(
        Type WindowType,
        EditorWindowDescriptor Descriptor,
        Func<EditorWindow> Factory
    );

    private bool _initializing;
    private readonly HashSet<string> _closedDuringInitialization = new(StringComparer.Ordinal);
    private readonly List<OpenWindowState> _initializationOpenOrder = new();

    internal void BeginInitialization()
    {
        _initializing = true;
        _closedDuringInitialization.Clear();
        _initializationOpenOrder.Clear();
    }

    private EditorWindow RecordInitializationOpen(EditorWindow window)
    {
        if (_initializing)
        {
            var open = _openWindows.Values.FirstOrDefault(entry => ReferenceEquals(entry.Window, window));
            if (open is not null && !_initializationOpenOrder.Contains(open))
                _initializationOpenOrder.Add(open);
        }
        return window;
    }

    internal EditorWindow? RestorationTarget(string id, string declarationId, Type type)
    {
        if (_openWindows.TryGetValue(id, out var exact) && exact.Window.GetType() == type)
            return exact.Window;
        if (
            _registrations.TryGetValue(declarationId, out var registration)
            && registration.Descriptor.Instances == EditorWindowInstances.Single
        )
            return _openWindows
                .Values.FirstOrDefault(open => open.DeclarationId == declarationId && open.Window.GetType() == type)
                ?.Window;
        return null;
    }

    internal void StageRestored(string id, string declarationId, EditorWindow? window)
    {
        if (window is null || _openWindows.Values.Any(open => ReferenceEquals(open.Window, window)))
            return;
        if (_closedDuringInitialization.Contains(id))
            return;
        if (
            _registrations.TryGetValue(declarationId, out var registration)
            && !registration.WindowType.IsInstanceOfType(window)
        )
            return;
        if (
            registration?.Descriptor.Instances == EditorWindowInstances.Single
            && _closedDuringInitialization.Contains(declarationId)
        )
            return;
        if (_openWindows.ContainsKey(id))
            return;
        Show(id, declarationId, window);
        if (registration is not null)
            NormalizeInitialization(registration);
    }

    // Runtime factories may be registered by CodeInitializing. Reconcile
    // staged instances when their registration becomes available, before Open.
    private void NormalizeInitialization(ManagedWindowRegistration registration)
    {
        if (!_initializing)
            return;
        string id = registration.Descriptor.Id;
        var matching = _openWindows
            .Where(entry => entry.Value.DeclarationId == id)
            .OrderBy(entry => entry.Value.Instance)
            .ToArray();
        var retained = false;
        foreach (var (instanceId, open) in matching)
        {
            if (
                !registration.WindowType.IsInstanceOfType(open.Window)
                || (retained && registration.Descriptor.Instances == EditorWindowInstances.Single)
            )
            {
                _openWindows.Remove(instanceId);
                open.Window.BindWriteNotification(null);
                continue;
            }
            retained = true;
            if (registration.Descriptor.Instances == EditorWindowInstances.Single && instanceId != id)
            {
                _openWindows.Remove(instanceId);
                _openWindows[id] = open;
            }
        }
        NotifyWindowPresenceChanged();
    }

    internal void CompleteInitialization()
    {
        foreach (var registration in _registrations.Values)
            NormalizeInitialization(registration);
        foreach (
            var id in _openWindows
                .Where(entry => !_registrations.ContainsKey(entry.Value.DeclarationId))
                .Select(entry => entry.Key)
                .ToArray()
        )
        {
            if (_openWindows.Remove(id, out var orphaned))
                orphaned.Window.BindWriteNotification(null);
        }
        NotifyWindowPresenceChanged();
        var opening = _openWindows
            .OrderBy(entry =>
            {
                int index = _initializationOpenOrder.IndexOf(entry.Value);
                return index < 0 ? int.MaxValue : index;
            })
            .ToArray();
        _initializing = false;
        _closedDuringInitialization.Clear();
        _initializationOpenOrder.Clear();
        foreach (var (id, open) in opening)
        {
            if (open.Enabled || !_openWindows.TryGetValue(id, out var current) || !ReferenceEquals(open, current))
                continue;
            try
            {
                Enable(id, open);
            }
            catch (Exception error)
            {
                EditorReports.Error($"Acacia editor window '{id}' failed to reopen: {error}");
            }
        }
    }

    internal bool UpdateWindows(double now)
    {
        var updated = false;
        foreach (var (id, open) in _openWindows.ToArray())
        {
            if (
                !open.Visible
                || !open.HasUpdate
                || !_openWindows.TryGetValue(id, out var current)
                || !ReferenceEquals(open, current)
            )
                continue;
            if (open.NextUpdate is null)
            {
                open.NextUpdate = now + open.Window.UpdateInterval.TotalMilliseconds;
                continue;
            }
            if (now < open.NextUpdate.Value)
                continue;
            updated = true;
            RunCallback(id, open, window => window.Update());
            open.NextUpdate = now + open.Window.UpdateInterval.TotalMilliseconds;
        }
        return updated;
    }

    private bool OverridesUpdate(Type type)
    {
        if (!_updateOverrides.TryGetValue(type, out var updates))
        {
            var definition = type.IsGenericType ? type.GetGenericTypeDefinition() : type;
            updates =
                EditorDeclarationTable
                    .Read(definition.Assembly, null)
                    ?.UpdatingWindows.Contains(definition.FullName ?? definition.Name) == true;
            _updateOverrides.Add(type, updates);
        }
        return updates;
    }

    /// <summary>
    /// Hands the open window the asset it declared it opens; what the window throws reaches the caller.
    /// </summary>
    internal void AssetOpened(string id, string assetId, string path)
    {
        if (!_openWindows.TryGetValue(id, out var open))
            throw new ArgumentException($"Editor window '{id}' is not open.");
        using var callback = EditorSessionContext.Running(open.Callback);
        open.Window.AssetOpened(assetId, path);
    }

    internal void OnEditorEvent(EditorEventKind kind)
    {
        Action<EditorWindow>? callback = kind switch
        {
            EditorEventKind.SelectionChanged => window => window.SelectionChanged(),
            EditorEventKind.HierarchyChanged => window => window.HierarchyChanged(),
            EditorEventKind.AssetsChanged => window => window.ProjectChanged(),
            _ => null,
        };
        if (callback is null)
            return;
        foreach (var (id, open) in _openWindows.ToArray())
        {
            if (_openWindows.TryGetValue(id, out var current) && ReferenceEquals(open, current))
                RunCallback(id, open, callback);
        }
    }

    internal void SetVisibility(IReadOnlyCollection<string> visible)
    {
        var shown = visible.ToHashSet(StringComparer.Ordinal);
        foreach (var (id, open) in _openWindows.ToArray())
        {
            if (!_openWindows.TryGetValue(id, out var current) || !ReferenceEquals(open, current))
                continue;
            var isVisible = shown.Contains(id);
            if (open.Visible == isVisible)
                continue;
            open.Visible = isVisible;
            open.NextUpdate = null;
            if (!isVisible && _focusedWindow == id)
                SetFocus(id, null);
            if (_openWindows.TryGetValue(id, out current) && ReferenceEquals(open, current))
                RunCallback(
                    id,
                    open,
                    isVisible ? window => window.BecameVisible() : window => window.BecameInvisible()
                );
        }
    }

    internal void SetFocus(string? previous, string? current)
    {
        if (current is null && _focusedWindow != previous)
            return;
        if (current is not null && (!_openWindows.TryGetValue(current, out var candidate) || !candidate.Visible))
            current = null;
        if (_focusedWindow == current)
            return;
        var lost = _focusedWindow;
        _focusedWindow = null;
        if (lost is not null && _openWindows.TryGetValue(lost, out var old))
            RunCallback(lost, old, window => window.CallLostFocus());
        if (current is not null && _openWindows.TryGetValue(current, out var next) && next.Visible)
        {
            _focusedWindow = current;
            RunCallback(current, next, window => window.CallFocus());
        }
    }

    // The name the window's callbacks go by when work they started is cut off.
    private static string CallbackName(EditorWindow window) => $"window '{window.GetType().FullName}'";

    private static void RunCallback(string id, OpenWindowState open, Action<EditorWindow> callback)
    {
        using var name = EditorSessionContext.Running(open.Callback);
        try
        {
            callback(open.Window);
        }
        catch (Exception error)
        {
            EditorReports.Error($"Acacia editor window '{id}' callback failed: {error}");
        }
    }
}
