#nullable enable

namespace Acacia.Engine.Rendering;

internal sealed record GraphicsCapabilitiesInfo(
    GraphicsFeatures Features,
    GraphicsLimitsInfo Limits,
    IReadOnlyList<GraphicsTextureFormatCapabilities> Formats,
    GraphicsFact<ulong> TimestampPeriodPicoseconds
);
