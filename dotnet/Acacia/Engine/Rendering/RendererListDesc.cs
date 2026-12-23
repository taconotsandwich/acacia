#nullable enable
using System.Numerics;

namespace Acacia.Engine.Rendering;

/// <summary>Descriptor for drawing scene renderers matching a <see cref="MaterialPassTag"/>.</summary>
public sealed class RendererListDesc
{
    public RendererListDesc(MaterialPassTag passTag)
    {
        PassTag = passTag;
    }

    public MaterialPassTag PassTag { get; }

    public RenderSortCriteria SortCriteria { get; init; } = RenderSortCriteria.CommonOpaque;

    public RenderLayerMask? CullingMask { get; init; }

    public AssetId? OverrideMaterial { get; init; }

    public uint OverrideMaterialPassIndex { get; init; }

    public RenderStateBlock? OverrideState { get; init; }

    public Matrix4x4? ViewMatrix { get; init; }

    public Matrix4x4? ProjectionMatrix { get; init; }

    public CullingResults? CullingResults { get; init; }
}
