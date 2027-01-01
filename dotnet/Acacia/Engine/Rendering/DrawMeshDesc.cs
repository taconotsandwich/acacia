#nullable enable
using System.Numerics;
using Acacia.Engine.Rendering3D;

namespace Acacia.Engine.Rendering;

/// <summary>Descriptor for drawing a single mesh with a material and world transform.</summary>
public readonly struct DrawMeshDesc
{
    private readonly int? _instanceCount;

    /// <summary>
    /// Draw <paramref name="mesh"/> shaded by <paramref name="material"/> at <paramref name="transform"/>.
    /// </summary>
    public DrawMeshDesc(MeshRef mesh, AssetRef<MaterialAsset> material, Matrix4x4 transform)
    {
        Mesh = mesh;
        Material = material;
        Transform = transform;
    }

    public MeshRef Mesh { get; }

    public AssetRef<MaterialAsset> Material { get; }

    public Matrix4x4 Transform { get; }

    public int SubmeshIndex { get; init; }

    public int PassIndex { get; init; }

    /// <summary>How many copies to draw: at least 1, and 1 unless set.</summary>
    public int InstanceCount
    {
        get => _instanceCount ?? 1;
        init => _instanceCount = value;
    }

    public PrimitiveTopology Topology { get; init; }
}
