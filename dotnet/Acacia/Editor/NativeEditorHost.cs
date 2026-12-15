using System.Runtime.InteropServices;
using Acacia.Editor.Inspection;
using Acacia.Engine;

namespace Acacia.Editor;

internal sealed class NativeEditorHost : IEditorHost
{
    private readonly IEditorHostTransport transport;
    private readonly ManagedEditorEventHost events;
    private readonly ManagedEditorDeclarationHost editorDeclarations = new();
    private readonly ManagedEditorWindowHost editorWindows = new();
    private readonly ManagedEditorOverlayHost editorOverlays = new();
    private readonly NativeEditorHostEntityMap entities = new();
    private readonly bool presentWindows;

    public NativeEditorHost(IEditorHostTransport transport, bool presentWindows = true)
    {
        this.transport = transport ?? throw new ArgumentNullException(nameof(transport));
        this.presentWindows = presentWindows;
        events = new ManagedEditorEventHost(editorWindows.OnEditorEvent);
    }

    internal ManagedEditorDeclarationHost Declarations => editorDeclarations;

    internal ManagedEditorWindowHost Windows => editorWindows;

    /// <summary>The overlays this session registered and the instances its open viewports hold.</summary>
    internal ManagedEditorOverlayHost Overlays => editorOverlays;

    internal ManagedEditorEventHost Events => events;

    public EditorHostResponse Dispatch(EditorHostRequest request)
    {
        if (
            !presentWindows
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

        if (events.TryDispatch(request, out var eventResponse))
        {
            return eventResponse;
        }

        if (editorDeclarations.TryDispatch(request, out var declarationResponse))
        {
            return declarationResponse;
        }

        if (editorWindows.TryDispatch(request, out var editorWindowResponse))
        {
            return editorWindowResponse;
        }

        if (editorOverlays.TryDispatch(request, out var editorOverlayResponse))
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
            requestJson = NativeEditorHostWire.SerializeRequest(request, entities);
        }
        catch (Exception ex) when (ex is ArgumentException or InvalidOperationException or NotSupportedException)
        {
            return EditorHostResponse.Failure(EditorHostErrorKind.InvalidArguments, ex.Message);
        }

        string responseJson;
        try
        {
            responseJson = transport.Dispatch(requestJson);
        }
        catch (Exception ex) when (ex is InvalidOperationException or ExternalException)
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.HostFailure,
                $"Native editor host dispatch failed: {ex.Message}"
            );
        }

        return NativeEditorHostWire.DeserializeResponse(responseJson, request.ExpectedResultType, entities);
    }
}
