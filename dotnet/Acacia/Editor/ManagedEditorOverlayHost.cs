using Acacia.Editor.Viewports;
using Acacia.Engine.UI;

namespace Acacia.Editor;

/// <summary>
/// The overlays registered in one editor session and the instances each open
/// viewport holds. Opening a viewport creates one instance of every registered
/// overlay and builds its panel content; closing it, or ending the session,
/// destroys them.
/// </summary>
internal sealed class ManagedEditorOverlayHost
{
    private static long nextInstance;

    private readonly SortedDictionary<string, OverlayRegistration> registrations = new(StringComparer.Ordinal);
    private readonly SortedDictionary<string, List<LiveOverlay>> viewports = new(StringComparer.Ordinal);

    public bool TryDispatch(EditorHostRequest request, out EditorHostResponse response)
    {
        try
        {
            switch (request.Api)
            {
                case EditorRoutes.VIEWPORTS_EDITOR_OVERLAY_REGISTRY_REGISTER:
                    response = Register(request);
                    return true;
                case EditorRoutes.VIEWPORTS_EDITOR_OVERLAY_REGISTRY_GET_REGISTERED_OVERLAYS:
                    response = EditorHostResponse.Success(
                        registrations.Values.Select(registration => registration.Descriptor).ToArray());
                    return true;
                default:
                    response = EditorHostResponse.Success();
                    return false;
            }
        }
        catch (ArgumentException ex)
        {
            response = EditorHostResponse.Failure(EditorHostErrorKind.InvalidArguments, ex.Message);
            return true;
        }
    }

    /// <summary>The viewports whose overlays are created, by id.</summary>
    internal IReadOnlyList<string> OpenViewports => viewports.Keys.ToArray();

    /// <summary>
    /// Create every registered overlay for <paramref name="viewport"/> and
    /// build its panel content. An overlay whose factory, <c>OnCreated</c> or
    /// <c>CreatePanelContent</c> throws is left out, destroyed if it was
    /// created, and named in the exception thrown once the others are created.
    /// </summary>
    internal void OpenViewport(string viewport)
    {
        ManagedEditorDeclarationHost.RequireId(viewport, "viewport id");
        if (viewports.ContainsKey(viewport))
        {
            return;
        }

        var live = new List<LiveOverlay>();
        viewports[viewport] = live;
        var failures = new List<string>();
        foreach (var registration in registrations.Values)
        {
            var id = registration.Descriptor.Id;
            LiveOverlay? entry = null;
            try
            {
                var overlay = registration.Factory()
                    ?? throw new InvalidOperationException("its factory returned null");
                overlay.Create(new Viewport(new ViewportId(viewport)));
                entry = new LiveOverlay(id, overlay);
                overlay.BuildPanelContent(entry.Gui);
                live.Add(entry);
            }
            catch (Exception error)
            {
                failures.Add($"Overlay '{id}' could not be created in viewport '{viewport}': {error.Message}");
                try
                {
                    entry?.Overlay.Destroy();
                }
                catch (Exception cleanup)
                {
                    failures.Add($"Overlay '{id}' failed while destroyed in viewport '{viewport}': {cleanup.Message}");
                }
            }
        }

        if (failures.Count > 0)
        {
            throw new InvalidOperationException(string.Join(Environment.NewLine, failures));
        }
    }

