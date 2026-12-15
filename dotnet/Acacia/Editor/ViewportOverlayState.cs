using Acacia.Engine.UI;

namespace Acacia.Editor;

/// <summary>
/// One live overlay of one viewport, as the editor host reads it: what its
/// <c>Visible</c> reads, the document its panel presents and the repaints
/// it asked for.
/// </summary>
internal sealed record ViewportOverlayState(
    string Viewport,
    string Id,
    bool Visible,
    string? Document,
    ulong Repaints,
    ulong Instance
);
