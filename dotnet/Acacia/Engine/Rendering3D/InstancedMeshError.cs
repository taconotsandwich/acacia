namespace Acacia.Engine.Rendering3D;

/// <summary>
/// Validation failure kind reported when configuring or reading an <see cref="InstancedMeshRenderer"/>.
/// </summary>
public enum InstancedMeshError : byte
{
    /// <summary>An instance transform contains a NaN or infinite component.</summary>
    NonFiniteTransform = 0,

    /// <summary>An instance index is outside <c>0..InstanceCount</c>.</summary>
    IndexOutOfBounds = 1,

    /// <summary>An instance range extends past <see cref="InstancedMeshRenderer.InstanceCount"/>.</summary>
    RangeOutOfBounds = 2,

    /// <summary>
    /// <see cref="InstancedMeshRenderer.VisibleCount"/> exceeds <see cref="InstancedMeshRenderer.InstanceCount"/>.
    /// </summary>
    VisibleCountExceedsInstanceCount = 3,

    /// <summary>The instance count exceeds the per-component limit of 1,000,000.</summary>
    InstanceLimitExceeded = 4,

    /// <summary><see cref="InstancedMeshRenderer.Material"/> was assigned an empty material reference.</summary>
    EmptyMaterial = 5,
}
