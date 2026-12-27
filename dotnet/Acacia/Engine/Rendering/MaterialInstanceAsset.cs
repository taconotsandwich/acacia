#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>
/// An authored material instance binding property values and textures to a
/// material shader. Scripts reference one through
/// <c>AssetRef&lt;MaterialInstanceAsset&gt;</c>.
/// </summary>
[AssetCatalogType("acacia.material.materialinstance")]
public sealed class MaterialInstanceAsset : Asset;
