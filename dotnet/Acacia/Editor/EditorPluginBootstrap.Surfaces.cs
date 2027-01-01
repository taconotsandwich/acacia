using System.Runtime.InteropServices;
using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.Windows;
using Acacia.Engine;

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
                AssetId.Parse(request.RootElement.GetProperty("asset").GetString()!),
                request.RootElement.GetProperty("path").GetString()!
            );
        });

    internal sealed record PresentWindowsRequest(
        [property: JsonRequired, JsonPropertyName("canvases")] Dictionary<string, ulong> Canvases,
        [property: JsonPropertyName("events")] Dictionary<string, WireUIEvent[]>? Events,
        [property: JsonRequired, JsonPropertyName("instances")] Dictionary<string, ulong> Instances
    );

    internal sealed record PresentOverlaysRequest(
        [property: JsonRequired, JsonPropertyName("canvases")] Dictionary<string, Dictionary<string, ulong>> Canvases,
        [property: JsonPropertyName("events")] Dictionary<string, WireUIEvent[]>? Events,
        [property: JsonRequired, JsonPropertyName("instances")] Dictionary<string, ulong> Instances
    );

    internal sealed record PresentSettingsPageRequest(
        [property: JsonRequired, JsonPropertyName("instance")] ulong Instance,
        [property: JsonRequired, JsonPropertyName("canvas")] ulong Canvas,
        [property: JsonPropertyName("events")] WireUIEvent[]? Events,
        [property: JsonRequired, JsonPropertyName("documentInstance")] ulong DocumentInstance
    );

    internal static PresentWindowsRequest DecodePresentWindows(string json)
    {
        var request = JsonSerializer.Deserialize<PresentWindowsRequest>(json, JsonOptions)
            ?? throw new ArgumentException("Window presentation payload must be an object.");
        if (request.Canvases is null)
            throw new ArgumentException("Window canvases must be an object.");
        if (request.Instances is null)
            throw new ArgumentException("Window document instances must be an object.");
        return request;
    }

    internal static PresentOverlaysRequest DecodePresentOverlays(string json)
    {
        var request = JsonSerializer.Deserialize<PresentOverlaysRequest>(json, JsonOptions)
            ?? throw new ArgumentException("Overlay presentation payload must be an object.");
        if (request.Canvases is null)
            throw new ArgumentException("Overlay canvases must be an object.");
        if (request.Instances is null)
            throw new ArgumentException("Overlay document instances must be an object.");
        return request;
    }

    internal static PresentSettingsPageRequest DecodePresentSettingsPage(string json) =>
        JsonSerializer.Deserialize<PresentSettingsPageRequest>(json, JsonOptions)
        ?? throw new ArgumentException("Settings page presentation payload must be an object.");

    [UnmanagedCallersOnly(EntryPoint = nameof(PresentStartupWindows))]
    public static unsafe int PresentStartupWindows(byte* jsonPtr, int jsonLen) =>
        InvokeStartupString(jsonPtr, jsonLen, json =>
        {
            var request = DecodePresentWindows(json);
            _startupSession!.Present(request.Canvases, request.Events, request.Instances);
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
            var request = DecodePresentOverlays(json);
            _startupSession!.Overlays.Present(request.Canvases, request.Events, request.Instances);
        });

    /// <summary>Show the settings page declared under the path, or none for an empty path.</summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(ShowStartupSettingsPage))]
    public static unsafe int ShowStartupSettingsPage(byte* pathPtr, int pathLen) =>
        InvokeStartupString(pathPtr, pathLen, path =>
            _startupSession!.SettingsPages.Show(path.Length == 0 ? null : path)
        );

    /// <summary>
    /// Present the shown settings page on <c>{instance, canvas, events, documentInstance}</c>, the canvas mounted for
    /// that showing.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(PresentStartupSettingsPage))]
    public static unsafe int PresentStartupSettingsPage(byte* jsonPtr, int jsonLen) =>
        InvokeStartupString(jsonPtr, jsonLen, json =>
        {
            var request = DecodePresentSettingsPage(json);
            _startupSession!.SettingsPages.Present(
                request.Instance,
                request.Canvas,
                request.Events,
                request.DocumentInstance
            );
        });
}
