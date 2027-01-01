using System.Globalization;
using Acacia.Editor.Viewports;

namespace Acacia.Editor;

/// <summary>
/// The overlays registered in one editor session and the instances each open
/// viewport holds. Opening a viewport creates one instance of every registered
/// overlay and builds its panel content; closing it, or ending the session,
/// destroys them.
/// </summary>
internal sealed class ManagedEditorOverlayHost
{
    private readonly Action _onWrite;
    private readonly Action _onDeclarationChanged;
    private readonly SortedDictionary<string, OverlayRegistration> _registrations = new(StringComparer.Ordinal);
    private readonly SortedDictionary<string, List<LiveOverlay>> _viewports = new(StringComparer.Ordinal);

    internal ManagedEditorOverlayHost(Action onWrite, Action? onDeclarationChanged = null)
    {
        _onWrite = onWrite ?? throw new ArgumentNullException(nameof(onWrite));
        _onDeclarationChanged = onDeclarationChanged ?? _onWrite;
    }

    internal static bool Handles(string api) => api == RouteIds.EDITOR_WINDOW_OVERLAY_REGISTRY_GET_REGISTERED_OVERLAYS;

    public bool TryDispatch(EditorHostRequest request, out EditorHostResponse response)
    {
        if (!Handles(request.Api))
        {
            response = EditorHostResponse.Success();
            return false;
        }

        response = EditorHostResponse.Success(
            _registrations.Values.Select(registration => registration.Descriptor).ToArray()
        );
        return true;
    }

    /// <summary>The viewports whose overlays are created, by id.</summary>
    internal IReadOnlyList<string> OpenViewports => _viewports.Keys.ToArray();

    /// <summary>
    /// Create every registered overlay for <paramref name="viewport"/> and
    /// build its panel content. An overlay whose factory, <c>OnCreated</c> or
    /// <c>CreatePanelContent</c> throws is left out, destroyed if it was
    /// created, and named with its exception in the exception thrown once the
    /// others are created.
    /// </summary>
    internal void OpenViewport(string viewport)
    {
        ManagedEditorDeclarationHost.RequireId(viewport, "viewport id");
        if (_viewports.ContainsKey(viewport))
        {
            return;
        }

        var live = new List<LiveOverlay>();
        _viewports[viewport] = live;
        var failures = new List<string>();
        foreach (var registration in _registrations.Values)
        {
            TryCreateOverlay(viewport, registration, live, failures);
        }

        if (failures.Count > 0)
        {
            throw new InvalidOperationException(string.Join(Environment.NewLine, failures));
        }
    }

    private void TryCreateOverlay(
        string viewport,
        OverlayRegistration registration,
        List<LiveOverlay> live,
        List<string> failures
    )
    {
        var id = registration.Descriptor.Id;
        LiveOverlay? entry = null;
        try
        {
            var overlay = registration.Factory() ?? throw new InvalidOperationException("its factory returned null");
            overlay.Create(new Viewport(new ViewportId(viewport)));
            entry = new LiveOverlay(id, overlay, _onWrite);
            overlay.BuildPanelContent(entry.Gui);
            live.Add(entry);
        }
        catch (Exception error)
        {
            failures.Add($"Overlay '{id}' could not be created in viewport '{viewport}': {error}");
            try
            {
                entry?.Overlay.Destroy();
            }
            catch (Exception cleanup)
            {
                failures.Add($"Overlay '{id}' failed while destroyed in viewport '{viewport}': {cleanup}");
            }
        }
    }

    /// <summary>
    /// Destroy the overlays of <paramref name="viewport"/>, last created first.
    /// Every one is destroyed even when an earlier one throws.
    /// </summary>
    internal void CloseViewport(string viewport)
    {
        if (!_viewports.Remove(viewport, out var live))
        {
            return;
        }

        var failures = new List<string>();
        for (var i = live.Count - 1; i >= 0; i--)
        {
            try
            {
                live[i].Overlay.Destroy();
            }
            catch (Exception error)
            {
                failures.Add($"Overlay '{live[i].Id}' failed while destroyed in viewport '{viewport}': {error}");
            }
        }

        if (failures.Count > 0)
        {
            throw new InvalidOperationException(string.Join(Environment.NewLine, failures));
        }
    }

    /// <summary>
    /// Every live overlay with what its <c>Visible</c> reads now and what its
    /// panel presents. An overlay whose <c>Visible</c> throws reads as hidden,
    /// and is reported when it starts failing rather than at every read.
    /// </summary>
    internal IReadOnlyList<ViewportOverlayState> Snapshot()
    {
        var states = new List<ViewportOverlayState>();
        foreach (var (viewport, live) in _viewports)
        {
            foreach (var entry in live)
            {
                bool visible;
                try
                {
                    visible = entry.Overlay.IsVisible;
                    entry.VisibleFails = false;
                }
                catch (Exception error)
                {
                    if (!entry.VisibleFails)
                    {
                        EditorReports.Error(
                            $"Acacia editor overlay '{entry.Id}' in viewport '{viewport}' "
                                + $"failed to read Visible: {error}"
                        );
                    }

                    entry.VisibleFails = true;
                    visible = false;
                }

                states.Add(
                    new ViewportOverlayState(
                        viewport,
                        entry.Id,
                        visible,
                        entry.Gui.DocumentPath,
                        entry.Repaints,
                        entry.Instance
                    )
                );
            }
        }

        return states;
    }

