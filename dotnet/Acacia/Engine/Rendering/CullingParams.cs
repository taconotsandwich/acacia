#nullable enable
using System.Numerics;

namespace Acacia.Engine.Rendering;

/// <summary>Input parameters for scene frustum and layer-mask culling.</summary>
public sealed class CullingParams
{
    public CullingParams(Matrix4x4 viewMatrix, Matrix4x4 projectionMatrix)
    {
        ViewMatrix = viewMatrix;
        ProjectionMatrix = projectionMatrix;
    }

    public Matrix4x4 ViewMatrix { get; }

    public Matrix4x4 ProjectionMatrix { get; }

    public RenderLayerMask CullingMask { get; init; } = RenderLayerMask.All;

    public CameraSourceKind? Kind { get; init; }

    public Entity? CameraEntity { get; init; }
}
