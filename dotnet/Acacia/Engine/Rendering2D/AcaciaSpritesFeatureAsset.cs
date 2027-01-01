#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering2D;

/// <summary>
/// Draws the 2D scene in sort order: sprites and tilemaps in one
/// painter-ordered pass, which the 2D lights then light.
/// </summary>
[NoRustTwin("Authoring 2D render feature asset; Rust runtime pipeline features stay engine-only outside script.")]
[AssetCatalogType("acacia.render2d.spritesfeature")]
public sealed class AcaciaSpritesFeatureAsset : AcaciaRenderFeature2DAsset
{
    internal override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Sprites;
    public override string DisplayName => "Sprites";
}
