#nullable enable

namespace Acacia.Engine.Rendering;

public sealed record GraphicsTextureFormatCapabilities(
    GraphicsTextureFormat Format,
    GraphicsTextureUsages AllowedUsages,
    GraphicsTextureFormatFeatures Features
);
