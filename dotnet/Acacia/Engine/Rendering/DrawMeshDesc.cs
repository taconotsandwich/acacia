#nullable enable
using System.Numerics;

namespace Acacia.Engine.Rendering;

/// <summary>Descriptor for drawing a single mesh asset with a material and world transform.</summary>
public readonly partial struct DrawMeshDesc
{
    public DrawMeshDesc(AssetId mesh, AssetId material, Matrix4x4 transform)
    {
        Mesh = mesh;
        Material = material;
        Transform = transform;
        InstanceCount = 1;
        Topology = PrimitiveTopology.TriangleList;
    }

    public AssetId Mesh { get; }

    public AssetId Material { get; }

    public Matrix4x4 Transform { get; }

    public uint SubmeshIndex { get; init; }

    public uint PassIndex { get; init; }

    public uint InstanceCount { get; init; }

    public PrimitiveTopology Topology { get; init; }
}
