using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.Authoring;
using Acacia.Editor.Settings;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor;

/// <summary>A provider's answer as the native editor reads it, or why it has none.</summary>
internal sealed record AssetPreviewReply(
    ulong? Request = null,
    string? Status = null,
    string? Detail = null,
    string? Message = null,
    string? Error = null
)
{
    internal static AssetPreviewReply Of(AssetPreviewAnswer answer) =>
        new(
            answer.Request,
            answer.State == AssetPreviewState.Ready ? "ready" : "pending",
            answer.Detail,
            answer.Message
        );
}
