using System.Runtime.InteropServices;

namespace Acacia.Editor;

internal sealed class NativeEditorHost : IEditorHost
{
    private readonly IEditorHostTransport _transport;
    private readonly ManagedEditorEventHost _events;
    private readonly ManagedEditorDeclarationHost _editorDeclarations = new();
    private readonly ManagedEditorWindowHost _editorWindows = new();
    private readonly ManagedEditorOverlayHost _editorOverlays = new();
    private readonly NativeEditorHostEntityMap _entities = new();
    private readonly bool _presentWindows;

    public NativeEditorHost(IEditorHostTransport transport, bool presentWindows = true)
    {
        _transport = transport ?? throw new ArgumentNullException(nameof(transport));
        _presentWindows = presentWindows;
        _events = new ManagedEditorEventHost(_editorWindows.OnEditorEvent);
    }

    internal ManagedEditorDeclarationHost Declarations => _editorDeclarations;

    internal ManagedEditorWindowHost Windows => _editorWindows;

    /// <summary>The overlays this session registered and the instances its open viewports hold.</summary>
    internal ManagedEditorOverlayHost Overlays => _editorOverlays;

    internal ManagedEditorEventHost Events => _events;

    public EditorHostResponse Dispatch(EditorHostRequest request)
    {
        if (
            !_presentWindows
            && request.Api
                is EditorRoutes.WINDOWS_EDITOR_WINDOWS_OPEN
                    or EditorRoutes.WINDOWS_EDITOR_WINDOWS_OPEN_NEW
                    or EditorRoutes.WINDOWS_EDITOR_WINDOW_REGISTRY_CLOSE
                    or EditorRoutes.WINDOWS_EDITOR_WINDOW_REPAINT
                    or EditorRoutes.WINDOWS_EDITOR_WINDOW_CLOSE
                    or EditorRoutes.WINDOWS_DOCKING_LOAD_LAYOUT
                    or EditorRoutes.WINDOWS_DOCKING_RESET_LAYOUT
                    or EditorRoutes.WINDOWS_DOCKING_MOVE_WINDOW
        )
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.MissingRoute,
                $"{request.Api} requires an editor shell capability unavailable in the authoring test host."
            );
        }

        if (_events.TryDispatch(request, out var eventResponse))
        {
            return eventResponse;
        }

        if (_editorDeclarations.TryDispatch(request, out var declarationResponse))
        {
            return declarationResponse;
        }

        if (_editorWindows.TryDispatch(request, out var editorWindowResponse))
        {
            return editorWindowResponse;
        }

        if (_editorOverlays.TryDispatch(request, out var editorOverlayResponse))
        {
            return editorOverlayResponse;
        }

        return DispatchNative(request);
    }

    private EditorHostResponse DispatchNative(EditorHostRequest request)
    {
        string requestJson;
        try
        {
            requestJson = NativeEditorHostWire.SerializeRequest(request, _entities);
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
