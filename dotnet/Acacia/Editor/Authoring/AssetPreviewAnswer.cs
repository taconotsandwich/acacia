using Acacia.Editor.Assets;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor.Authoring;

/// <summary>
/// A provider's answer about one preview. A provider working in the background
/// may name a preview it was told to release: the editor does not show that
/// one, and releases it again.
/// </summary>
public sealed record AssetPreviewAnswer(
    ulong Request,
    AssetPreviewState State,
    string Detail = "",
    string Message = "")
{
    public static AssetPreviewAnswer Pending(ulong request) => new(request, AssetPreviewState.Pending);

    public static AssetPreviewAnswer Ready(ulong request, string detail = "", string message = "") =>
        new(request, AssetPreviewState.Ready, detail, message);
}
