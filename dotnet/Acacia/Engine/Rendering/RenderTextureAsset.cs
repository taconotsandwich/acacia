#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>
/// An authored render texture: the size and color format of the render target
/// a camera draws into for this asset. Scripts name one through
/// <c>AssetRef&lt;RenderTextureAsset&gt;</c>.
/// </summary>
[AssetCatalogType("acacia.render.rendertexture")]
public sealed class RenderTextureAsset : Asset;