    /// <summary>
    /// Destroy the overlays of <paramref name="viewport"/>, last created first.
    /// Every one is destroyed even when an earlier one throws.
    /// </summary>
    internal void CloseViewport(string viewport)
    {
        if (!viewports.Remove(viewport, out var live))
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
                failures.Add($"Overlay '{live[i].Id}' failed while destroyed in viewport '{viewport}': {error.Message}");
            }
        }

        if (failures.Count > 0)
        {
            throw new InvalidOperationException(string.Join(Environment.NewLine, failures));
        }
    }

    /// <summary>
    /// Every live overlay with what its <c>Visible</c> reads now and what its
    /// panel presents. An overlay whose <c>Visible</c> throws reads as hidden.
    /// </summary>
    internal IReadOnlyList<ViewportOverlayState> Snapshot()
    {
        var states = new List<ViewportOverlayState>();
        foreach (var (viewport, live) in viewports)
        {
            foreach (var entry in live)
            {
                bool visible;
                try
                {
                    visible = entry.Overlay.IsVisible;
                }
                catch (Exception error)
                {
                    Console.Error.WriteLine($"Acacia editor overlay '{entry.Id}' Visible failed: {error}");
                    visible = false;
                }

                states.Add(new ViewportOverlayState(
                    viewport, entry.Id, visible, entry.Gui.DocumentPath, entry.Repaints, entry.Instance));
            }
        }

        return states;
    }

    /// <summary>
    /// Bind each live overlay's panel content to the canvas the editor mounted
    /// for it, by viewport and overlay id, and run its handlers for the
    /// actions that canvas raised since the last call.
    /// </summary>
    internal void Present(IReadOnlyDictionary<string, Dictionary<string, ulong>> canvases)
    {
        foreach (var (viewport, overlays) in canvases)
        {
            foreach (var (id, canvas) in overlays)
            {
                var entry = Find(viewport, id);
                if (entry is null)
                    continue;
                try
                {
                    if (entry.Canvas != canvas)
                    {
                        entry.Canvas = canvas;
                        entry.Cursor = null;
                        entry.Gui.Present(new UiPresentation(new Acacia.Engine.EntityRef(new Acacia.Engine.Entity { Bits = canvas })));
                    }
                    var actions = EditorActionReads.Unread(
                        entry.Gui.Presentation.ReadActions,
                        entry.Cursor,
                        failure => EditorReports.Error($"Acacia editor overlay '{id}' in viewport '{viewport}': {failure}"));
                    entry.Cursor = actions.NextCursor;
                    foreach (var action in actions.Events)
                    {
                        if (!ReferenceEquals(Find(viewport, id), entry))
                            break;
                        entry.Gui.Dispatch(action);
                    }
                }
                catch (Exception error)
                {
                    EditorReports.Error($"Acacia editor overlay '{id}' presentation failed in viewport '{viewport}': {error}");
                }
            }
        }
    }

    private LiveOverlay? Find(string viewport, string id) =>
        viewports.TryGetValue(viewport, out var live) ? live.Find(entry => entry.Id == id) : null;

    private EditorHostResponse Register(EditorHostRequest request)
    {
        var overlayType = RequiredArgument<Type>(request, "overlayType");
        var descriptor = RequiredArgument<EditorOverlayDescriptor>(request, "descriptor");
        var factory = RequiredArgument<Func<EditorOverlay>>(request, "factory");
        if (!typeof(EditorOverlay).IsAssignableFrom(overlayType))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.InvalidArguments,
                $"Overlay type '{overlayType.FullName}' does not inherit EditorOverlay.");
        }

        ManagedEditorDeclarationHost.RequireId(descriptor.Id, "editor overlay id");
        ManagedEditorDeclarationHost.RequireText(descriptor.Title, "editor overlay title");
        if (registrations.ContainsKey(descriptor.Id))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.InvalidArguments,
                $"An editor overlay is already registered with id '{descriptor.Id}'.");
        }

        registrations[descriptor.Id] = new OverlayRegistration(descriptor, factory);
        return EditorHostResponse.Success();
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

    private sealed record OverlayRegistration(EditorOverlayDescriptor Descriptor, Func<EditorOverlay> Factory);

    private sealed class LiveOverlay
    {
        public LiveOverlay(string id, EditorOverlay overlay)
        {
            Id = id;
            Overlay = overlay;
            Gui = new EditorGui(() => Repaints++);
        }

        public string Id { get; }
        public EditorOverlay Overlay { get; }
        public ulong Instance { get; } = (ulong)Interlocked.Increment(ref nextInstance);
        public EditorGui Gui { get; }
        public ulong Canvas { get; set; }

        /// <summary>Where the overlay stopped reading its canvas's actions; null before its first read.</summary>
        public UiActionCursor? Cursor { get; set; }
        public ulong Repaints { get; private set; }
    }
}

/// <summary>
/// One live overlay of one viewport, as the editor host reads it: what its
/// <c>Visible</c> reads, the document its panel presents and the repaints
/// it asked for.
/// </summary>
internal sealed record ViewportOverlayState(
    string Viewport, string Id, bool Visible, string? Document, ulong Repaints, ulong Instance);