    /// <summary>
    /// Bind each live overlay's panel content to the canvas the editor mounted
    /// for it, by viewport and overlay id, and run its handlers for the
    /// actions that canvas raised since the last call.
    /// </summary>
    internal void Present(
        IReadOnlyDictionary<string, Dictionary<string, ulong>> canvases,
        IReadOnlyDictionary<string, WireUIEvent[]>? events,
        IReadOnlyDictionary<string, ulong> instances
    )
    {
        ArgumentNullException.ThrowIfNull(canvases);
        ArgumentNullException.ThrowIfNull(instances);
        foreach (var (viewport, live) in _viewports.ToArray())
        {
            canvases.TryGetValue(viewport, out var viewportCanvases);
            foreach (var entry in live.ToArray())
            {
                if (!ReferenceEquals(Find(viewport, entry.Id), entry))
                    continue;
                if (viewportCanvases is null || !viewportCanvases.TryGetValue(entry.Id, out var canvas))
                {
                    entry.Session.Unmount();
                    continue;
                }
                string key = canvas.ToString(CultureInfo.InvariantCulture);
                WireUIEvent[]? canvasEvents = null;
                events?.TryGetValue(key, out canvasEvents);
                ulong documentInstance = 0;
                instances.TryGetValue(key, out documentInstance);
                entry.Session.PresentAndDispatch(
                    canvas,
                    canvasEvents,
                    EditorSurfaceSession.Owner(
                        $"Acacia editor overlay '{entry.Id}' in viewport '{viewport}'",
                        entry.Overlay.GetType()
                    ),
                    () => ReferenceEquals(Find(viewport, entry.Id), entry),
                    documentInstance
                );
            }
        }
    }

    private LiveOverlay? Find(string viewport, string id) =>
        _viewports.TryGetValue(viewport, out var live) ? live.Find(entry => entry.Id == id) : null;

    internal IDisposable Register(EditorOverlayDescriptor descriptor, Func<EditorOverlay> factory)
    {
        ArgumentNullException.ThrowIfNull(descriptor);
        ArgumentNullException.ThrowIfNull(factory);
        ManagedEditorDeclarationHost.RequireId(descriptor.Id, "editor overlay id");
        ManagedEditorDeclarationHost.RequireText(descriptor.DisplayName, "editor overlay display name");
        var registration = new OverlayRegistration(descriptor, factory);
        if (!_registrations.TryAdd(descriptor.Id, registration))
        {
            throw new ArgumentException($"An editor overlay is already registered with id '{descriptor.Id}'.");
        }

        foreach (var (viewport, live) in _viewports)
        {
            var failures = new List<string>();
            TryCreateOverlay(viewport, registration, live, failures);
            foreach (var failure in failures)
            {
                EditorReports.Error(failure);
            }
        }

        _onDeclarationChanged();
        return new EditorRegistrationHandle(() => Unregister(descriptor.Id, registration));
    }

    private void Unregister(string id, OverlayRegistration registration)
    {
        if (!_registrations.TryGetValue(id, out var current) || !ReferenceEquals(current, registration))
        {
            return;
        }

        _registrations.Remove(id);
        foreach (var (viewport, live) in _viewports)
        {
            var index = live.FindIndex(entry => entry.Id == id);
            if (index < 0)
            {
                continue;
            }

            var entry = live[index];
            live.RemoveAt(index);
            try
            {
                entry.Overlay.Destroy();
            }
            catch (Exception error)
            {
                EditorReports.Error($"Overlay '{id}' failed while destroyed in viewport '{viewport}': {error}");
            }
        }

        _onDeclarationChanged();
    }

    private sealed record OverlayRegistration(EditorOverlayDescriptor Descriptor, Func<EditorOverlay> Factory);

    private sealed class LiveOverlay
    {
        public LiveOverlay(string id, EditorOverlay overlay, Action onWrite)
        {
            Id = id;
            Overlay = overlay;
            Session = new EditorSurfaceSession(
                new EditorGui(
                    () =>
                    {
                        Repaints++;
                        onWrite();
                    },
                    onWrite
                )
            );
        }

        public string Id { get; }
        public EditorOverlay Overlay { get; }
        public EditorSurfaceSession Session { get; }
        public ulong Instance => Session.Instance;
        public EditorGui Gui => Session.Gui;
        public ulong Repaints { get; private set; }

        /// <summary>Whether the last read of <c>Visible</c> threw.</summary>
        public bool VisibleFails { get; set; }
    }
}
