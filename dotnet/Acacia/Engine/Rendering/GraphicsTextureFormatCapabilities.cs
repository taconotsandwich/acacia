#nullable enable

namespace Acacia.Engine.Rendering;

internal sealed record GraphicsTextureFormatCapabilities(
    GraphicsTextureFormat Format,
    GraphicsTextureUsages AllowedUsages,
    GraphicsTextureFormatFeatures Features
);
