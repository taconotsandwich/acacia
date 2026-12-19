using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

/// <summary>References the mesh rendered by a <see cref="MeshRenderer"/>.</summary>
public sealed partial class MeshFilter : Component3D
{
    internal MeshFilter(Entity entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity);
    }

    /// <summary>The mesh asset used for rendering.</summary>
    public AssetRef<MeshAsset> Mesh
    {
        get => AssetRef<MeshAsset>.From(ReadData().Mesh.ToGuid());
        set
        {
            FfiMeshFilter data = ReadData();
            data.Mesh = FfiAssetRef.FromGuid(value.Id.Value);
            WriteData(data);
        }
    }

    /// <summary>Add or replace the mesh filter component on an entity.</summary>
    internal static MeshFilter Add(Entity entity, AssetRef<MeshAsset> mesh)
    {
        var data = new FfiMeshFilter { Mesh = FfiAssetRef.FromGuid(mesh.Id.Value) };

        unsafe
        {
            ThrowIfFailed(NativeMethods.acacia_mesh_filter_set(entity, (nint)(&data)));
        }
        return new MeshFilter(entity);
    }

    private unsafe FfiMeshFilter ReadData()
    {
        FfiMeshFilter data;
        ThrowIfFailed(NativeMethods.acacia_mesh_filter_get(Entity, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiMeshFilter data)
    {
        ThrowIfFailed(NativeMethods.acacia_mesh_filter_set(Entity, (nint)(&data)));
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException($"Native MeshFilter call failed with status {status}.");
    }
}
