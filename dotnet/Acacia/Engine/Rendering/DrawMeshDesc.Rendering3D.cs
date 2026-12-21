#nullable enable
using System.Numerics;
using Acacia.Engine.Rendering3D;

namespace Acacia.Engine.Rendering;

public readonly partial struct DrawMeshDesc
{
    public DrawMeshDesc(AssetRef<MeshAsset> mesh, AssetRef<MaterialAsset> material, Matrix4x4 transform)
        : this(mesh.Id, material.Id, transform) { }
}
