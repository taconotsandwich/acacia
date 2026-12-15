#nullable enable

namespace Acacia.Engine.Rendering;

public sealed record GraphicsCapabilitiesInfo(
    GraphicsFeatures Features,
    GraphicsLimitsInfo Limits,
    IReadOnlyList<GraphicsTextureFormatCapabilities> Formats,
    GraphicsFact<ulong> TimestampPeriodPicoseconds
);
