using System.Runtime.InteropServices;
using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.Windows;

namespace Acacia.Editor;

// The native editor's calls into the surfaces of the running startup session
// that present a document: editor windows, viewport overlays and the settings
// page Project Settings shows. Each returns -2 after recording the error
// ReadStartupError reads.
internal static partial class EditorPluginBootstrap
{
    [UnmanagedCallersOnly(EntryPoint = nameof(OpenStartupWindow))]
    public static unsafe int OpenStartupWindow(byte* windowIdPtr, int windowIdLen) =>
        InvokeStartupString(windowIdPtr, windowIdLen, windowId => _startupSession!.Windows.OpenById(windowId));

    [UnmanagedCallersOnly(EntryPoint = nameof(CloseStartupWindow))]
    public static unsafe int CloseStartupWindow(byte* windowIdPtr, int windowIdLen) =>
        InvokeStartupString(windowIdPtr, windowIdLen, windowId => EditorWindowRegistry.Close(windowId));

    /// <summary>Hand the open window <c>{id, asset, path}</c>, the asset it declared it opens.</summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(OpenStartupWindowAsset))]
    public static unsafe int OpenStartupWindowAsset(byte* jsonPtr, int jsonLen) =>
        InvokeStartupString(jsonPtr, jsonLen, json =>
        {
            using var request = JsonDocument.Parse(json);
            _startupSession!.Windows.AssetOpened(
                request.RootElement.GetProperty("id").GetString()!,
                request.RootElement.GetProperty("asset").GetString()!,
                request.RootElement.GetProperty("path").GetString()!
            );
        });

    private sealed record PresentWindowsRequest(
        [property: JsonPropertyName("canvases")] Dictionary<string, ulong> Canvases,
        [property: JsonPropertyName("events")] Dictionary<string, WireUIEvent[]>? Events,
        [property: JsonPropertyName("instances")] Dictionary<string, ulong>? Instances = null
    );

    private sealed record PresentOverlaysRequest(
        [property: JsonPropertyName("canvases")] Dictionary<string, Dictionary<string, ulong>> Canvases,
        [property: JsonPropertyName("events")] Dictionary<string, WireUIEvent[]>? Events,
        [property: JsonPropertyName("instances")] Dictionary<string, ulong>? Instances = null
    );

    private sealed record PresentSettingsPageRequest(
        [property: JsonPropertyName("instance")] ulong Instance,
        [property: JsonPropertyName("canvas")] ulong Canvas,
        [property: JsonPropertyName("events")] WireUIEvent[]? Events,
        [property: JsonPropertyName("documentInstance")] ulong DocumentInstance = 0
    );

    [UnmanagedCallersOnly(EntryPoint = nameof(PresentStartupWindows))]
    public static unsafe int PresentStartupWindows(byte* jsonPtr, int jsonLen) =>
        InvokeStartupString(jsonPtr, jsonLen, json =>
        {
            var request = JsonSerializer.Deserialize<PresentWindowsRequest>(json, JsonOptions)
                ?? throw new ArgumentException("Window presentation payload must be an object.");
            _startupSession!.Present(
                request.Canvases ?? throw new ArgumentException("Window canvases must be an object."),
                request.Events,
                request.Instances
            );
        });

    [UnmanagedCallersOnly(EntryPoint = nameof(OpenStartupViewport))]
    public static unsafe int OpenStartupViewport(byte* viewportIdPtr, int viewportIdLen) =>
        InvokeStartupString(viewportIdPtr, viewportIdLen, viewportId =>
            _startupSession!.Overlays.OpenViewport(viewportId)
        );

    [UnmanagedCallersOnly(EntryPoint = nameof(CloseStartupViewport))]
    public static unsafe int CloseStartupViewport(byte* viewportIdPtr, int viewportIdLen) =>
        InvokeStartupString(viewportIdPtr, viewportIdLen, viewportId =>
            _startupSession!.Overlays.CloseViewport(viewportId)
        );

    [UnmanagedCallersOnly(EntryPoint = nameof(PresentStartupOverlays))]
    public static unsafe int PresentStartupOverlays(byte* jsonPtr, int jsonLen) =>
        InvokeStartupString(jsonPtr, jsonLen, json =>
        {
            var request = JsonSerializer.Deserialize<PresentOverlaysRequest>(json, JsonOptions)
                ?? throw new ArgumentException("Overlay presentation payload must be an object.");
            _startupSession!.Overlays.Present(
                request.Canvases ?? throw new ArgumentException("Overlay canvases must be an object."),
                request.Events,
                request.Instances
            );
        });

    /// <summary>Show the settings page declared under the path, or none for an empty path.</summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(ShowStartupSettingsPage))]
    public static unsafe int ShowStartupSettingsPage(byte* pathPtr, int pathLen) =>
        InvokeStartupString(pathPtr, pathLen, path =>
            _startupSession!.SettingsPages.Show(path.Length == 0 ? null : path)
        );

    /// <summary>
    /// Present the shown settings page on <c>{instance, canvas, events}</c>, the canvas mounted for that showing.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(PresentStartupSettingsPage))]
    public static unsafe int PresentStartupSettingsPage(byte* jsonPtr, int jsonLen) =>
        InvokeStartupString(jsonPtr, jsonLen, json =>
        {
            var request = JsonSerializer.Deserialize<PresentSettingsPageRequest>(json, JsonOptions)
                ?? throw new ArgumentException("Settings page presentation payload must be an object.");
            _startupSession!.SettingsPages.Present(
                request.Instance,
                request.Canvas,
                request.Events,
                request.DocumentInstance
            );
        });
}
