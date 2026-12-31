using System.Runtime.InteropServices;

namespace Acacia.Editor;

internal sealed class NativeEditorHost : IEditorHost
{
    private static readonly uint WindowEventMask =
        ManagedEditorEventHost.KindBit(EditorEventKind.SelectionChanged)
        | ManagedEditorEventHost.KindBit(EditorEventKind.HierarchyChanged)
        | ManagedEditorEventHost.KindBit(EditorEventKind.AssetsChanged);

    private readonly IEditorHostTransport _transport;
    private readonly Action _onWrite;
    private readonly Action<uint>? _onEventSubscriptionsChanged;
    private readonly ManagedEditorEventHost _events;
    private readonly ManagedEditorDeclarationHost _editorDeclarations;
    private readonly ManagedEditorWindowHost _editorWindows;
    private readonly ManagedEditorOverlayHost _editorOverlays;
    private readonly ManagedEditorRouteHost _editorRoutes = new();
    private readonly NativeEditorHostEntityMap _entities = new();
    private readonly EditorSessionContext _context;
    private readonly bool _presentWindows;
    private readonly Func<bool>? _routeCommandsToHost;
    private long _declarationRevision;
    private uint _reportedEventMask;

    public NativeEditorHost(
        IEditorHostTransport transport,
        Action onWrite,
        bool presentWindows = true,
        EditorSessionContext? context = null,
        Action<uint>? onEventSubscriptionsChanged = null,
        Func<bool>? routeCommandsToHost = null
    )
    {
        _transport = transport ?? throw new ArgumentNullException(nameof(transport));
        _onWrite = onWrite ?? throw new ArgumentNullException(nameof(onWrite));
        _presentWindows = presentWindows;
        _routeCommandsToHost = routeCommandsToHost;
        _context = context ?? new EditorSessionContext();
        _onEventSubscriptionsChanged = onEventSubscriptionsChanged;
        _editorDeclarations = new ManagedEditorDeclarationHost(OnDeclarationChanged);
        _editorWindows = new ManagedEditorWindowHost(onWrite, OnDeclarationChanged, OnEventSubscriptionsChanged);
        _editorOverlays = new ManagedEditorOverlayHost(onWrite, OnDeclarationChanged);
        _events = new ManagedEditorEventHost(_editorWindows.OnEditorEvent, OnEventSubscriptionsChanged);
    }

    internal uint EventSubscriptionMask =>
        _events.SubscriptionMask | (_editorWindows.HasOpenWindows ? WindowEventMask : 0u);

    private void OnEventSubscriptionsChanged()
    {
        var mask = EventSubscriptionMask;
        if (mask == _reportedEventMask)
            return;
        _reportedEventMask = mask;
        _onEventSubscriptionsChanged?.Invoke(mask);
    }

    internal ulong DeclarationRevision => (ulong)Volatile.Read(ref _declarationRevision);

    internal void ResetDeclarationRevision() => Volatile.Write(ref _declarationRevision, 0);

    private void OnDeclarationChanged()
    {
        Interlocked.Increment(ref _declarationRevision);
        _onWrite();
    }

    internal ManagedEditorDeclarationHost Declarations => _editorDeclarations;

    internal ManagedEditorWindowHost Windows => _editorWindows;

    /// <summary>The overlays this session registered and the instances its open viewports hold.</summary>
    internal ManagedEditorOverlayHost Overlays => _editorOverlays;

    internal ManagedEditorRouteHost Routes => _editorRoutes;

    internal ManagedEditorEventHost Events => _events;

    internal bool HandlesBuiltinRoute(string api) =>
        ManagedEditorDeclarationHost.Handles(api)
        || ManagedEditorWindowHost.Handles(api)
        || ManagedEditorOverlayHost.Handles(api);

    /// <summary>
    /// The synchronization context the session's editor code runs with, bound to the thread that made the host.
    /// </summary>
    internal EditorSessionContext Context => _context;

    public EditorHostResponse Dispatch(EditorHostRequest request)
    {
        if (_routeCommandsToHost?.Invoke() == true && IsHostCommandsRoute(request.Api))
        {
            return DispatchNative(request);
        }

        return TryDispatchManaged(request, out var response) ? response : DispatchNative(request);
    }

    private static bool IsHostCommandsRoute(string api) =>
        api
            is RouteIds.EDITOR_WINDOW_COMMANDS_EXECUTE
                or RouteIds.EDITOR_WINDOW_COMMANDS_GET_REGISTERED_COMMANDS
                or RouteIds.EDITOR_WINDOW_COMMANDS_SEARCH
                or RouteIds.EDITOR_WINDOW_COMMANDS_GET_REGISTERED_MENU_ITEMS
                or RouteIds.EDITOR_WINDOW_COMMANDS_GET_REGISTERED_SHORTCUTS;

    /// <summary>
    /// Serves a route the C# editor code answers itself: its registered managed routes, windows, commands, tools,
    /// overlays and asset extensions. False for a route the native editor serves.
    /// </summary>
    internal bool TryDispatchManaged(EditorHostRequest request, out EditorHostResponse response)
    {
        if (
            !_presentWindows
            && request.Api
                is RouteIds.EDITOR_WINDOW_WINDOWS_OPEN
                    or RouteIds.EDITOR_WINDOW_WINDOWS_OPEN_NEW
                    or RouteIds.EDITOR_WINDOW_WINDOW_REGISTRY_CLOSE
                    or RouteIds.EDITOR_WINDOW_WINDOWS_REPAINT
                    or RouteIds.EDITOR_WINDOW_WINDOWS_CLOSE
        )
        {
            response = EditorHostResponse.Failure(
                EditorHostErrorKind.MissingRoute,
                $"{request.Api} requires an editor shell capability unavailable in the authoring test host."
            );
            return true;
        }

        return _editorRoutes.TryDispatch(request, out response)
            || _editorDeclarations.TryDispatch(request, out response)
            || _editorWindows.TryDispatch(request, out response)
            || _editorOverlays.TryDispatch(request, out response);
    }

    private EditorHostResponse DispatchNative(EditorHostRequest request)
    {
        string requestJson;
        try
        {
            requestJson = NativeEditorHostWire.SerializeRequest(request, _entities);
        }
        catch (EditorBridgeUnavailableException ex)
        {
            return EditorHostResponse.Failure(EditorHostErrorKind.MissingRoute, ex.Message);
        }
        catch (EditorHostException ex)
        {
            return EditorHostResponse.Failure(ex.Kind, ex.Message);
        }
        catch (Exception ex) when (ex is ArgumentException or InvalidOperationException or NotSupportedException)
        {
            return EditorHostResponse.Failure(EditorHostErrorKind.InvalidArguments, ex.Message);
        }

        string responseJson;
        try
        {
            responseJson = _transport.Dispatch(requestJson);
        }
        catch (EditorBridgeUnavailableException ex)
        {
            return EditorHostResponse.Failure(EditorHostErrorKind.MissingRoute, ex.Message);
        }
        catch (EditorHostException ex)
        {
            return EditorHostResponse.Failure(ex.Kind, ex.Message);
        }
        catch (Exception ex) when (ex is InvalidOperationException or ExternalException)
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.HostFailure,
                $"Native editor host dispatch failed: {ex.Message}"
            );
        }

        return NativeEditorHostWire.DeserializeResponse(responseJson, request.ExpectedResultType, _entities);
    }
}
