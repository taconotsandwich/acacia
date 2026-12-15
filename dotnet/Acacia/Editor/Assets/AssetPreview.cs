using Acacia.Engine;
using Acacia.Engine.Rendering;

namespace Acacia.Editor.Assets;

public sealed record AssetPreview(
    AssetId Asset,
    int Width,
    int Height,
    RuntimeTexture? Texture);
