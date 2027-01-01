#nullable enable
using System.Numerics;

namespace Acacia.Engine.Rendering;

/// <summary>Descriptor for drawing scene renderers matching a <see cref="MaterialPassTag"/>.</summary>
public sealed partial class RendererListDesc
{
    public RendererListDesc(MaterialPassTag passTag)
    {
        PassTag = passTag;
    }

    public MaterialPassTag PassTag { get; }

    public RenderSortCriteria SortCriteria { get; init; }

    public RenderLayerMask? CullingMask { get; init; }

    /// <summary>The asset of the overriding material, which 3D rendering gives a type.</summary>
    internal AssetId? OverrideMaterialAssetId { get; init; }

    public int OverrideMaterialPassIndex { get; init; }

    public RenderStateBlock? OverrideState { get; init; }

    public Matrix4x4? ViewMatrix { get; init; }

    public Matrix4x4? ProjectionMatrix { get; init; }

    public CullingResults? CullingResults { get; init; }
}
