#nullable enable
using System.Numerics;

namespace Acacia.Engine.Rendering;

/// <summary>Visible entity set produced by <see cref="AcaciaRenderPipelineFrame.Cull"/>.</summary>
public sealed class CullingResults
{
    private readonly Entity[] _visibleEntities;
    private readonly HashSet<ulong> _visibleBits;

    internal CullingResults(
        Entity[] visibleEntities,
        RenderLayerMask cullingMask,
        Matrix4x4 viewMatrix,
        Matrix4x4 projectionMatrix
    )
    {
        ArgumentNullException.ThrowIfNull(visibleEntities);
        _visibleEntities = visibleEntities;
        _visibleBits = new HashSet<ulong>(visibleEntities.Length);
        for (int i = 0; i < visibleEntities.Length; i++)
            _visibleBits.Add(visibleEntities[i].Bits);
        CullingMask = cullingMask;
        ViewMatrix = viewMatrix;
        ProjectionMatrix = projectionMatrix;
    }

    public int VisibleCount => _visibleEntities.Length;

    public IReadOnlyList<Entity> VisibleEntities => _visibleEntities;

    public RenderLayerMask CullingMask { get; }

    public Matrix4x4 ViewMatrix { get; }

    public Matrix4x4 ProjectionMatrix { get; }

    public bool IsVisible(Entity entity) => _visibleBits.Contains(entity.Bits);

    internal ulong[] CopyEntityBits()
    {
        if (_visibleEntities.Length == 0)
            return Array.Empty<ulong>();
        var bits = new ulong[_visibleEntities.Length];
        for (int i = 0; i < _visibleEntities.Length; i++)
            bits[i] = _visibleEntities[i].Bits;
        return bits;
    }
}
