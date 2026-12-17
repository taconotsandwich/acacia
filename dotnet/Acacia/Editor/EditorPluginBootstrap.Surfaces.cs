using System.Runtime.InteropServices;
using System.Text.Json;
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

    [UnmanagedCallersOnly(EntryPoint = nameof(PresentStartupWindows))]
    public static unsafe int PresentStartupWindows(byte* jsonPtr, int jsonLen) =>
        InvokeStartupString(jsonPtr, jsonLen, json =>
            _startupSession!.Present(
                JsonSerializer.Deserialize<Dictionary<string, ulong>>(json, JsonOptions)
                    ?? throw new ArgumentException("Window canvases must be an object.")
            )
        );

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
            _startupSession!.Overlays.Present(
                JsonSerializer.Deserialize<Dictionary<string, Dictionary<string, ulong>>>(json, JsonOptions)
                    ?? throw new ArgumentException("Overlay canvases must be an object.")
            )
        );

    /// <summary>Show the settings page declared under the path, or none for an empty path.</summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(ShowStartupSettingsPage))]
    public static unsafe int ShowStartupSettingsPage(byte* pathPtr, int pathLen) =>
        InvokeStartupString(pathPtr, pathLen, path =>
            _startupSession!.SettingsPages.Show(path.Length == 0 ? null : path)
        );

    /// <summary>
    /// Present the shown settings page on <c>{instance, canvas}</c>, the canvas mounted for that showing.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(PresentStartupSettingsPage))]
    public static unsafe int PresentStartupSettingsPage(byte* jsonPtr, int jsonLen) =>
        InvokeStartupString(jsonPtr, jsonLen, json =>
        {
            using var request = JsonDocument.Parse(json);
            _startupSession!.SettingsPages.Present(
                request.RootElement.GetProperty("instance").GetUInt64(),
                request.RootElement.GetProperty("canvas").GetUInt64()
            );
        });
}
